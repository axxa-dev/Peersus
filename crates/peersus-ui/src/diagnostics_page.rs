//! The labels and hints indexed by Settings search.
const TITLE: &str = "Capture crashes";
pub(crate) const NOTE: &str = "On Linux, capture saves a local minidump if Peersus or this window crashes. It tells where the program was. The data it worked with is left out; the values it was started with and the names of your files are replaced with [redacted]. Share it only with someone you trust. Development text reports are separate from this switch.";
const OPEN_FOLDER: &str = "Open folder";
const REFRESH: &str = "Refresh reports";
const DELETE: &str = "Delete reports";
const TIMELINE: &str = "Session timeline";
const COPY: &str = "Copy diagnostic summary";
const SUMMARY_PRIVACY: &str = "The summary includes build and renderer details, capture states, report and extension counts, and the session timeline. It excludes names, paths and credentials. Nothing is sent automatically.";
const TIMELINE_PRIVACY: &str = "The timeline contains application event types and elapsed times only. It does not include extension messages, process names, paths or credentials. Nothing is sent automatically.";

pub fn search(index: &mut crate::settings_index::Index) {
    index.add(TITLE, index.tr(NOTE));
    let actions = [OPEN_FOLDER, REFRESH, DELETE]
        .iter()
        .map(|label| index.tr(label))
        .collect::<Vec<_>>()
        .join(" · ");
    index.add("Crash reports", actions);
    index.add(TIMELINE, index.tr(TIMELINE_PRIVACY));
    index.add(COPY, index.tr(SUMMARY_PRIVACY));
}
