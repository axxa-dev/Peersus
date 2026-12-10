//! The Transfers page: every transfer there is a record of, searched and filtered.
use super::*;

/// Every transfer there is a record of, found by what is typed and by one filter. Searching and filtering only choose what is listed: they never
/// remove anything, and Clear (which does) is the one of the list below, asking twice, as everywhere else.
#[derive(PartialEq)]
pub(crate) struct TransfersPage {
    pub(crate) link: Link,
    pub(crate) view: PublishedView,
    pub(crate) palette: Palette,
    pub(crate) form: view::Form,
}

impl Component for TransfersPage {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let query = use_state(String::new);
        let mut filter = use_state(view::TransferFilter::default);
        let typed = query.read().clone();
        let found: Vec<Progress> =
            view::find_transfers(&self.view.transfers, &typed, *filter.read())
                .into_iter()
                .cloned()
                .collect();
        // One chip for each filter, the one in use filled. Words only, so that they are translated like any other and need no picture; the row,
        // wider than the page, scrolls sideways (see `chips::row`).
        let chips = crate::chips::row(
            view::TransferFilter::ALL
                .into_iter()
                .map(|which| (which, i18n::tr(which.label()).to_owned())),
            *filter.read(),
            EventHandler::new(move |which| filter.set(which)),
        );
        let nothing = self.view.transfers.is_empty() || found.is_empty();
        let mut page = rect()
            .width(Size::fill())
            .spacing(self.form.page_section_gap())
            .child(section("TRANSFERS", palette))
            .child(
                field::field(field::Profile::SEARCH, query)
                    .placeholder(i18n::tr("Search transfers"))
                    .width(Size::fill()),
            )
            .child(chips);
        if nothing {
            page = page.child(
                label()
                    .text(i18n::tr(if self.view.transfers.is_empty() {
                        "Nothing has been sent or received yet."
                    } else {
                        "No transfer matches."
                    }))
                    .color(palette.muted)
                    .font_size(15.),
            );
        } else {
            page = page.child(Transfers {
                link: self.link.clone(),
                items: found,
                palette,
                auto_save: self.view.settings.auto_save,
                resume: self.view.settings.resume_transfers,
                save_folder: self.view.settings.save_folder.clone(),
                context: false,
                prepared: Vec::new(),
                prepared_text: None,
                actions: None,
            });
        }
        frame(palette, self.form, page)
    }
}
