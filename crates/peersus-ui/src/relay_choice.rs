/// What the Network page gives Settings search: the relays and the choice between them.
pub fn search(index: &mut crate::settings_index::Index) {
    let words =
        index.tr("Lets devices connect across networks. Off keeps traffic on this network.");
    index.add("Use internet relays", words);
    let choices = [
        "Project relay",
        "Public relays (n0)",
        "My own relay",
        "Direct connection is always tried first.",
        "Move up",
        "Move down",
    ]
    .map(|words| index.tr(words))
    .join(" · ");
    index.add("Relay", choices);
}
