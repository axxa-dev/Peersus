//! Snapshot-driven notifications: startup history is not a new receipt, progress is not a new offer.
use peersus_core::model::{Transfer, TransferState};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Tracker {
    initialized: bool,
    /// The offers that waited when the notification was last issued: a changed set is a changed notification, even at the same count,
    /// since its buttons answer one offer and must never answer one that is gone.
    waiting: Option<BTreeSet<String>>,
    completed: BTreeSet<String>,
}

pub struct Notice<'a> {
    pub waiting: i32,
    pub received: i32,
    pub newest: &'a str,
    pub items: &'a str,
    pub text_waiting: bool,
    pub text_received: bool,
}

impl Tracker {
    pub fn resend(&mut self) {
        self.waiting = None;
    }

    /// Commit delivery only when the bridge succeeds; an unavailable Activity must not lose receipts. `size` says a number of bytes in
    /// words: it is given and not looked up, so that this file stands alone and can be tried from any crate. `answered` says whether an
    /// offer was accepted here and is on its way (a folder being chosen for it, an Accept not yet served): it is no longer announced,
    /// even while the owner still holds it as offered, so that the notification goes at the Accept and does not come back.
    pub fn update(
        &mut self,
        transfers: &[Transfer],
        size: impl Fn(u64) -> String,
        text_label: &str,
        answered: impl Fn(&str) -> bool,
        deliver: impl FnOnce(Notice<'_>) -> bool,
    ) {
        // The offer with the latest deadline: offers expire after the same time, so it is the one that arrived last. Ties go to the
        // greater id, so that the choice does not depend on the order of the list.
        let offered: Vec<&Transfer> = transfers
            .iter()
            .filter(|transfer| {
                transfer.incoming
                    && transfer.state == TransferState::Offered
                    && !answered(&transfer.id)
            })
            .collect();
        let waiting: BTreeSet<String> =
            offered.iter().map(|transfer| transfer.id.clone()).collect();
        let newest = offered
            .iter()
            .max_by(|a, b| {
                a.expires_at
                    .cmp(&b.expires_at)
                    .then_with(|| a.id.cmp(&b.id))
            })
            .map_or("", |transfer| transfer.id.as_str());
        // One line for each file that waits: its transfer id, where it goes beneath the folder it is received into with its name, and its size,
        // tab separated. The panel answers for each file by the id; the notification shows the last two. Sorted by place, so the list does not
        // move when the owner publishes the transfers in another order.
        let mut lines: Vec<(String, String)> = offered
            .iter()
            .map(|transfer| {
                let place = if transfer.item.is_file() {
                    transfer
                        .folders
                        .iter()
                        .map(String::as_str)
                        .chain(std::iter::once(transfer.name.as_str()))
                        .collect::<Vec<_>>()
                        .join("/")
                } else {
                    text_label.to_owned()
                };
                (
                    place.clone(),
                    format!("{}\t{place}\t{}", transfer.id, size(transfer.bytes)),
                )
            })
            .collect();
        lines.sort();
        let files = lines
            .into_iter()
            .map(|(_, line)| line)
            .collect::<Vec<_>>()
            .join("\n");
        let completed: BTreeSet<_> = transfers
            .iter()
            .filter(|transfer| transfer.incoming && transfer.state == TransferState::Complete)
            .map(|transfer| transfer.id.clone())
            .collect();
        if !self.initialized {
            self.completed.clone_from(&completed);
            self.initialized = true;
        }
        let received = completed.difference(&self.completed).count();
        if self.waiting.as_ref() == Some(&waiting) && received == 0 {
            self.completed = completed;
            return;
        }
        if deliver(Notice {
            waiting: waiting.len().min(i32::MAX as usize) as i32,
            received: received.min(i32::MAX as usize) as i32,
            newest,
            items: &files,
            text_waiting: offered.iter().any(|transfer| !transfer.item.is_file()),
            text_received: received > 0
                && transfers.iter().any(|transfer| {
                    !transfer.item.is_file()
                        && completed.contains(&transfer.id)
                        && !self.completed.contains(&transfer.id)
                }),
        }) {
            self.completed = completed;
            self.waiting = Some(waiting);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peersus_core::model::{PeerId, ReceivedText, TransferItem, TransferText};

    #[test]
    fn a_background_text_offer_and_receipt_are_typed_but_never_announce_the_contents() {
        let body = "The notice must not display these words";
        let mut row = Transfer {
            id: "offer".into(),
            peer: PeerId("sender".into()),
            peer_name: None,
            item: TransferItem::Text { received: None },
            name: String::new(),
            folders: vec![],
            bytes: body.len() as u64,
            completed_bytes: 0,
            incoming: true,
            state: TransferState::Offered,
            started_at: 0,
            code: None,
            expires_at: None,
            saved_as: None,
            placed_at: None,
        };
        let mut tracker = Tracker::default();
        tracker.update(
            std::slice::from_ref(&row),
            |bytes| bytes.to_string(),
            "Text",
            |_| false,
            |notice| {
                assert_eq!(
                    (notice.waiting, notice.received, notice.newest),
                    (1, 0, "offer")
                );
                assert!(notice.text_waiting && !notice.text_received);
                assert_eq!(notice.items, format!("offer\tText\t{}", row.bytes));
                true
            },
        );
        row.state = TransferState::Complete;
        row.item = TransferItem::Text {
            received: Some(ReceivedText {
                text: TransferText::try_from(body.to_owned()).unwrap(),
                dismissed: false,
            }),
        };
        tracker.update(
            &[row],
            |bytes| bytes.to_string(),
            "Text",
            |_| false,
            |notice| {
                assert_eq!((notice.waiting, notice.received), (0, 1));
                assert!(!notice.text_waiting && notice.text_received);
                assert!(notice.items.is_empty());
                true
            },
        );
    }
    #[test]
    fn an_accepted_offer_is_not_announced_again_while_its_folder_is_chosen() {
        let offer = |id: &str| Transfer {
            id: id.into(),
            peer: PeerId("sender".into()),
            peer_name: None,
            item: TransferItem::File,
            name: format!("{id}.txt"),
            folders: vec![],
            bytes: 3,
            completed_bytes: 0,
            incoming: true,
            state: TransferState::Offered,
            started_at: 0,
            code: None,
            expires_at: None,
            saved_as: None,
            placed_at: None,
        };
        let rows = [offer("first"), offer("second")];
        let mut tracker = Tracker::default();
        let mut told = Vec::new();
        let update = |tracker: &mut Tracker, answering: &[&str], told: &mut Vec<i32>| {
            tracker.update(
                &rows,
                |bytes| bytes.to_string(),
                "Text",
                |id| answering.contains(&id),
                |notice| {
                    told.push(notice.waiting);
                    true
                },
            );
        };
        update(&mut tracker, &[], &mut told);
        // Accept pressed on "first": the notification is made again without it, once.
        update(&mut tracker, &["first"], &mut told);
        update(&mut tracker, &["first"], &mut told);
        // The window came back (`platform_ready`): the notification is issued again, still without the accepted offer.
        tracker.resend();
        update(&mut tracker, &["first"], &mut told);
        // Both accepted: nothing waits, so the notification goes.
        update(&mut tracker, &["first", "second"], &mut told);
        assert_eq!(told, [2, 1, 1, 0]);
    }
}
