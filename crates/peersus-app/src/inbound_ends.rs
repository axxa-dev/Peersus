//! What the person here is told when an extension could not take what another device sent.
//!
//! An extension that gets only part of a delivery, because the network cut it, answers that it failed. The person here did
//! nothing, and the device that sent it is the one told (its stream is reset): so that failure is said to nobody. A failure
//! of a delivery that arrived whole is the extension's own fault, and is said under its name as before.
//!
//! The two ends meet in either order: the transfer that carried the bytes ends first and the extension answers after it has
//! read that end, but the event loop may take the answer before the end of the transfer. So a failure whose transfer has not
//! been seen to end is held back until it is, and a transfer that was lost is remembered until its call is answered. Both
//! are bounded: past [`MOST`] the failure is said at once, as it was before this was here.
use peersus_core::plugins::PluginId;
use std::collections::{HashMap, HashSet};

/// The most failures held back, and the most lost transfers remembered, at one time.
const MOST: usize = 64;

#[derive(Default)]
pub(crate) struct InboundEnds {
    held: HashMap<u64, (PluginId, &'static str)>,
    lost: HashSet<u64>,
}

impl InboundEnds {
    /// The extension failed what call `call` gave it, and `sentence` says so. `running`: the transfer of that call has not
    /// been seen to end yet. Returns the notice to show now, if any.
    pub(crate) fn failed(
        &mut self,
        call: u64,
        plugin: PluginId,
        sentence: &'static str,
        running: bool,
    ) -> Option<(PluginId, &'static str)> {
        if self.lost.remove(&call) {
            return None;
        }
        if running && self.held.len() < MOST {
            self.held.insert(call, (plugin, sentence));
            return None;
        }
        Some((plugin, sentence))
    }

    /// The call is over and nothing failed: nothing of it is to be remembered.
    pub(crate) fn answered(&mut self, call: u64) {
        self.lost.remove(&call);
        self.held.remove(&call);
    }

    /// The transfer of `call` ended. `lost`: the other device went away before all of it came. `receiving`: the call is still
    /// waiting for the extension's answer. Returns a notice held back for it, which is said now unless the transfer was lost.
    pub(crate) fn ended(
        &mut self,
        call: u64,
        lost: bool,
        receiving: bool,
    ) -> Option<(PluginId, &'static str)> {
        let held = self.held.remove(&call);
        if !lost {
            return held;
        }
        if held.is_none() && receiving && self.lost.len() < MOST {
            self.lost.insert(call);
        }
        None
    }

    /// The extension's process is gone: nothing it was answering is still to be said.
    pub(crate) fn forget_plugin(&mut self, plugin: &PluginId) {
        self.held.retain(|_, (held, _)| held != plugin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin() -> PluginId {
        PluginId::new("location").unwrap()
    }
    const SAID: &str = "A plugin could not complete the action";

    #[test]
    fn a_delivery_cut_by_the_network_is_said_to_nobody_whichever_end_comes_first() {
        // The transfer's end first, then the extension's answer.
        let mut ends = InboundEnds::default();
        assert_eq!(ends.ended(1, true, true), None);
        assert_eq!(ends.failed(1, plugin(), SAID, false), None);
        // The answer first, while the transfer is still known to be running.
        assert_eq!(ends.failed(2, plugin(), SAID, true), None);
        assert_eq!(ends.ended(2, true, true), None);
        // Nothing is left over from either.
        assert!(ends.held.is_empty() && ends.lost.is_empty());
    }

    #[test]
    fn a_whole_delivery_the_extension_failed_is_said_whichever_end_comes_first() {
        let mut ends = InboundEnds::default();
        assert_eq!(ends.ended(1, false, true), None);
        assert_eq!(
            ends.failed(1, plugin(), SAID, false),
            Some((plugin(), SAID))
        );
        assert_eq!(ends.failed(2, plugin(), SAID, true), None);
        assert_eq!(ends.ended(2, false, true), Some((plugin(), SAID)));
    }

    #[test]
    fn a_lost_transfer_whose_call_was_already_answered_is_not_remembered() {
        let mut ends = InboundEnds::default();
        assert_eq!(ends.ended(1, true, false), None);
        assert!(ends.lost.is_empty());
        // An answer that did not fail forgets a lost mark, so a later call of the same number is judged on its own.
        assert_eq!(ends.ended(2, true, true), None);
        ends.answered(2);
        assert_eq!(
            ends.failed(2, plugin(), SAID, false),
            Some((plugin(), SAID))
        );
    }

    #[test]
    fn past_the_bound_a_failure_is_said_at_once_and_a_restart_drops_what_was_held() {
        let mut ends = InboundEnds::default();
        for call in 0..MOST as u64 {
            assert_eq!(ends.failed(call, plugin(), SAID, true), None);
        }
        assert_eq!(
            ends.failed(999, plugin(), SAID, true),
            Some((plugin(), SAID))
        );
        ends.forget_plugin(&plugin());
        assert!(ends.held.is_empty());
    }
}
