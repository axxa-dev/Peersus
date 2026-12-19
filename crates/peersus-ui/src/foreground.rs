//! The foreground seen by any contributed element. Its permission to observe is not inferred
//! from a mounted page or a polling timer. Each native input is event-driven.

/// The activity and screen state on a platform whose renderer cannot report suspension.
/// A platform publishes changes to either fact, even if the window keeps its keyboard focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Activity {
    pub resumed: bool,
    pub screen_on: bool,
}
