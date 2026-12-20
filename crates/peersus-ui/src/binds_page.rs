use crate::view;

/// What the Binds page gives Settings search (desktop only, where the page is): each row by what it does, with its words, its
/// extension, its device and its keys.
pub fn search(index: &mut crate::settings_index::Index, view: &view::View) {
    if cfg!(target_os = "android") {
        return;
    }
    for row in view::bind_rows(view) {
        let extension = row.from.is_some();
        let help = row
            .help
            .map(|help| if extension { help } else { index.tr(&help) });
        let detail = help
            .into_iter()
            .chain(row.from)
            .chain(row.device)
            .chain(row.chords.iter().map(ToString::to_string))
            .collect::<Vec<_>>()
            .join(" · ");
        if extension {
            index.add_as_shown(row.label, detail);
        } else {
            index.add(&row.label, detail);
        }
    }
}
