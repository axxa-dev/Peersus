//! What the parts of the window share: the reach each has outside itself when the person does something, and the
//! state of every part, lent to the frame that draws them.
use super::{manage, peers, receive, send, settings, transfers};
use crate::{Page, link::Link, view::View};
use peersus_core::model::Command;
use xen::{Redraw, WindowCommand};

/// What a part of the window can reach when the person did something to it.
pub(crate) struct Cx<'a> {
    /// What the window showed when the person did it.
    pub(crate) view: Option<&'a View>,
    pub(crate) link: Option<&'a Link>,
    /// The place of the navigation that is open: a part writes another to go there.
    pub(crate) page: &'a mut Page,
    /// What the window itself is asked to do next (close, minimise, drag).
    pub(crate) window: &'a mut Option<WindowCommand>,
    /// Asks for a frame from any thread; absent before the window exists.
    pub(crate) redraw: Option<&'a Redraw>,
}

impl Cx<'_> {
    /// Asks the owner to do `command`, without waiting for its answer. Nothing is asked with no owner.
    pub(crate) fn ask(&self, command: Command) {
        if let Some(link) = self.link {
            link.send(command);
        }
    }
}

/// The state of every part, for the frame that draws them.
pub(crate) struct Rooms<'a> {
    pub(super) chrome: &'a mut super::chrome::State,
    pub(crate) send: &'a mut send::State,
    pub(crate) receive: &'a mut receive::State,
    pub(crate) peers: &'a mut peers::State,
    pub(crate) transfers: &'a mut transfers::State,
    pub(crate) settings: &'a mut settings::State,
    pub(crate) manage: &'a mut manage::State,
}
