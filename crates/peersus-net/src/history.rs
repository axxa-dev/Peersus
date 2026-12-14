//! Bounded transfer history; interrupted transfers never reopen as running.
use peersus_core::model::{Transfer, TransferItem, TransferState};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
    path::PathBuf,
};

const MAX_RECORDS: usize = 1000;
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    transfers: Vec<Transfer>,
}

/// The on-disk shape without cloning every entry solely for serialization.
#[derive(Serialize)]
struct BorrowedDocument<'a> {
    version: u32,
    transfers: &'a [Transfer],
}

pub struct History {
    path: PathBuf,
    transfers: Vec<Transfer>,
}

impl History {
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let mut transfers = match File::open(&path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_BYTES {
                    return Err(invalid());
                }
                let document: Document = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                if document.version != 1 || document.transfers.len() > MAX_RECORDS {
                    return Err(invalid());
                }
                document.transfers
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        for transfer in &mut transfers {
            // The generation of a files code counts codes made by THIS run of the application and starts again from zero at
            // the next. A record that kept it would be taken, by the first code of the next run, for one of that code's: a code
            // never drawn would open as sent or stopped. What came of which code is only known while the code is.
            transfer.code = None;
            if transfer.state.is_held() {
                transfer.state = TransferState::Failed {
                    reason: "Application stopped before transfer completion".into(),
                };
            }
        }
        Ok(Self { path, transfers })
    }

    pub fn entries(&self) -> &[Transfer] {
        &self.transfers
    }

    /// Persist a full candidate before publishing it to clients.
    pub fn record(&mut self, transfer: Transfer) -> io::Result<()> {
        let mut candidate = self.transfers.clone();
        let updated = if let Some(index) = candidate.iter().position(|item| item.id == transfer.id)
        {
            candidate[index] = transfer;
            index
        } else {
            if candidate.len() == MAX_RECORDS {
                let removable = candidate
                    .iter()
                    .position(|item| !item.state.is_held())
                    .ok_or_else(|| io::Error::other("Too many active transfers"))?;
                candidate.remove(removable);
            }
            candidate.push(transfer);
            candidate.len() - 1
        };
        let mut bytes = encode(&candidate)?;
        if bytes.len() as u64 > MAX_BYTES {
            // A large receipt can fill the byte budget sooner than the row count.
            // Keep the new record and active transfers; age out old completed entries.
            let mut excess = bytes.len() - MAX_BYTES as usize;
            let mut remove = Vec::new();
            for (index, item) in candidate.iter().enumerate() {
                if index != updated && !item.state.is_held() {
                    let size = serde_json::to_vec(item).map_err(|_| invalid())?.len();
                    excess = excess.saturating_sub(size + 1); // Includes the delimiting comma.
                    remove.push(index);
                    if excess == 0 {
                        break;
                    }
                }
            }
            if excess != 0 {
                return Err(invalid());
            }
            for index in remove.into_iter().rev() {
                candidate.remove(index);
            }
            bytes = encode(&candidate)?;
        }
        crate::atomic::write(&self.path, &bytes)?;
        self.transfers = candidate;
        Ok(())
    }

    pub fn dismiss_received_text(&mut self, id: &str) -> io::Result<()> {
        let gone = || io::Error::new(io::ErrorKind::NotFound, "Text receipt not found");
        let mut transfer = self
            .transfers
            .iter()
            .find(|item| item.id == id && item.incoming && item.state == TransferState::Complete)
            .cloned()
            .ok_or_else(gone)?;
        let TransferItem::Text {
            received: Some(received),
        } = &mut transfer.item
        else {
            return Err(gone());
        };
        if received.dismissed {
            return Ok(());
        }
        received.dismissed = true;
        self.record(transfer)
    }

    /// Record where the platform put the received file `id` (see `Transfer::placed_at`): only for a file that came in and arrived
    /// whole, and only an address a platform gives. Said again with the same address, nothing is written.
    pub fn place(&mut self, id: &str, address: &str) -> io::Result<()> {
        if !peersus_core::model::is_placed_address(address) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not an address of a placed file",
            ));
        }
        let mut transfer = self
            .transfers
            .iter()
            .find(|item| {
                item.id == id
                    && item.incoming
                    && item.state == TransferState::Complete
                    && item.item.is_file()
            })
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No received file to place"))?;
        if transfer.placed_at.as_deref() == Some(address) {
            return Ok(());
        }
        transfer.placed_at = Some(address.to_owned());
        self.record(transfer)
    }

    /// Forget every transfer that is over (done, cancelled or failed) and keep the ones still waiting or moving: those are still
    /// being worked on and a record of them is what the screen and the owner follow. Persisted before it is published, as for
    /// `record`. Returns how many were forgotten.
    pub fn clear_finished(&mut self) -> io::Result<usize> {
        let kept: Vec<Transfer> = self
            .transfers
            .iter()
            .filter(|item| item.state.is_held())
            .cloned()
            .collect();
        let forgotten = self.transfers.len() - kept.len();
        if forgotten == 0 {
            return Ok(0);
        }
        let bytes = encode(&kept)?;
        crate::atomic::write(&self.path, &bytes)?;
        self.transfers = kept;
        Ok(forgotten)
    }

    /// Forget every record that was with `peer`, over or not: its device was forgotten, and nothing of what passed with it is to be
    /// found again, by a screen or by the log that is kept of each device from this list. The caller has stopped every task of that
    /// device first (see `TransferTasks::cancel_peer`), so that none is left to write a last state here and bring a record back; a
    /// row left behind by an exception for "still going" would have no task to end it, and at the next start would open as failed and
    /// seed the log again. Persisted before it is published, as for `record`. Returns how many were forgotten.
    pub fn forget_peer(&mut self, peer: &peersus_core::model::PeerId) -> io::Result<usize> {
        let kept: Vec<Transfer> = self
            .transfers
            .iter()
            .filter(|item| &item.peer != peer)
            .cloned()
            .collect();
        let forgotten = self.transfers.len() - kept.len();
        if forgotten == 0 {
            return Ok(0);
        }
        let bytes = encode(&kept)?;
        crate::atomic::write(&self.path, &bytes)?;
        self.transfers = kept;
        Ok(forgotten)
    }
}

fn encode(transfers: &[Transfer]) -> io::Result<Vec<u8>> {
    serde_json::to_vec(&BorrowedDocument {
        version: 1,
        transfers,
    })
    .map_err(|_| invalid())
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Transfer history is invalid; original preserved",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use peersus_core::model::PeerId;

    fn transfer(state: TransferState) -> Transfer {
        Transfer {
            id: "one".into(),
            peer: PeerId("test-peer".into()),
            peer_name: None,
            item: TransferItem::File,
            name: "example.txt".into(),
            folders: Vec::new(),
            bytes: 10,
            completed_bytes: 0,
            incoming: true,
            state,
            started_at: 1,
            code: None,
            expires_at: None,
            saved_as: None,
            placed_at: None,
        }
    }

    #[test]
    fn interrupted_transfers_reopen_as_failed_and_updates_replace() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("history.json");
        let mut history = History::open(&path).unwrap();
        history.record(transfer(TransferState::Offered)).unwrap();
        history.record(transfer(TransferState::Running)).unwrap();
        let reopened = History::open(&path).unwrap();
        assert_eq!(reopened.entries().len(), 1);
        assert!(matches!(
            reopened.entries()[0].state,
            TransferState::Failed { .. }
        ));
        history.record(transfer(TransferState::Complete)).unwrap();
        assert_eq!(
            History::open(path).unwrap().entries()[0].state,
            TransferState::Complete
        );
    }

    #[test]
    fn where_the_platform_put_a_file_is_kept_only_for_a_file_that_arrived_whole_here_and_is_read_back()
     {
        const ADDRESS: &str = "content://media/external_primary/downloads/42";
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("history.json");
        let mut history = History::open(&path).unwrap();
        // Still moving: nothing was placed.
        history.record(transfer(TransferState::Running)).unwrap();
        assert_eq!(
            history.place("one", ADDRESS).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        history.record(transfer(TransferState::Complete)).unwrap();
        // Not an address a platform gives: refused, and nothing is written.
        for refused in ["/sdcard/Download/example.txt", "file:///sdcard/a", ""] {
            assert_eq!(
                history.place("one", refused).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "{refused:?}"
            );
        }
        assert_eq!(history.entries()[0].placed_file(), None);
        assert_eq!(
            history.place("other", ADDRESS).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        history.place("one", ADDRESS).unwrap();
        history.place("one", ADDRESS).unwrap();
        assert_eq!(history.entries()[0].placed_file(), Some(ADDRESS));
        // Kept for the next run: the file is opened from the history long after it arrived.
        let reopened = History::open(&path).unwrap();
        assert_eq!(reopened.entries()[0].placed_file(), Some(ADDRESS));

        // One that went out, or a text, has no file placed here whatever is said of it.
        let mut sent = History::open(directory.path().join("sent.json")).unwrap();
        sent.record(Transfer {
            incoming: false,
            ..transfer(TransferState::Complete)
        })
        .unwrap();
        assert_eq!(
            sent.place("one", ADDRESS).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn corrupt_history_is_preserved() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("history.json");
        std::fs::write(&path, b"invalid").unwrap();
        assert!(History::open(&path).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"invalid");
    }

    #[test]
    fn which_code_a_transfer_came_of_is_kept_while_the_run_lasts_and_forgotten_at_the_next() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("history.json");
        let mut history = History::open(&path).unwrap();
        history
            .record(Transfer {
                code: Some(1),
                ..transfer(TransferState::Complete)
            })
            .unwrap();
        // Within the run it is there, for the screen that drew that code to find its files by.
        assert_eq!(history.entries()[0].code, Some(1));
        // A new run counts codes from zero again: nothing it loads may claim to be of one of ITS codes.
        let reopened = History::open(&path).unwrap();
        assert_eq!(
            reopened.entries()[0].code,
            None,
            "a record of an earlier run was taken for one of the new run's code"
        );
        // Only that: the rest of the record is as it was.
        assert_eq!(reopened.entries()[0].state, TransferState::Complete);
        assert_eq!(reopened.entries()[0].name, "example.txt");
    }

    #[test]
    fn clearing_forgets_what_is_over_and_keeps_what_is_still_going_and_survives_a_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("history.json");
        let mut history = History::open(&path).unwrap();
        let named = |id: &str, state| Transfer {
            id: id.into(),
            ..transfer(state)
        };
        history
            .record(named("done", TransferState::Complete))
            .unwrap();
        history
            .record(named("cancelled", TransferState::Cancelled))
            .unwrap();
        history
            .record(named(
                "failed",
                TransferState::Failed { reason: "x".into() },
            ))
            .unwrap();
        history
            .record(named("waiting", TransferState::Offered))
            .unwrap();
        history
            .record(named("moving", TransferState::Running))
            .unwrap();
        assert_eq!(history.clear_finished().unwrap(), 3);
        let ids: Vec<&str> = history
            .entries()
            .iter()
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["waiting", "moving"],
            "what was over stayed, or what was going was forgotten"
        );
        // What was written is what is kept: a reopened history has the same two (as failed, as for any that was interrupted).
        let reopened = History::open(&path).unwrap();
        let ids: Vec<&str> = reopened
            .entries()
            .iter()
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(ids, ["waiting", "moving"]);
        // Nothing over, nothing to do: it says so and writes nothing.
        assert_eq!(history.clear_finished().unwrap(), 0);
    }

    #[test]
    fn maximum_text_records_age_out_by_encoded_size_without_removing_active_transfers() {
        use peersus_core::model::{MAX_TRANSFER_TEXT_BYTES, ReceivedText, TransferText};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("history.json");
        let mut history = History::open(&path).unwrap();
        history.record(transfer(TransferState::Running)).unwrap();
        let text = TransferText::try_from("\u{1}".repeat(MAX_TRANSFER_TEXT_BYTES)).unwrap();
        let mut row = Transfer {
            item: TransferItem::Text {
                received: Some(ReceivedText {
                    text,
                    dismissed: false,
                }),
            },
            name: String::new(),
            bytes: MAX_TRANSFER_TEXT_BYTES as u64,
            completed_bytes: MAX_TRANSFER_TEXT_BYTES as u64,
            ..transfer(TransferState::Complete)
        };
        for index in 0..8 {
            row.id = format!("receipt-{index}");
            history.record(row.clone()).unwrap();
        }
        assert!(std::fs::metadata(&path).unwrap().len() <= MAX_BYTES);
        assert_eq!(history.entries()[0].state, TransferState::Running);
        let reopened = History::open(&path).unwrap();
        assert!(!reopened.entries().iter().any(|item| item.id == "receipt-0"));
        assert_eq!(reopened.entries().last(), Some(&row));
    }
}
