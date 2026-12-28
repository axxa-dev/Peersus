//! Controls shared by the settings tabs and replies to local actions.
use crate::{
    link::{Link, UrlOpener},
    native::{
        Action,
        flow::{BUTTON, Flow},
        room::Cx,
        shell::Frame,
    },
};
use xen::{Element, Rect, Replies, RowFlow};

/// The latest action owns the reply line. A late reply cannot erase the result of a newer choice.
#[derive(Default)]
pub(crate) struct Notice {
    pending: Replies<Option<&'static str>>,
    words: Option<&'static str>,
}

impl Notice {
    pub(crate) fn set(&mut self, words: Option<&'static str>) {
        self.pending.cancel();
        self.words = words;
    }

    pub(crate) fn read(&mut self) -> Option<&'static str> {
        if let Some(words) = self.pending.take() {
            self.set(words);
        }
        self.words
    }

    pub(crate) fn run<F>(&mut self, cx: &Cx<'_>, job: F)
    where
        F: Future<Output = Option<&'static str>> + Send + 'static,
    {
        let Some(link) = cx.link else { return };
        let send = self.pending.start(cx.redraw);
        link.executor().spawn(async move { send(job.await) });
    }

    /// Only application-owned addresses and the owner's diagnostics folder are opened here, never extension text.
    pub(crate) fn open(
        &mut self,
        cx: &Cx<'_>,
        opener: Option<&UrlOpener>,
        address: &str,
        failure: &'static str,
    ) {
        if let Some(reason) = cx.link.and_then(Link::external_input_error) {
            self.set(Some(reason));
        } else if let Some(opener) = opener {
            self.set((!opener.open(address)).then_some(failure));
        } else {
            #[cfg(target_os = "android")]
            self.set(Some(failure));
            #[cfg(not(target_os = "android"))]
            {
                let address = address.to_owned();
                self.run(cx, async move {
                    (!Cx::open_desktop(&address).await).then_some(failure)
                });
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
impl Cx<'_> {
    /// Ask the desktop to open one validated address, without going through a shell.
    pub(crate) async fn open_desktop(address: &str) -> bool {
        use std::{process::Stdio, time::Duration};
        #[cfg(target_os = "macos")]
        let mut command = tokio::process::Command::new("open");
        #[cfg(windows)]
        let mut command = {
            let mut command = tokio::process::Command::new("rundll32.exe");
            command.arg("url.dll,FileProtocolHandler");
            command
        };
        #[cfg(not(any(windows, target_os = "macos")))]
        let mut command = tokio::process::Command::new("xdg-open");
        command
            .arg(address)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let status = peersus_diagnostics::system_copy::as_before(|| command.status());
        matches!(tokio::time::timeout(Duration::from_secs(10), status).await, Ok(Ok(status)) if status.success())
    }
}

impl Frame<'_> {
    /// Use the language chosen at frame start, even if a background import finishes halfway through the frame.
    pub(in crate::native::settings) fn tab_language(
        &self,
        view: &crate::view::View,
    ) -> crate::i18n::Shown {
        crate::i18n::Shown {
            language: self.language,
            revision: view.languages.revision,
        }
    }

    /// Switches reflect only the snapshot: a refused patch never leaves one showing the wrong state.
    pub(in crate::native::settings) fn tab_toggle(
        &mut self,
        flow: &mut Flow,
        title: &str,
        detail: &str,
        on: bool,
        action: crate::native::settings::Act,
        enabled: bool,
    ) {
        let palette = self.palette;
        let title = self.tr(title);
        let top = flow.y;
        let mut column = Flow {
            x: flow.x,
            w: (flow.w - 60.).max(0.),
            y: top,
            draw: flow.draw,
        };
        self.words(
            &mut column,
            title,
            15.,
            palette.text,
            self.form != crate::view::Form::Wide,
        );
        column.gap(4.);
        self.words(&mut column, detail, 13., palette.muted, false);
        let row = flow.take((column.y - top).max(36.));
        if flow.draw {
            let place = row.at((row.w - 46.).max(0.), (row.h - 26.) / 2., 46., 26.);
            self.setting_track(place, title, on, action, enabled);
        }
    }

    /// Keep a translated button whole when it can fit on the next line, wrapping its text only as a last resort.
    pub(in crate::native::settings) fn tab_actions(
        &mut self,
        flow: &mut Flow,
        actions: &[(&str, Action, bool)],
    ) {
        let mut row = RowFlow::new((flow.x, flow.y), flow.w, 8., 8.);
        for &(name, action, enabled) in actions {
            let text = self.tr(name);
            let place = self.tab_button_place(&mut row, text);
            if flow.draw {
                self.tab_button(place, text, action, enabled);
            }
        }
        flow.y = row.bottom();
    }

    pub(in crate::native::settings) fn tab_button_place(
        &self,
        row: &mut RowFlow,
        text: &str,
    ) -> Rect {
        let width = self.button_width(text);
        let height = if width > row.width() {
            let wrapped = self
                .faces
                .regular
                .wrap(text, 14., (row.width() - 22.).max(1.));
            self.label(&wrapped, 14., self.palette.text, false)
                .measure_in(self.scene)
                .height
                + 12.
        } else {
            BUTTON
        };
        row.place(width, height.max(BUTTON))
    }

    pub(in crate::native::settings) fn tab_button(
        &mut self,
        place: Rect,
        text: &str,
        action: Action,
        enabled: bool,
    ) {
        if place.h <= BUTTON {
            self.button(place, text, action, enabled);
        } else {
            let wrapped = self.faces.regular.wrap(text, 14., (place.w - 22.).max(1.));
            let theme = self.kit();
            let label = self.label(
                &wrapped,
                14.,
                if enabled {
                    self.palette.text
                } else {
                    self.palette.muted
                },
                false,
            );
            xen_kit::Button::new(action, label.align(xen::Align::Center), &theme)
                .named(text)
                .enabled(enabled)
                .paint(self.scene, place);
        }
    }
}
