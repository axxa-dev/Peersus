//! The Receive page: how another device reaches this one, and what it offers.
mod actions;
mod code;
mod offer;
mod page;
#[cfg(target_os = "linux")]
pub(crate) mod panel;
mod receipt;
#[cfg(test)]
mod tests;

pub(super) use actions::{answer, text_action};
pub(super) use code::{CodeScan, Drawn, ScannerTap};

use super::{Action, flow::PageArea, room::Cx, shell::Frame, transfers};
use crate::{
    Page,
    link::{Link, Platform},
    view::{self, ReceiveJump, View},
};
use peersus_core::bindings::AppAction;
use xen::{Editor, Event, KeyValue, Keystroke, NamedKey, Rect, Redraw, Replies};

/// A queue or a text receipt may be replaced during a press. Its revision is
/// part of the target so that the release cannot answer a different question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Scroll,
    Code,
    Join,
    Scan,
    Stop,
    Here(transfers::HereAct),
    Offer(u64, offer::Button),
    Text(u64, receipt::Button),
    #[cfg(target_os = "linux")]
    Panel(panel::Button),
}

/// The shell owns the notices that outlive a page or the offer they concern.
pub(crate) enum Wish {
    Notice(String),
}

#[derive(Default)]
pub(crate) struct State {
    platform: Option<Platform>,
    page: page::Receive,
    jump: ReceiveJump,
    offer: offer::Offer,
    receipt: receipt::Receipt,
    wishes: Vec<Wish>,
    not_delivered: Option<String>,
    sample: bool,
}

impl State {
    /// A receipt owns Back and the keyboard. An ordinary offer does not.
    pub(super) fn modal(&self) -> bool {
        self.receipt.open()
    }

    /// Release the modal without dismissing the receipt in the owner's record.
    pub(super) fn owner_stopped(&mut self) {
        self.receipt.clear();
    }

    pub(super) fn platform(&mut self, platform: &Platform) {
        self.platform = Some(platform.clone());
        self.page.here.platform(platform);
    }

    pub(super) fn mounted(&mut self, _redraw: Redraw, link: Option<&Link>) {
        self.sample =
            link.is_some() && std::env::var("PEERSUS_OFFER").is_ok_and(|value| value == "1");
    }

    pub(super) fn refreshed(&mut self, view: &View, _link: Option<&Link>) {
        // The last offer already contains every previously acceptable transfer;
        // there is no need to retain or copy the rest of the history.
        if self.offer.accepted(&view.transfers) {
            self.jump = ReceiveJump::ToPage;
        }
        let offered = if std::mem::take(&mut self.sample) {
            Some(view::sample_offer(offer::now().as_secs()))
        } else {
            view::offered_now(view)
        };
        self.offer.refresh(offered, view);
        self.receipt.refresh(view);
        if self.receipt.open() {
            self.page.active = false;
        }
        self.page.items_changed = true;
        if let Some(sink) = self.platform.as_ref().and_then(|p| p.folder_sink.as_ref()) {
            for handoff in view::handoffs(&view.transfers, |id| sink.picked.destination_for(id)) {
                (sink.deliver)(&handoff);
            }
            for item in &view.transfers {
                if item.incoming
                    && matches!(item.phase, view::Phase::Cancelled | view::Phase::Failed(_))
                {
                    sink.picked.forget(&item.id);
                }
            }
        }
    }

    /// Bridge notifications and asynchronous replies request a frame even
    /// when the owner's snapshot did not change. An idle frame starts no work.
    pub(super) fn settled(&mut self, cx: &mut Cx<'_>) -> bool {
        let mut changed = false;
        if self.jump == ReceiveJump::ToPage {
            *cx.page = Page::Receive;
            self.jump = ReceiveJump::ToList;
            changed = true;
        }
        if let Some(sink) = self.platform.as_ref().and_then(|p| p.folder_sink.as_ref()) {
            let results = sink.picked.take_delivered();
            if !results.is_empty() {
                let before = self.not_delivered.is_some();
                self.not_delivered = view::delivery_note(self.not_delivered.take(), &results);
                if !before && let Some(message) = &self.not_delivered {
                    self.wishes.push(Wish::Notice(message.clone()));
                    changed = true;
                }
            }
        }
        changed |= self
            .offer
            .settled(cx, self.platform.as_ref(), &mut self.wishes);
        changed |= self.receipt.settled();
        if *cx.page == Page::Receive {
            changed |= self.page.settled(cx);
        }
        changed
    }

    /// Nothing on another page keeps the field, its keyboard or the camera.
    pub(super) fn page(&mut self, open: Page) {
        if open != Page::Receive {
            if self.jump == ReceiveJump::ToList {
                self.jump = ReceiveJump::Nowhere;
            }
            if self.page.shown {
                self.page = page::Receive::default();
                if let Some(platform) = &self.platform {
                    self.page.here.platform(platform);
                }
            }
        }
    }

    pub(super) fn wishes(&mut self) -> std::vec::Drain<'_, Wish> {
        self.wishes.drain(..)
    }

    pub(super) fn bound(&mut self, action: AppAction, cx: &mut Cx<'_>) -> bool {
        match action {
            AppAction::ShowReceive => {
                *cx.page = Page::Receive;
                true
            }
            AppAction::AcceptOffer | AppAction::DeclineOffer => {
                self.offer.bound(action, cx, self.platform.as_ref())
            }
            AppAction::ShowSend => false,
        }
    }

    pub(super) fn back(&mut self, cx: &mut Cx<'_>) -> bool {
        if self.receipt.open() {
            return self.receipt.close(cx);
        }
        if *cx.page == Page::Receive && self.page.active {
            self.page.active = false;
            return true;
        }
        false
    }

    pub(super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        match act {
            Act::Text(revision, button) => {
                self.receipt
                    .event(revision, button, event, cx, self.platform.as_ref())
            }
            _ if self.receipt.open() => false,
            Act::Offer(revision, button) => {
                self.offer
                    .event(revision, button, event, cx, self.platform.as_ref())
            }
            _ if *cx.page == Page::Receive => {
                self.page.event(act, event, cx, self.platform.as_ref())
            }
            _ => false,
        }
    }

    pub(super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        (self.page.active && !self.receipt.open()).then_some((Act::Code, &mut self.page.code))
    }

    pub(super) fn key(&mut self, key: &Keystroke<'_>, cx: &mut Cx<'_>) -> bool {
        self.receipt.open()
            && matches!(
                key.key,
                KeyValue::Named(NamedKey::Escape | NamedKey::GoBack)
            )
            && self.back(cx)
    }
}

impl Frame<'_> {
    pub(super) fn receive(
        &mut self,
        view: &View,
        area: PageArea,
        state: &mut State,
    ) -> super::flow::PageRange {
        self.receive_page(
            view,
            area,
            &mut state.page,
            &mut state.jump,
            state.platform.as_ref().is_some_and(|p| p.camera.is_some()),
        )
    }

    pub(super) fn window_offer(&self, state: &State, room: Rect) -> offer::Layout {
        self.offer_layout(&state.offer, room.w, room.h * 0.45)
    }

    /// The offer does not take the whole screen. A received text does: the
    /// person dismisses one receipt before reading the next or going elsewhere.
    pub(super) fn receive_over(&mut self, state: &mut State, row: Option<(Rect, offer::Layout)>) {
        if let Some((rect, layout)) = row {
            self.offer_bar(&mut state.offer, rect, layout, None);
        }
        self.arrival(&mut state.receipt);
    }
}
