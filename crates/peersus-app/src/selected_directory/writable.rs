//! Mutations use only root-relative paths or previously verified descriptors. No write can
//! follow a symbolic link, operate on a special file, or import arbitrary mode bits.
use super::*;
use peersus_api::filesystem::SetTime;
use rustix::fs::{AtFlags, RenameFlags, Timestamps, UTIME_NOW, UTIME_OMIT};

impl Reader {
    pub(super) fn mutate(
        &mut self,
        op: Op,
        intent: Intent,
        bytes: &[u8],
        live: &impl Fn() -> bool,
    ) -> Result<Answer, Fault> {
        match op {
            Op::Write {
                inode,
                handle,
                offset,
                size,
            } => {
                if bytes.len() != size as usize {
                    return Err(Fault::Invalid);
                }
                let (fd, _, opened) = self.resolve_file(inode, handle)?;
                if !opened.mode.writable() {
                    return Err(Fault::Access);
                }
                let mut flags = OFlags::WRONLY;
                if opened.append {
                    flags |= OFlags::APPEND;
                }
                let file = self.root.file_fd(&fd, flags)?;
                self.resolve_file(inode, handle)?;
                self.check_access(intent, live)?;
                let len = rustix::io::retry_on_intr(|| {
                    if opened.append {
                        rustix::io::write(&file, bytes)
                    } else {
                        rustix::io::pwrite(&file, bytes, offset)
                    }
                })
                .map_err(fault)?;
                self.resolve_file(inode, handle)?;
                if len == 0 {
                    return Err(Fault::Io);
                }
                Ok(Answer::Written {
                    len: u32::try_from(len).map_err(|_| Fault::Io)?,
                })
            }
            Op::Create {
                parent,
                name,
                mode,
                append,
                executable,
            } => {
                self.reserve_node()?;
                let handle = self.reserve_handle()?;
                let (_, path) = self.child_path(parent, &name)?;
                let permissions = if executable {
                    Mode::RWXU
                } else {
                    Mode::RUSR | Mode::WUSR
                };
                self.check_access(intent, live)?;
                let file = fs::openat2(
                    &self.root.fd,
                    &path,
                    access_mode(mode) | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
                    permissions,
                    CONFINED,
                )
                .map_err(fault)?;
                let attr = self.child(parent, name)?;
                let (_, info, _) = self.resolve(attr.inode)?;
                if attr.kind != Kind::File
                    || Identity::from(&fs::fstat(file).map_err(fault)?) != Identity::from(&info)
                {
                    return Err(Fault::Stale);
                }
                self.access.opened(
                    intent,
                    handle,
                    OpenFile {
                        inode: attr.inode,
                        mode,
                        append,
                    },
                )?;
                Ok(Answer::Created { attr, handle })
            }
            Op::Mkdir { parent, name } => {
                self.reserve_node()?;
                let (fd, _) = self.child_path(parent, &name)?;
                self.check_access(intent, live)?;
                fs::mkdirat(&fd, basename(&name), Mode::RWXU).map_err(fault)?;
                let attr = self.child(parent, name)?;
                let (path_fd, stat, kind) = self.resolve(attr.inode)?;
                if kind != Kind::Directory {
                    return Err(Fault::Stale);
                }
                // Linux can inherit S_ISGID from the local parent even though we requested 0700.
                if stat.st_mode & 0o6000 != 0 {
                    let folder = self
                        .root
                        .file_fd(&path_fd, OFlags::RDONLY | OFlags::DIRECTORY)?;
                    self.check_live(live)?;
                    fs::fchmod(folder, Mode::RWXU).map_err(fault)?;
                }
                Ok(Answer::Attributes { attr })
            }
            Op::Unlink { parent, name } => self.remove(parent, name, Kind::File, intent, live),
            Op::Rmdir { parent, name } => self.remove(parent, name, Kind::Directory, intent, live),
            Op::Rename {
                parent,
                name,
                new_parent,
                new_name,
                replace,
            } => {
                let (from, old_path) = self.child_path(parent, &name)?;
                let (to, new_path) = self.child_path(new_parent, &new_name)?;
                let source = self.child(parent, name.clone())?;
                let (_, stat, _) = self.resolve(source.inode)?;
                match self.root.resolve(&new_path) {
                    Ok(_) if !replace => return Err(Fault::AlreadyExists),
                    Ok(_) | Err(Fault::NotFound) => {}
                    Err(error) => return Err(error),
                }
                self.check_access(intent, live)?;
                if replace {
                    fs::renameat(&from, basename(&name), &to, basename(&new_name))
                } else {
                    fs::renameat_with(
                        &from,
                        basename(&name),
                        &to,
                        basename(&new_name),
                        RenameFlags::NOREPLACE,
                    )
                }
                .map_err(fault)?;
                // Linux renames names, not expected inode numbers. A local writer
                // can replace either name concurrently. If rename committed, don't
                // report a false failure or retain handles to the wrong inode.
                if !self
                    .root
                    .resolve(&new_path)
                    .is_ok_and(|(_, moved, _)| Identity::from(&stat) == Identity::from(&moved))
                {
                    self.invalidate(&old_path);
                    self.invalidate(&new_path);
                    return Ok(Answer::Completed);
                }
                if old_path != new_path {
                    self.invalidate(&new_path);
                    for node in self.nodes.values_mut() {
                        if let Ok(tail) = node.path.strip_prefix(&old_path) {
                            node.path = if tail.as_os_str().is_empty() {
                                new_path.clone()
                            } else {
                                new_path.join(tail)
                            };
                        }
                    }
                    if let Some(node) = self.nodes.get_mut(&source.inode) {
                        node.parent = new_parent;
                    }
                    self.children.remove(&(parent, name));
                    self.children.insert((new_parent, new_name), source.inode);
                }
                Ok(Answer::Completed)
            }
            Op::Setattr {
                inode,
                handle,
                size,
                modified,
                accessed,
            } => {
                let (fd, kind) = if let Some(handle) = handle {
                    let (fd, _, opened) = self.resolve_file(inode, handle)?;
                    if size.is_some() && !opened.mode.writable() {
                        return Err(Fault::Access);
                    }
                    (fd, Kind::File)
                } else {
                    let (fd, _, kind) = self.resolve(inode)?;
                    (fd, kind)
                };
                if size.is_some() && kind != Kind::File {
                    return Err(Fault::IsDirectory);
                }
                let flags = match (kind, size) {
                    (Kind::Directory, _) => OFlags::RDONLY | OFlags::DIRECTORY,
                    (_, Some(_)) => OFlags::WRONLY,
                    _ => OFlags::RDONLY,
                };
                let file = self.root.file_fd(&fd, flags)?;
                self.resolve(inode)?;
                if let Some(size) = size {
                    self.check_access(intent, live)?;
                    fs::ftruncate(&file, size).map_err(fault)?;
                }
                if modified.is_some() || accessed.is_some() {
                    self.check_access(intent, live)?;
                    fs::futimens(
                        &file,
                        &Timestamps {
                            last_access: filesystem_time(accessed),
                            last_modification: filesystem_time(modified),
                        },
                    )
                    .map_err(fault)?;
                }
                let (_, stat, kind) = self.resolve(inode)?;
                Ok(Answer::Attributes {
                    attr: attributes(inode, &stat, kind)?,
                })
            }
            _ => Err(Fault::Invalid),
        }
    }

    fn remove(
        &mut self,
        parent: u64,
        name: Name,
        kind: Kind,
        intent: Intent,
        live: &impl Fn() -> bool,
    ) -> Result<Answer, Fault> {
        let (fd, path) = self.child_path(parent, &name)?;
        let (_, _, actual) = self.root.resolve(&path)?;
        if actual != kind {
            return Err(if kind == Kind::Directory {
                Fault::NotDirectory
            } else {
                Fault::IsDirectory
            });
        }
        let flags = if kind == Kind::Directory {
            AtFlags::REMOVEDIR
        } else {
            AtFlags::empty()
        };
        self.check_access(intent, live)?;
        fs::unlinkat(&fd, basename(&name), flags).map_err(fault)?;
        self.resolve(parent)?;
        self.invalidate(&path);
        Ok(Answer::Completed)
    }

    pub(super) fn child_path(&self, parent: u64, name: &Name) -> Result<(OwnedFd, PathBuf), Fault> {
        let (fd, _, kind) = self.resolve(parent)?;
        if kind != Kind::Directory {
            return Err(Fault::NotDirectory);
        }
        let node = self.nodes.get(&parent).ok_or(Fault::Stale)?;
        let path = node.path.join(basename(name));
        if path.as_os_str().as_bytes().len() > MAX_RELATIVE_BYTES {
            return Err(Fault::Unsupported);
        }
        Ok((fd, path))
    }

    fn reserve_node(&self) -> Result<(), Fault> {
        (self.nodes.len() < MAX_NODES && self.next_node < i64::MAX as u64 - 2)
            .then_some(())
            .ok_or(Fault::Busy)
    }

    fn invalidate(&mut self, path: &Path) {
        self.nodes.retain(|_, node| !node.path.starts_with(path));
        self.children.retain(|_, id| self.nodes.contains_key(id));
        self.access.retain(|inode| self.nodes.contains_key(&inode));
        self.cookies
            .retain(|_, cursor| self.nodes.contains_key(&cursor.directory));
    }
}

fn basename(name: &Name) -> &OsStr {
    OsStr::from_bytes(name.bytes())
}

fn filesystem_time(time: Option<SetTime>) -> rustix::fs::Timespec {
    let (tv_sec, tv_nsec) = match time {
        None => (0, UTIME_OMIT),
        Some(SetTime::Now) => (0, UTIME_NOW),
        Some(SetTime::Exact { stamp }) => (stamp.seconds, stamp.nanos.into()),
    };
    rustix::fs::Timespec { tv_sec, tv_nsec }
}
