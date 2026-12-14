//! One on/off preference of Settings, and the row that switches it: shared by the Settings groups and the Diagnostics page.
use super::*;

/// An on/off preference that can be set from the Settings screen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Preference {
    ReducedMotion,
    Background,
    CollapseToIcons,
    AutoSave,
    SendInstantly,
    ResumeTransfers,
    TwoFingerSettings,
    BackTwiceToLeave,
    InstallDebuggableBuilds,
    UpdateAutomatically,
    RestartAfterUpdate,
    NearbySend,
    /// Shown as its own switch; saved as its opposite, `extension_pages_together`, which stays on by default.
    ExtensionPagesApart,
    PrivateMode,
    CrashCapture,
}

impl Preference {
    /// The edit that sets this preference to `on`, and changes nothing else.
    pub(crate) fn patch(self, on: bool) -> SettingsPatch {
        let mut patch = SettingsPatch::default();
        match self {
            Preference::ReducedMotion => patch.reduced_motion = Some(on),
            Preference::Background => patch.background = Some(on),
            Preference::CollapseToIcons => patch.collapse_to_icons = Some(on),
            Preference::AutoSave => patch.auto_save = Some(on),
            Preference::SendInstantly => patch.send_instantly = Some(on),
            Preference::ResumeTransfers => patch.resume_transfers = Some(on),
            Preference::TwoFingerSettings => patch.two_finger_settings = Some(on),
            Preference::BackTwiceToLeave => patch.back_twice_to_leave = Some(on),
            Preference::InstallDebuggableBuilds => patch.install_debuggable_builds = Some(on),
            Preference::UpdateAutomatically => patch.update_automatically = Some(on),
            Preference::RestartAfterUpdate => patch.restart_after_update = Some(on),
            Preference::NearbySend => patch.nearby_send = Some(on),
            Preference::ExtensionPagesApart => patch.extension_pages_together = Some(!on),
            Preference::PrivateMode => patch.private_mode = Some(on),
            Preference::CrashCapture => patch.crash_capture = Some(on),
        }
        patch
    }
}

/// One on/off preference. The switch is its own state; when the person flips it the change is
/// sent to the owner, and the saved value that comes back is what is shown afterwards.
#[derive(PartialEq)]
pub(crate) struct ToggleRow {
    pub(crate) link: Link,
    pub(crate) palette: Palette,
    pub(crate) text: &'static str,
    pub(crate) note: &'static str,
    pub(crate) on: bool,
    pub(crate) which: Preference,
}

impl Component for ToggleRow {
    fn render(&self) -> impl IntoElement {
        self.body()
            .padding(16.)
            .corner_radius(12.)
            .background(self.palette.surface)
            .border(state_border(self.palette, self.on))
    }
}

impl ToggleRow {
    pub(crate) fn body(&self) -> Rect {
        let palette = self.palette;
        // Controlled: the switch always shows the value the owner holds, and flipping it only
        // asks the owner to change it. Nothing is remembered here, so flipping it back and
        // forth always sends each change, and a refusal leaves the switch where it was.
        let (link, which) = (self.link.clone(), self.which);
        rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .child(
                rect()
                    .width(Size::flex(1.))
                    .child(
                        label()
                            .text(i18n::tr(self.text))
                            .color(palette.text)
                            .font_size(16.)
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(
                        label()
                            .text(i18n::tr(self.note))
                            .color(palette.muted)
                            .font_size(13.),
                    ),
            )
            .child(Switch::new(WritableSetter::new(
                self.on,
                move |value: bool| {
                    link.send(Command::PatchSettings {
                        patch: Box::new(which.patch(value)),
                    });
                },
            )))
    }
}

#[cfg(test)]
mod tests {
    use super::Preference;

    #[test]
    fn the_apart_switch_saves_the_opposite_of_pages_together() {
        assert_eq!(
            Preference::ExtensionPagesApart
                .patch(true)
                .extension_pages_together,
            Some(false)
        );
        assert_eq!(
            Preference::ExtensionPagesApart
                .patch(false)
                .extension_pages_together,
            Some(true)
        );
    }
}
