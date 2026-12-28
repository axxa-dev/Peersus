//! `cargo xtask themes-offer [DIRECTORY]` writes the list of the themes that are offered out of the files beside it, one for
//! each theme, as the application's editor exports them; `cargo xtask check-themes [DIRECTORY]` fails when a file cannot be
//! offered or the list is not the one its files make. `DIRECTORY` is `themes/` of a copy of the themes branch, `themes/` by
//! default.
use peersus_core::themes::{MAX_OFFER_BYTES, MAX_OFFERED, OFFER_FILE, read, unfit, write_offer};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// The list `directory` makes, in the order of the names, and what is wrong with the files that are not in it.
fn offer(directory: &Path) -> Result<(String, Vec<String>), String> {
    let mut files: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .filter(|path| path.file_name().is_some_and(|name| name != OFFER_FILE))
        .collect();
    files.sort();
    let (mut themes, mut problems) = (BTreeMap::new(), Vec::new());
    for path in files {
        let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let wrong = match read(&bytes) {
            Err(why) => format!("it cannot be read: {why:?}"),
            Ok(theme) => match unfit(&theme.palette) {
                Some(why) => why,
                None if themes.contains_key(&theme.name.to_lowercase()) => {
                    format!("another file has the name {:?}", theme.name)
                }
                None => {
                    themes.insert(theme.name.to_lowercase(), theme);
                    continue;
                }
            },
        };
        problems.push(format!("{}: {wrong}", path.display()));
    }
    if themes.len() > MAX_OFFERED {
        return Err(format!(
            "{} themes, and {MAX_OFFERED} is the most",
            themes.len()
        ));
    }
    let text = write_offer(themes.into_values().collect())
        .map_err(|why| format!("the list could not be written: {why:?}"))?
        + "\n";
    if text.len() > MAX_OFFER_BYTES {
        return Err(format!("the list is larger than {MAX_OFFER_BYTES} bytes"));
    }
    Ok((text, problems))
}

fn directory_of(args: &[String]) -> Result<&Path, String> {
    match args {
        [] => Ok(Path::new("themes")),
        [directory] => Ok(Path::new(directory)),
        _ => Err("takes at most one argument, the directory of theme files".to_owned()),
    }
}

/// `themes-offer`: writes the list. What cannot be offered is printed and left out.
pub fn write(args: &[String]) -> Result<(), String> {
    let directory = directory_of(args)?;
    let (text, problems) = offer(directory)?;
    for problem in &problems {
        eprintln!("warning: {problem}");
    }
    let path = directory.join(OFFER_FILE);
    fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    eprintln!("wrote {}", path.display());
    Ok(())
}

/// `check-themes`: every file can be offered, and the list is the one they make.
pub fn check(args: &[String]) -> Result<(), String> {
    let directory = directory_of(args)?;
    let (text, mut failures) = offer(directory)?;
    let path = directory.join(OFFER_FILE);
    if fs::read_to_string(&path).unwrap_or_default() != text {
        failures.push(format!(
            "{} is not the list of its files; run cargo xtask themes-offer",
            path.display()
        ));
    }
    if failures.is_empty() {
        eprintln!(
            "{}: every theme can be offered and the list is current",
            directory.display()
        );
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peersus_core::{
        config::{CustomTheme, NamedTheme, ThemeColor},
        themes::{self, READ_ON},
    };

    #[test]
    fn the_list_has_what_can_be_offered_and_says_what_cannot_and_why() {
        let read = READ_ON
            .iter()
            .flat_map(|&(text, surface)| [(text, [0xee; 3]), (surface, [0x11; 3])]);
        let good = CustomTheme {
            colors: read.collect(),
            ..Default::default()
        };
        let mut unreadable = good.clone();
        unreadable.colors.insert(ThemeColor::Text, [0x11; 3]);
        let folder = tempfile::tempdir().unwrap();
        let put = |file: &str, name: &str, palette: &CustomTheme| {
            let theme = NamedTheme {
                name: name.into(),
                palette: palette.clone(),
            };
            fs::write(folder.path().join(file), themes::write(theme).unwrap()).unwrap();
        };
        put("b.json", "Sea", &good);
        put("a.json", "forest", &good);
        let args = [folder.path().display().to_string()];
        assert!(
            check(&args)
                .unwrap_err()
                .contains("run cargo xtask themes-offer")
        );
        write(&args).unwrap();
        check(&args).unwrap();
        let list = fs::read(folder.path().join(OFFER_FILE)).unwrap();
        let names: Vec<_> = themes::read_offer(&list)
            .unwrap()
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, ["forest", "Sea"]);

        put("c.json", "FOREST", &good);
        put("d.json", "Dark on dark", &unreadable);
        fs::write(folder.path().join("e.json"), "{}").unwrap();
        let wrong = check(&args).unwrap_err();
        for (file, why) in [
            ("c.json", "another file"),
            ("d.json", "contrast"),
            ("e.json", "NotATheme"),
        ] {
            assert!(
                wrong
                    .lines()
                    .any(|line| line.contains(file) && line.contains(why)),
                "{wrong}"
            );
        }
        // The list itself has not changed: what is wrong was never in it.
        assert_eq!(wrong.lines().count(), 3);
    }
}
