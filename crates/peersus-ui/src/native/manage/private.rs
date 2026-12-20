//! The development catalogue is opt-in. The editor never lends its contents to a label or the clipboard.
use super::*;
use peersus_core::{model::SecretText, private_store::PrivateCatalog};
use zeroize::Zeroize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Open,
    Save,
    Cancel,
}

#[derive(Default)]
pub(super) struct Catalog {
    token: Option<Editor>,
    applying: Option<oneshot::Receiver<Result<(), String>>>,
    status: Option<String>,
}

impl Drop for Catalog {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Catalog {
    fn clear(&mut self) {
        if let Some(mut editor) = self.token.take() {
            editor.drain().zeroize();
        }
    }

    pub(super) fn close(&mut self) {
        self.clear();
        self.status = None;
    }

    pub(super) fn editor(&mut self) -> Option<&mut Editor> {
        if self.applying.is_some() {
            return None;
        }
        self.token.as_mut()
    }

    pub(super) fn answer(&mut self) {
        if let Some(receiver) = &mut self.applying {
            match receiver.try_recv() {
                Err(oneshot::error::TryRecvError::Empty) => (),
                result => {
                    self.applying = None;
                    self.status = Some(match result {
                        Ok(Ok(())) => "Token saved securely and applied. The extension listing is updating in the background.".into(),
                        Ok(Err(words)) => words,
                        Err(_) => "Application stopped".into(),
                    });
                }
            }
        }
    }

    pub(super) fn press(&mut self, act: Act, owner: &Owner) {
        if self.applying.is_some() {
            return;
        }
        match act {
            Act::Open if self.token.is_none() => {
                self.token = Some(Editor::new(InputKind::Password, ""));
                self.status = None;
            }
            Act::Cancel | Act::Open => self.close(),
            Act::Save => {
                let Some(editor) = &mut self.token else {
                    return;
                };
                let Some(token) = SecretText::new(editor.text()) else {
                    self.status =
                        Some("The GitHub token must be a single line of at most 512 bytes".into());
                    return;
                };
                let source = PrivateCatalog {
                    repository: "axxa-dev/Peersus".into(),
                    directory: "extension".into(),
                    revision: "extensions".into(),
                    token,
                    // Public verification key for the private development catalogue, not part of product builds.
                    public_key: [
                        18, 166, 4, 59, 248, 80, 183, 87, 204, 114, 191, 16, 53, 156, 137, 127, 22,
                        191, 111, 8, 216, 244, 231, 67, 173, 102, 242, 24, 221, 40, 51, 107,
                    ],
                };
                if let Err(words) = source.validate() {
                    self.status = Some(words.into());
                    return;
                }
                editor.drain().zeroize();
                let Some(link) = &owner.link else {
                    self.status = Some("Application stopped".into());
                    return;
                };
                if let Some(words) = link.external_input_error() {
                    self.status = Some(words.into());
                    return;
                }
                self.status = None;
                self.applying = Some(reply(
                    link,
                    owner.redraw.clone(),
                    link.configure_private_store(source),
                ));
            }
        }
    }

    pub(super) fn draw(&mut self, frame: &mut Frame<'_>, flow: &mut Flow, active: Option<Field>) {
        let enabled = self.applying.is_none();
        let action = super::Act::Private;
        flow.gap(12.);
        frame.manager_row(
            flow,
            &[(
                frame.tr("Private development catalog"),
                action(Act::Open),
                enabled,
                false,
            )],
        );
        if let Some(editor) = &mut self.token {
            flow.gap(10.);
            frame.manager_note(flow,"Enter your read-only GitHub token. No other settings are needed here; the token stays in secure device storage.");
            flow.gap(6.);
            frame.manager_field(
                flow,
                Field::Token,
                editor,
                frame.tr("GitHub token with repository Contents: read"),
                active,
                enabled,
            );
            flow.gap(8.);
            frame.manager_row(
                flow,
                &[
                    (frame.tr("Save and apply"), action(Act::Save), enabled, true),
                    (frame.tr("Cancel"), action(Act::Cancel), enabled, false),
                ],
            );
            if let Some(words) = &self.status {
                flow.gap(6.);
                frame.manager_note(flow, words);
            }
        }
    }
}
