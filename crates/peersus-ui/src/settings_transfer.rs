//! Settings → Copy settings: this device's settings out, through the clipboard or as a file, and another device's in. What
//! crosses is [`PortableSettings`], never this device's name, network, folders, pairings or identity. Taking settings in is two
//! steps, read and then apply, so that whatever happens to be on the clipboard never changes anything by itself.
use super::*;
use peersus_core::config::{MAX_SETTINGS_BYTES, PortableSettings, SettingsFileError};

/// The name a settings file is offered under.
const FILE_NAME: &str = "peersus-settings.json";

/// What the section has to say after an action. A value and not a text, so that it is said in the language in use when it is
/// shown, and so that what reads a file on another thread needs no language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Note {
    Copied,
    NotCopied,
    Saved,
    NotSaved,
    NothingPasted,
    NotOpened,
    NotRead,
    File(SettingsFileError),
    Applied,
    Kept,
}

impl Note {
    fn text(self) -> &'static str {
        match self {
            Note::Copied => i18n::tr("Settings copied. Paste them on the other device."),
            Note::NotCopied => i18n::tr("The settings could not be copied."),
            Note::Saved => i18n::tr("Settings saved to a file."),
            Note::NotSaved => i18n::tr("The settings file could not be saved."),
            Note::NothingPasted => i18n::tr("There is no text on the clipboard."),
            Note::NotOpened => i18n::tr("The settings file could not be opened."),
            Note::NotRead => i18n::tr("The settings file could not be read."),
            Note::File(error) => i18n::tr(error.words()),
            Note::Applied => i18n::tr("Settings applied."),
            Note::Kept => i18n::tr("Nothing was changed."),
        }
    }

    fn bad(self) -> bool {
        matches!(
            self,
            Note::NotCopied
                | Note::NotSaved
                | Note::NothingPasted
                | Note::NotOpened
                | Note::NotRead
                | Note::File(_)
        )
    }
}

/// A settings file, read from where it is, no further than a settings file can be.
fn read_file(file: std::fs::File) -> Result<PortableSettings, Note> {
    use std::io::Read;
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Note::NotRead)?;
    PortableSettings::from_document(&bytes).map_err(Note::File)
}

#[derive(PartialEq)]
pub(crate) struct CopySettings {
    pub(crate) link: Link,
    pub(crate) settings: peersus_core::Settings,
    pub(crate) palette: Palette,
    /// The platform's own picker, where the toolkit has no file dialog (Android).
    pub(crate) file_picker: Option<link::FilePicker>,
}

impl Component for CopySettings {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let mut note: State<Option<Note>> = use_state(|| None);
        // The owner's own sentence when it would not take what was read.
        let mut refused: State<Option<String>> = use_state(|| None);
        // What was read and not yet applied: the second step.
        let mut read: State<Option<PortableSettings>> = use_state(|| None);
        let writable = !self.link.read_only();
        let mut took = move |result: Result<PortableSettings, Note>| {
            refused.set(None);
            match result {
                Ok(settings) => {
                    read.set(Some(settings));
                    note.set(None);
                }
                Err(error) => {
                    read.set(None);
                    note.set(Some(error));
                }
            }
        };

        let document = self.settings.portable().to_document();
        let copy = {
            let document = document.clone();
            move |_| {
                let write = Clipboard::set_text(document.clone());
                spawn(async move {
                    note.set(Some(if write.await.is_ok() {
                        Note::Copied
                    } else {
                        Note::NotCopied
                    }));
                });
            }
        };
        let paste = move |_| {
            spawn(async move {
                took(match Clipboard::get_text().await {
                    Ok(text) if !text.trim().is_empty() => {
                        PortableSettings::from_document(text.as_bytes()).map_err(Note::File)
                    }
                    _ => Err(Note::NothingPasted),
                });
            });
        };

        let select = {
            let link = self.link.clone();
            let file_picker = self.file_picker.clone();
            move |_| {
                let link = link.clone();
                // A platform with no dialog of the toolkit's (Android) gives its own picker: one file comes back open, with no path.
                // What a provider hands over beyond the one asked for is let go of, or it would stay open in the registry for good.
                if let Some(picker) = file_picker.clone() {
                    picker.picked.opened();
                    (picker.open)(false);
                    let mut said = link::await_picked(
                        picker.picked.clone(),
                        link::LOOK_EVERY,
                        link::PICKER_PATIENCE,
                    );
                    let picked = picker.picked.clone();
                    spawn(async move {
                        while let Some(taken) = said.recv().await {
                            if let Some((used, rest)) = view::picture_choice(&taken.files) {
                                picked.release(&rest);
                                match picked.take_file(used.0) {
                                    Some(file) => took(
                                        link.blocking(move || read_file(file))
                                            .await
                                            .unwrap_or(Err(Note::NotRead)),
                                    ),
                                    None => took(Err(Note::NotOpened)),
                                }
                            }
                            if taken.refused > 0 {
                                took(Err(Note::NotOpened));
                            }
                            if !taken.still_open {
                                break;
                            }
                        }
                    });
                    return;
                }
                #[cfg(not(target_os = "android"))]
                spawn(async move {
                    if let Some(file) = rfd::AsyncFileDialog::new()
                        .add_filter(i18n::tr("Peersus settings"), &["json"])
                        .pick_file()
                        .await
                    {
                        let path = file.path().to_owned();
                        let result = link
                            .blocking(move || {
                                std::fs::File::open(path)
                                    .map_err(|_| Note::NotOpened)
                                    .and_then(read_file)
                            })
                            .await
                            .unwrap_or(Err(Note::NotRead));
                        took(result);
                    }
                });
            }
        };

        let saver = try_consume_context::<link::DocumentSaver>();
        let save_as = {
            let link = self.link.clone();
            move |_| {
                let document = document.clone();
                // A platform with no save dialog of the toolkit's (Android) places the file with its own.
                if let Some(saver) = saver.clone() {
                    spawn(async move {
                        match (saver.0)(FILE_NAME.to_owned(), document.into_bytes()).await {
                            Ok(true) => note.set(Some(Note::Saved)),
                            Ok(false) => {}
                            Err(_) => note.set(Some(Note::NotSaved)),
                        }
                    });
                    return;
                }
                #[cfg(not(target_os = "android"))]
                {
                    let link = link.clone();
                    spawn(async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .set_file_name(FILE_NAME)
                            .add_filter(i18n::tr("Peersus settings"), &["json"])
                            .save_file()
                            .await
                        {
                            let path = file.path().to_owned();
                            note.set(Some(
                                match link.blocking(move || std::fs::write(path, document)).await {
                                    Ok(Ok(())) => Note::Saved,
                                    _ => Note::NotSaved,
                                },
                            ));
                        }
                    });
                }
                #[cfg(target_os = "android")]
                let _ = &link;
            }
        };
        let export = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(8.))
            .spacing(8.)
            .child(Button::new().child(i18n::tr("Copy")).on_press(copy))
            .child(Button::new().child(i18n::tr("Save as…")).on_press(save_as));
        let import = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(8.))
            .spacing(8.)
            .child(
                Button::new()
                    .enabled(writable)
                    .child(i18n::tr("Paste"))
                    .on_press(paste),
            )
            .child(
                Button::new()
                    .enabled(writable)
                    .child(i18n::tr("Select a file…"))
                    .on_press(select),
            );

        let mut section = rect()
            .width(Size::fill())
            .spacing(10.)
            .child(
                label()
                    .text(i18n::tr(
                        "Copy how Peersus looks and behaves, and your extensions' settings, to another device. Each device keeps its own name, network, folders, pairings and identity.",
                    ))
                    .color(palette.muted)
                    .font_size(13.),
            )
            .child(mono(i18n::tr("EXPORT"), palette.muted, 11.))
            .child(export)
            .child(mono(i18n::tr("IMPORT"), palette.muted, 11.))
            .child(import);

        if read.read().is_some() {
            let link = self.link.clone();
            let apply = move |_| {
                let Some(settings) = read.read().clone() else {
                    return;
                };
                let link = link.clone();
                spawn(async move {
                    match link.import_settings(settings).await {
                        Ok(()) => {
                            read.set(None);
                            refused.set(None);
                            note.set(Some(Note::Applied));
                        }
                        Err(sentence) => refused.set(Some(sentence)),
                    }
                });
            };
            let cancel = move |_| {
                read.set(None);
                refused.set(None);
                note.set(Some(Note::Kept));
            };
            section = section.child(
                rect()
                    .width(Size::fill())
                    .padding(12.)
                    .spacing(10.)
                    .corner_radius(10.)
                    .border(Border::new().fill(palette.border).width(1.).alignment(BorderAlignment::Inner))
                    .child(
                        label()
                            .text(i18n::tr(
                                "Use these settings on this device? They replace how it looks and behaves; its name, network, folders, pairings and identity stay as they are.",
                            ))
                            .color(palette.text)
                            .font_size(14.),
                    )
                    .child(
                        rect()
                            .horizontal()
                            .spacing(8.)
                            .child(Button::new().child(i18n::tr("Cancel")).on_press(cancel))
                            .child(Button::new().enabled(writable).child(i18n::tr("Apply")).on_press(apply).filled()),
                    ),
            );
        }
        if let Some(sentence) = refused.read().clone() {
            section = section.child(
                label()
                    .text(i18n::tr(&sentence).to_owned())
                    .color(palette.bad)
                    .font_size(13.),
            );
        } else if let Some(said) = *note.read() {
            section = section.child(
                label()
                    .text(said.text())
                    .color(if said.bad() {
                        palette.bad
                    } else {
                        palette.good
                    })
                    .font_size(13.),
            );
        }
        section
    }
}
