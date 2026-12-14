//! One choice among a few, as a row of chips: the one in use filled, each as wide as its words, and the row scrolling sideways
//! when it is wider than the page. For choices whose words are long in some language and must be read whole on a phone; where
//! short words share a width evenly, the page uses [`crate::segments::Segments`].
use freya::prelude::*;

/// The row: `options` are each choice and its words (already in the person's language), `chosen` the one in use, and `on_select`
/// is called with the choice pressed.
///
/// Each word is ONE line (`max_lines(1)`) and as wide as it is (`max_width(Size::Inner)`): the row scrolls, so a chip is never
/// capped at what is left of the screen. A word left free to wrap was squeezed to what was left of the page and broke letter by
/// letter down a chip 170 px tall. The scroll view is as tall as the row (`auto`), not the toolkit's default of `fill`, which
/// takes all the height that is left in a page; and the scrollbar of a sideways scroller is drawn over its last 20 px and given
/// no room, so the chips leave it that room.
pub(crate) fn row<T: Copy + PartialEq + 'static>(
    options: impl IntoIterator<Item = (T, String)>,
    chosen: T,
    on_select: EventHandler<T>,
) -> ScrollView {
    let mut chips = rect()
        .width(Size::auto())
        .horizontal()
        .spacing(8.)
        .padding(Gaps::new(0., 0., 20., 0.));
    for (which, words) in options {
        let select = on_select.clone();
        let button = Button::new()
            .on_press(move |_| select.call(which))
            .child(label().text(words).max_lines(1).max_width(Size::Inner));
        chips = chips.child(if which == chosen {
            Element::from(button.filled())
        } else {
            Element::from(button)
        });
    }
    ScrollView::new()
        .direction(Direction::Horizontal)
        .height(Size::auto())
        .child(chips)
}
