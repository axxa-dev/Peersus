//! The search of Settings: a round button at the foot of the page that grows into the field it searches in, and the same button, with the
//! same magnifier, shrinks it back. There is one of it for every form: on a phone it floats above the bar of places, on a desktop above
//! the window bar when that is at the bottom.
//!
//! The shape is ONE element followed from the button to the field ([`SearchPill`] knows how, and is tested on its own): its width, its
//! corners and its right edge move together on the one progress that every other thing appears with, so the field grows out of the button
//! and does not replace it. There is no mark that reads as "close": the magnifier is the whole of the control, and closing Settings is not
//! something this control does.
//!
//! This is its own component so that every frame of the move draws only it, and not the page of Settings under it.
use freya::{prelude::*, text_edit::UseEditable};

use crate::{
    field, glyph, i18n, motion,
    theme::Palette,
    view::{Motion, SearchOpen, SearchPill},
    window_chrome,
};

/// The button and the field. The page owns what the field holds (it shows what is found) and whether the search is open (choosing a
/// result closes it); this draws them and decides nothing else.
#[derive(PartialEq)]
pub(crate) struct Pill {
    pub(crate) palette: Palette,
    pub(crate) reduced_motion: bool,
    /// What the field holds.
    pub(crate) search: UseEditable,
    /// What gives the field the keyboard when it is already shown and let go of.
    pub(crate) search_id: AccessibilityId,
    pub(crate) state: State<SearchOpen>,
    /// How wide the page that the pill floats on is, in pixels.
    pub(crate) room: f32,
    /// The distance of the pill from the foot of the page, in pixels.
    pub(crate) bottom: f32,
    /// The distance of its right edge from the right edge of the page, in pixels. It stays there as the field grows, so that the
    /// magnifier that opened the search is where it is pressed to close it.
    pub(crate) right: f32,
    /// The distance the field keeps from the left edge of the page, in pixels.
    pub(crate) left: f32,
}

impl Component for Pill {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let mut search = self.search;
        let mut state = self.state;
        // What the field holds opens the search, and a field emptied of what it held closes it (see `SearchOpen`). Read here, so that
        // a letter typed on a desktop with nothing holding the keyboard is already the open search in this very draw.
        let empty = search.editor().read().committed_text().is_empty();
        // Read, not peeked: a press that opens or closes it draws it again.
        let seen = state();
        let next = seen.after_text(empty);
        if next != seen {
            state.set(next);
        }
        let open = next.is_open();
        // With reduced motion it is simply the button or the field.
        let progress = motion::use_progress(open, self.reduced_motion);
        let progress = if self.reduced_motion {
            f32::from(open)
        } else {
            progress
        };
        // Back closes what is open on top first: the field, before the sheet it is on.
        crate::back::use_back(
            open,
            EventHandler::new(move |()| {
                field::empty(&mut search);
                state.set(SearchOpen::closed());
            }),
        );
        let field_width = SearchPill::field_width(self.room - self.left - self.right);
        let morph = SearchPill::at(progress, field_width);
        let ink = glyph::resting_ink(&palette);
        // The field is laid out at the width it will have and uncovered as the shape grows over it, so nothing in it is laid out again
        // for each step of the move.
        let field = Motion::mounted(open, progress).then(|| {
            rect()
                .position(Position::new_absolute().top(0.).right(SearchPill::SIZE))
                .width(Size::px((field_width - SearchPill::SIZE).max(0.)))
                .height(Size::px(SearchPill::SIZE))
                .main_align(Alignment::Center)
                .padding((0., 4., 0., 16.))
                .opacity(morph.content)
                // The field takes the keyboard as it appears; what was typed to open it is already in it, and the next key continues the word.
                .child(
                    field::field_over(field::Profile::SEARCH, search)
                        .a11y_id(self.search_id)
                        .placeholder(i18n::tr("Search settings"))
                        .width(Size::fill())
                        .flat()
                        .auto_focus(true),
                )
        });
        // The same control in both states: pressed, it opens the field, and pressed again it closes it, emptied.
        let magnifier = rect()
            .width(Size::px(SearchPill::SIZE))
            .height(Size::px(SearchPill::SIZE))
            .center()
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(i18n::tr("Search settings"))
            .a11y_builder(move |node| node.set_expanded(open))
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                let next = state.peek().pressed();
                if !next.is_open() {
                    field::empty(&mut search);
                }
                state.set(next);
            })
            .child(glyph::draw(glyph::by_name("search"), glyph::SEARCH, ink));
        // A magnifier, not words: what it does is said beside it while it is closed and the pointer rests on it.
        let magnifier = rect()
            .position(Position::new_absolute().top(0.).right(0.))
            .child(crate::tooltip::tip_unless(
                open,
                palette,
                i18n::tr("Search settings"),
                crate::tooltip::Side::Above,
                magnifier,
            ));
        // The shape paints a background, so a press or a touch on it is not the page's under it.
        rect()
            .position(
                Position::new_absolute()
                    .bottom(self.bottom)
                    .right(self.right),
            )
            .layer(window_chrome::SETTINGS_FLOAT_LAYER)
            .width(Size::px(morph.width))
            .height(Size::px(SearchPill::SIZE))
            .corner_radius(morph.radius)
            .background(palette.raised)
            .border(
                Border::new()
                    .fill(palette.border)
                    .width(1.)
                    .alignment(BorderAlignment::Inner),
            )
            .shadow(Shadow::new().y(6.).blur(20.).color((0, 0, 0, 80)))
            .overflow(Overflow::Clip)
            .maybe_child(field)
            .child(magnifier)
    }
}
