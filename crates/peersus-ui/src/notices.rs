//! What the application has to say, floating over the page: the owner's sentences and the notifications on show, and the list it
//! keeps of what it said, to read later.
use super::*;

/// How long a message stays before it goes by itself.
pub(crate) const NOTICE_MS: u64 = 7_000;
/// Most messages on show at once; older ones make room.
pub(crate) const MOST_NOTICES: usize = 3;

/// What the application has to say, floating over the page and never moving it: the owner's sentences, each of which appears,
/// stays a few seconds and goes, or is dismissed; and after them the notifications on show (`posted`), each a card with the
/// buttons its sender named, which stays for as long as the owner keeps it on show. A message of a plugin (`[id] sentence`) says
/// which extension it was, by the name it is installed under, so the person knows what failed without opening anything.
///
/// What is remembered is WHICH texts were already shown: a message that is still in the owner's list is not shown
/// again, and a different one that arrives later is new and is seen. The owner also counts every time it says
/// something (`said_count`), even a sentence its list already ends with: a failure that happens again after its message
/// went away is shown again, instead of hiding behind the copy the list still holds.
#[derive(PartialEq)]
pub(crate) struct Notices {
    pub(crate) link: Link,
    /// The notifications on show, as the view chose and named them.
    pub(crate) posted: Vec<view::NotificationCard>,
    /// The pairing requests that wait: a decision about who may connect, with a clock on it, so it is shown over whatever
    /// screen the person is on. A card of this stack like any question, and never a band that pushes the page down.
    pub(crate) approvals: Vec<Approval>,
    pub(crate) said: Vec<String>,
    /// How many of `said`, from the start, are the owner's own list, which `said_count` counts.
    pub(crate) owned: usize,
    pub(crate) said_count: u64,
    pub(crate) palette: Palette,
    /// Top and bottom room occupied by the window bar.
    pub(crate) clearance: (f32, f32),
    /// Wide desktop's measured page slot, which excludes the incoming offer.
    pub(crate) slot_height: Option<State<f32>>,
    /// Plugin id and the name it is shown by.
    pub(crate) plugins: Vec<(String, String)>,
    /// Whether the person asked for no decorative motion: then a card is simply there or not.
    pub(crate) reduced_motion: bool,
}

impl Component for Notices {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        // The owner's messages that are already in its list when this is first drawn are old news (see `notices_already_said`).
        let seen: State<(Vec<String>, u64)> = use_state(|| {
            (
                view::notices_already_said(&self.said, self.owned),
                self.said_count,
            )
        });
        let mut showing: State<Vec<(String, u64)>> = use_state(Vec::new);
        // The cards that left the owner's lists, kept while they fade out, with the moment they left: the same for the pairing
        // questions the person answered.
        let mut leaving_cards: State<Vec<(u64, view::NotificationCard)>> = use_state(Vec::new);
        let mut leaving_approvals: State<Vec<(u64, Approval)>> = use_state(Vec::new);
        let mut seen_cards: State<Vec<view::NotificationCard>> = use_state(Vec::new);
        let mut seen_approvals: State<Vec<Approval>> = use_state(Vec::new);
        // Nothing is written while this is drawn: what arrived is taken in after the render, when the owner's list changes,
        // and what has had its time is dropped by the clock's task, never by the render that reads it.
        let owned = self.owned;
        use_side_effect_with_deps(
            &(self.said.clone(), self.said_count),
            move |(said, count): &(Vec<String>, u64)| {
                let mut seen = seen;
                let now = crate::monotonic_ms();
                let (before, before_count) = seen.peek().clone();
                let fresh = view::fresh_notices(&before, before_count, said, owned, *count);
                seen.set((said.clone(), *count));
                if !fresh.is_empty() {
                    let mut next = showing.peek().clone();
                    for text in fresh {
                        // The same sentence again (a burst of failures says the same thing many times) keeps the one
                        // already shown on screen longer instead of stacking copies of it.
                        match next.iter_mut().find(|(shown, _)| *shown == text) {
                            Some((_, at)) => *at = now,
                            None => next.push((text, now)),
                        }
                    }
                    let extra = next.len().saturating_sub(MOST_NOTICES);
                    next.drain(..extra);
                    showing.set(next);
                }
            },
        );
        use_hook(move || {
            let mut ticks =
                crate::link::clock(crate::monotonic_ms, std::time::Duration::from_millis(500));
            spawn(async move {
                loop {
                    let now = *ticks.borrow_and_update();
                    let current = showing.peek().clone();
                    let kept: Vec<(String, u64)> = current
                        .iter()
                        // Kept a moment past the time it is wanted, so that it can fade out before it is taken away.
                        .filter(|(_, at)| {
                            now.saturating_sub(*at) < NOTICE_MS + view::Motion::DURATION_MS
                        })
                        .cloned()
                        .collect();
                    if kept.len() != current.len() {
                        showing.set(kept);
                    }
                    if ticks.changed().await.is_err() {
                        return;
                    }
                }
            });
        });
        let live: Vec<(String, u64)> = showing.read().clone();
        let now = crate::monotonic_ms();
        let fade = view::Motion::DURATION_MS;
        // What the owner no longer has on show stays a moment while it fades: remembering the last lists is what tells a card
        // that left from one that was never there.
        if seen_cards.peek().as_slice() != self.posted.as_slice() {
            let mut gone = leaving_cards.peek().clone();
            for old in seen_cards.peek().iter() {
                if !self.posted.iter().any(|card| card.id == old.id) {
                    gone.push((now, old.clone()));
                }
            }
            // What has finished fading is forgotten here, so the list cannot grow with a whole session's notifications.
            gone.retain(|(since, _)| now.saturating_sub(*since) < fade);
            leaving_cards.set(gone);
            seen_cards.set(self.posted.clone());
        }
        if seen_approvals.peek().as_slice() != self.approvals.as_slice() {
            let mut gone = leaving_approvals.peek().clone();
            for old in seen_approvals.peek().iter() {
                if !self.approvals.contains(old) {
                    gone.push((now, old.clone()));
                }
            }
            gone.retain(|(since, _)| now.saturating_sub(*since) < fade);
            leaving_approvals.set(gone);
            seen_approvals.set(self.approvals.clone());
        }
        let cards: Vec<(bool, view::NotificationCard)> = self
            .posted
            .iter()
            .map(|card| (true, card.clone()))
            .chain(
                leaving_cards
                    .read()
                    .iter()
                    .filter(|(since, old)| {
                        now.saturating_sub(*since) < fade
                            && !self.posted.iter().any(|card| card.id == old.id)
                    })
                    .map(|(_, old)| (false, old.clone())),
            )
            .collect();
        let questions: Vec<(bool, Approval)> = self
            .approvals
            .iter()
            .map(|approval| (true, approval.clone()))
            .chain(
                leaving_approvals
                    .read()
                    .iter()
                    .filter(|(since, old)| {
                        now.saturating_sub(*since) < fade && !self.approvals.contains(old)
                    })
                    .map(|(_, old)| (false, old.clone())),
            )
            .collect();
        let wanted_any = live
            .iter()
            .any(|(_, at)| now.saturating_sub(*at) < NOTICE_MS);
        // With nothing to say, nothing at all: the row below spans the window and would lie over the page. A card that is only
        // fading keeps the stack where it is, and is not interactive.
        if !wanted_any && cards.is_empty() && questions.is_empty() && live.is_empty() {
            return rect();
        }
        // As wide as the window allows, up to 380 px, against its right edge: a fixed 380 px was wider than a phone's
        // screen and went off its left side, title and start of the sentence with it. On a desktop the messages sit at
        // the bottom right, where desktops put theirs; on a phone at the top, clear of the keyboard and the input row.
        let (top, bottom) = self.clearance;
        const EDGE: f32 = 12.;
        const WIDTH: f32 = 380.;
        let max_height = self
            .slot_height
            .map(|height| height() - top - bottom - 2. * EDGE);
        if max_height.is_some_and(|height| height <= 0.) {
            return rect();
        }
        #[cfg(target_os = "android")]
        let corner = {
            let _ = bottom;
            Position::new_absolute().top(top).left(0.)
        };
        #[cfg(not(target_os = "android"))]
        let corner = {
            let _ = top;
            Position::new_absolute().bottom(bottom).left(0.)
        };
        let mut stack = rect()
            .width(Size::fill())
            .max_width(Size::px(WIDTH))
            .spacing(8.);
        for (text, at) in live {
            // A card asked to go is not taken out at once: it is put past its time, and the clock drops it once it has faded.
            let wanted = now.saturating_sub(at) < NOTICE_MS;
            let (owner, sentence) = view::owner_sentence(&text, |id| {
                self.plugins
                    .iter()
                    .find(|(known, _)| known == id)
                    .map_or_else(|| id.to_owned(), |(_, name)| name.clone())
            });
            let gone = text.clone();
            let hash = |text: &str| {
                text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                })
            };
            let card = notice_card(
                palette,
                palette.bad,
                owner,
                i18n::tr(sentence).to_owned(),
                None,
                None,
                Some(EventHandler::new(move |()| {
                    let next: Vec<_> = showing
                        .peek()
                        .iter()
                        .map(|(shown, at)| {
                            (
                                shown.clone(),
                                if *shown == gone {
                                    now.saturating_sub(NOTICE_MS)
                                } else {
                                    *at
                                },
                            )
                        })
                        .collect();
                    showing.set(next);
                })),
            );
            stack = stack.child(Lift {
                id: hash(&text),
                wanted,
                reduced_motion: self.reduced_motion,
                child: card.into_element(),
            });
        }
        for (wanted, approval) in &questions {
            // A question's place is its own while it stands: the numbers offered and the name asked of are what tells two apart.
            let id = ApprovalKey::of(approval);
            stack = stack.child(Lift {
                id,
                wanted: *wanted,
                reduced_motion: self.reduced_motion,
                child: ApprovalCard {
                    link: self.link.clone(),
                    approval: approval.clone(),
                    palette,
                }
                .into_element(),
            });
        }
        for (wanted, card) in &cards {
            stack = stack.child(Lift {
                id: card.id ^ (1 << 63),
                wanted: *wanted,
                reduced_motion: self.reduced_motion,
                child: posted_card(&self.link, palette, card, None).into_element(),
            });
        }
        let content = if let Some(height) = max_height {
            ScrollView::new()
                .width(Size::fill())
                .height(Size::auto())
                .max_width(Size::px(WIDTH))
                .max_height(Size::px(height))
                .child(stack)
                .into_element()
        } else {
            stack.into_element()
        };
        rect()
            .position(corner)
            .layer(Layer::Overlay)
            .width(Size::fill())
            .padding(EDGE)
            .cross_align(Alignment::end())
            .child(content)
    }
}

/// A pairing question's key in the stack, from what tells it apart from another: the device asking, what it asks for, and the
/// numbers offered (which are a session's own).
struct ApprovalKey;

impl ApprovalKey {
    fn of(approval: &Approval) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut eat = |bytes: &[u8]| {
            for byte in bytes {
                hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        eat(approval.request.as_bytes());
        eat(approval.name.as_bytes());
        eat(&approval.options);
        hash
    }
}

/// The card of one posted notification, with its answers: the same in the window's stack and in the panel outside the window.
/// `carrying` is the panel's, where letting go at the end of a carry is not a press of what was under the pointer.
pub(crate) fn posted_card(
    link: &Link,
    palette: Palette,
    card: &view::NotificationCard,
    carrying: Option<Carrying>,
) -> impl IntoElement + use<> {
    let id = card.id;
    let mut answers = rect().spacing(6.);
    if card.buttons_in_a_row() {
        answers = answers.horizontal();
    }
    for button in &card.buttons {
        let link = link.clone();
        let pressed = button.id.clone();
        answers = answers.child(
            Button::new()
                .child(button.label.clone())
                .on_press(move |_| {
                    if Carrying::now(carrying) {
                        return;
                    }
                    link.send(Command::AnswerNotification {
                        id,
                        button: Some(pressed.clone()),
                    });
                }),
        );
    }
    let open = card.opens.then(|| {
        let link = link.clone();
        EventHandler::new(move |()| {
            if !Carrying::now(carrying) {
                link.send(Command::OpenNotification { id });
            }
        })
    });
    let link = link.clone();
    notice_card(
        palette,
        if card.warning {
            palette.warning
        } else {
            palette.send
        },
        card.from.clone(),
        // The application's own words are in its table; an extension's are its own and are shown as written.
        match card.from {
            None => i18n::tr(&card.text).to_owned(),
            Some(_) => card.text.clone(),
        },
        (!card.buttons.is_empty()).then(|| answers.into_element()),
        open,
        Some(EventHandler::new(move |()| {
            if !Carrying::now(carrying) {
                link.send(Command::AnswerNotification { id, button: None });
            }
        })),
    )
}

/// One card of the stack: who it is from, what it says, the answers offered under it, and the cross that closes it. Its ground
/// is the surface with a third of `tint` in it, so that what went wrong and what is asked are told apart at a glance. A card
/// that opens something (`on_open`) does it when its words are pressed.
pub(crate) fn notice_card(
    palette: Palette,
    tint: (u8, u8, u8),
    from: Option<String>,
    text: String,
    answers: Option<Element>,
    on_open: Option<EventHandler<()>>,
    on_close: Option<EventHandler<()>>,
) -> impl IntoElement {
    let blend = |tint: u8, surface: u8| ((tint as u16 + surface as u16 * 2) / 3) as u8;
    let mut words = rect()
        .width(Size::flex(1.))
        .spacing(2.)
        .maybe_child(from.map(|name| {
            label()
                .text(name)
                .color(palette.text)
                .font_size(12.)
                .font_weight(FontWeight::BOLD)
        }))
        .child(label().text(text).color(palette.text).font_size(13.));
    if let Some(open) = on_open {
        words = words.on_press(move |_| open.call(()));
    }
    rect()
        .width(Size::fill())
        .padding((10., 14.))
        .corner_radius(10.)
        .spacing(8.)
        .background((
            blend(tint.0, palette.surface.0),
            blend(tint.1, palette.surface.1),
            blend(tint.2, palette.surface.2),
        ))
        .shadow(Shadow::new().y(4.).blur(16.).color((0, 0, 0, 90)))
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .cross_align(Alignment::center())
                .content(Content::flex())
                .child(words)
                .maybe_child(on_close.map(|on_close| {
                    rect()
                        .padding((2., 8.))
                        .on_press(move |_| on_close.call(()))
                        .child(label().text("\u{2715}").color(palette.text).font_size(14.))
                })),
        )
        .maybe_child(answers)
}

/// What the application kept of what it said, for the person to read later: a round button with the number of entries, drawn
/// only while there are some, that grows into the list of them and shrinks back into itself, as the search of Settings does. Where
/// they stand, how the shape moves and what a press asks of the owner are the view's (`view::KeptList`, `view::KeptCard`); this
/// draws them. A cross takes one entry out and Clear all takes out every one, each by asking the owner, so that what is listed is
/// always what the owner keeps.
///
/// Its parts are laid over the page, in the area the page has, which is measured as the page's slot is for the notices: the
/// button keeps clear of the window bar and of what the system keeps, and the list never reaches past the page. A press
/// anywhere else, Escape and Back close the list, and so does leaving it untouched for a while (`view::KeptList::IDLE_MS`): a
/// pointer moving over it, a press, a scroll or a key in it starts that while again. The bell and the list keep the presses they
/// get, so that none of them is also a press outside.
#[derive(PartialEq)]
pub(crate) struct KeptNotices {
    /// What a press asks of the owner: the answer that takes an entry out, and Clear all.
    pub(crate) send: EventHandler<Command>,
    /// The entries, newest first, as the view chose and named them.
    pub(crate) cards: Vec<view::KeptCard>,
    pub(crate) palette: Palette,
    /// The window bar, which the button keeps clear of and the list grows away from.
    pub(crate) bar: view::WindowBar,
    /// Whether the person asked for no decorative motion: then it is simply the button or the list.
    pub(crate) reduced_motion: bool,
}

impl Component for KeptNotices {
    fn render(&self) -> impl IntoElement {
        use view::KeptList;
        let palette = self.palette;
        let mut open = use_state(|| false);
        let mut area = use_state(|| (0f32, 0f32));
        // How tall what the list holds is laid out, as the shape grows to it.
        let mut measured = use_state(|| 0f32);
        // Peeked only, so that touching the list never draws it again: when it was last touched, and which opening the timer that
        // closes it belongs to.
        let touched = use_state(std::time::Instant::now);
        let opened = use_state(|| 0u64);
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let showing = open() && !self.cards.is_empty();
        let progress = motion::use_progress(showing, self.reduced_motion);
        let progress = if self.reduced_motion {
            f32::from(showing)
        } else {
            progress
        };
        // A list that was open when the last entry went is not open when the next one comes.
        use_side_effect_with_deps(&self.cards.is_empty(), move |empty: &bool| {
            let mut open = open;
            if *empty && *open.peek() {
                open.set(false);
            }
        });
        // Untouched for a while, the open list goes back into the button: a pointer moving over it, a press, a scroll or a key in it
        // is a touch, and a pointer that rests on it is not. Each opening has its own timer, and one of an earlier opening stops at
        // its next wake.
        use_side_effect_with_deps(&showing, move |showing: &bool| {
            if !*showing {
                return;
            }
            let (mut opened, mut open, mut touched) = (opened, open, touched);
            let epoch = {
                let mut count = opened.write();
                *count += 1;
                *count
            };
            touched.set(std::time::Instant::now());
            spawn(async move {
                let idle = std::time::Duration::from_millis(KeptList::IDLE_MS);
                loop {
                    let left = (*touched.peek() + idle)
                        .saturating_duration_since(std::time::Instant::now());
                    if left.is_zero() {
                        open.set(false);
                        return;
                    }
                    if crate::link::after(left).await.is_err() {
                        return;
                    }
                    if *opened.peek() != epoch || !*open.peek() {
                        return;
                    }
                }
            });
        });
        crate::back::use_back(showing, EventHandler::new(move |()| open.set(false)));
        // With nothing kept, nothing at all: no button and no list.
        if self.cards.is_empty() {
            return rect();
        }
        let language = i18n::language();
        let bar = self.bar;
        let count = self.cards.len();
        let (room, height) = *area.read();
        let ringed = focus() == Focus::Keyboard;
        // At the right edge of the page, and `inset` away from the edge that the window bar is on.
        let anchored = |right: f32, inset: f32| {
            let edge = Position::new_absolute().right(right);
            if bar.opens_up() {
                edge.bottom(inset)
            } else {
                edge.top(inset)
            }
        };
        let width = KeptList::width_in(room);
        let morph = KeptList::at(
            progress,
            width,
            measured().min(KeptList::height_in(height, bar)),
        );
        let bump = move || {
            let mut touched = touched;
            touched.set(std::time::Instant::now());
        };
        let bell = rect()
            .position(
                Position::new_absolute()
                    .top(KeptList::OVERHANG)
                    .left(KeptList::OVERHANG),
            )
            .width(Size::px(KeptList::BUTTON))
            .height(Size::px(KeptList::BUTTON))
            .center()
            .child(crate::glyph::draw(
                crate::glyph::by_name("bell"),
                crate::glyph::BELL,
                crate::glyph::resting_ink(&palette),
            ));
        let badge = rect()
            .position(Position::new_absolute().top(0.).right(0.))
            .width(Size::px(if count > 9 { 24. } else { 18. }))
            .height(Size::px(18.))
            .center()
            .corner_radius(9.)
            .background(palette.send)
            .child(
                label()
                    .text(KeptList::badge(count))
                    .color(crate::glyph::ink_on(palette.send))
                    .font_size(10.)
                    .font_weight(FontWeight::BOLD),
            );
        // The press that opens or closes the list is the bell's: it goes no further, or the layer under the list would take it
        // for a press outside and close what it has just opened. It stands at the corner of the shape, the count reaching over its
        // edge, and above it and all it holds, so that the shape never takes the press that is the bell's.
        let corner = {
            let edge = Position::new_absolute().right(-KeptList::OVERHANG);
            if bar.opens_up() {
                edge.bottom(-KeptList::OVERHANG)
            } else {
                edge.top(-KeptList::OVERHANG)
            }
        };
        let name = KeptList::button_name_in(language, count);
        let bell_button = rect()
            .width(Size::px(KeptList::TARGET))
            .height(Size::px(KeptList::TARGET))
            .a11y_id(a11y_id)
            .a11y_focusable(true)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(name.clone())
            .a11y_builder(move |node| node.set_expanded(showing))
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                a11y_id.request_focus();
                let shown = *open.peek();
                open.set(!shown);
            })
            .child(bell)
            .child(badge);
        // A bell, not words: what it holds is said beside it when the pointer rests on it, unless the list is already open.
        let side = if bar.opens_up() {
            crate::tooltip::Side::Above
        } else {
            crate::tooltip::Side::Below
        };
        let button =
            rect()
                .position(corner)
                .layer(Layer::Relative(64))
                .child(crate::tooltip::tip_unless(
                    showing,
                    palette,
                    name,
                    side,
                    bell_button,
                ));
        // A layer as large as the window under the list that takes the press that is outside it: the primary one closes the list.
        let backdrop = showing.then(|| {
            rect()
                .position(Position::new_global().top(0.).left(0.))
                .layer(crate::window_chrome::KEPT_BACKDROP_LAYER)
                .width(Size::window_percent(100.))
                .height(Size::window_percent(100.))
                .on_pointer_down(move |e: Event<PointerEventData>| {
                    e.stop_propagation();
                    if e.button() == Some(MouseButton::Right) {
                        open.set(false);
                    }
                })
                .on_pointer_press(move |e: Event<PointerEventData>| {
                    e.stop_propagation();
                    if e.data().is_primary() {
                        open.set(false);
                    }
                })
        });
        // What the list holds is laid out at the size it will have, from the bell's corner, and uncovered as the shape grows over it:
        // nothing in it is laid out again for each step of the move. The row of the title is as tall as the bell and beside it, so the
        // bell stays where it was pressed; the entries are past it, away from the bar.
        let content = view::Motion::mounted(showing, progress).then(|| {
            let mut rows = rect().width(Size::fill()).spacing(6.);
            for card in &self.cards {
                let words = card.text_in(language).to_owned();
                rows = rows.child(kept_row(palette, card, words, &self.send));
            }
            let clear = self.send.clone();
            let header = rect()
                .width(Size::fill())
                .height(Size::px(KeptList::BUTTON))
                .padding((0., KeptList::BUTTON, 0., 12.))
                .horizontal()
                .cross_align(Alignment::center())
                .content(Content::flex())
                .spacing(KeptList::PADDING)
                .child(
                    rect().width(Size::flex(1.)).child(
                        label()
                            .text(i18n::tr("Notifications"))
                            .color(palette.text)
                            .font_size(13.)
                            .font_weight(FontWeight::BOLD),
                    ),
                )
                .child(KeptControl {
                    palette,
                    name: i18n::tr("Clear all").to_owned(),
                    words: i18n::tr("Clear all").to_owned(),
                    padding: (6., 12.),
                    font_size: 13.,
                    fill: Some(palette.surface),
                    on_press: EventHandler::new(move |()| clear.call(KeptList::clear())),
                });
            let up = bar.opens_up();
            let entries = rect()
                .width(Size::fill())
                .padding(if up {
                    (KeptList::PADDING, KeptList::PADDING, 0., KeptList::PADDING)
                } else {
                    (0., KeptList::PADDING, KeptList::PADDING, KeptList::PADDING)
                })
                .child(
                    ScrollView::new()
                        .width(Size::fill())
                        .height(Size::auto())
                        .max_height(Size::px(KeptList::rows_height_in(height, bar)))
                        .child(rows),
                );
            let corner = Position::new_absolute().right(0.);
            let holder = rect()
                .position(if up {
                    corner.bottom(0.)
                } else {
                    corner.top(0.)
                })
                .width(Size::px(width))
                .opacity(morph.content)
                .on_sized(move |e: Event<SizedEventData>| {
                    measured.set_if_modified(e.area.height());
                });
            if up {
                holder.child(entries).child(header)
            } else {
                holder.child(header).child(entries)
            }
        });
        // The shape paints a background, so a press or a touch on it is not the page's under it, and keeps every press that starts on
        // it for its controls.
        let shape = rect()
            .width(Size::percent(100.))
            .height(Size::percent(100.))
            .corner_radius(morph.radius)
            .background(palette.raised)
            .border(
                Border::new()
                    .fill(if ringed { palette.send } else { palette.border })
                    .width(if ringed { 2. } else { 1. })
                    .alignment(BorderAlignment::Inner),
            )
            .shadow(Shadow::new().y(6.).blur(20.).color((0, 0, 0, 80)))
            .overflow(Overflow::Clip)
            .maybe(showing, |shape| {
                shape
                    .a11y_role(AccessibilityRole::List)
                    .a11y_alt(i18n::tr("Notifications"))
            })
            .on_pointer_down(move |e: Event<PointerEventData>| {
                e.stop_propagation();
                bump();
            })
            .on_press(|e: Event<PressEventData>| e.stop_propagation())
            .on_pointer_move(move |_| bump())
            .on_wheel(move |_| bump())
            .on_key_down(move |_| bump())
            .maybe_child(content);
        // The shape and the bell at its corner, which stays where it is while the shape grows away from it.
        let kept = rect()
            .position(anchored(KeptList::GAP, KeptList::box_inset(bar)))
            .layer(crate::window_chrome::KEPT_LAYER)
            .width(Size::px(morph.width))
            .height(Size::px(morph.height))
            .child(shape)
            .child(button);
        rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::percent(100.))
            .height(Size::percent(100.))
            .on_sized(move |e: Event<SizedEventData>| {
                area.set_if_modified((e.area.width(), e.area.height()));
            })
            .child(kept)
            .maybe_child(backdrop)
    }
}

/// One entry of the list: who said it, the words (`words`, in the language shown), how many times when more than once, and the
/// cross that takes it out.
fn kept_row(
    palette: Palette,
    card: &view::KeptCard,
    words: String,
    send: &EventHandler<Command>,
) -> Element {
    let send = send.clone();
    let entry = card.clone();
    rect()
        .key(format!("kept-{}", card.id))
        .width(Size::fill())
        .padding((8., 12.))
        .corner_radius(10.)
        .background(palette.surface)
        .horizontal()
        .cross_align(Alignment::center())
        .content(Content::flex())
        .spacing(8.)
        .a11y_role(AccessibilityRole::ListItem)
        .child(
            rect()
                .width(Size::flex(1.))
                .spacing(2.)
                .maybe_child(card.from.clone().map(|name| {
                    label()
                        .text(name)
                        .color(palette.text)
                        .font_size(12.)
                        .font_weight(FontWeight::BOLD)
                }))
                .child(label().text(words).color(palette.text).font_size(13.)),
        )
        .maybe_child((card.count > 1).then(|| {
            label()
                .text(format!("\u{d7}{}", card.count))
                .color(palette.muted)
                .font_size(12.)
        }))
        .child(KeptControl {
            palette,
            name: i18n::tr("Close").to_owned(),
            words: "\u{2715}".to_owned(),
            padding: (2., 8.),
            font_size: 14.,
            fill: None,
            on_press: EventHandler::new(move |()| send.call(entry.removal())),
        })
        .into_element()
}

/// A small control of the list, its cross or Clear all. The keyboard reaches it and a ring shows while it holds the keyboard, as
/// with a button; the press it takes goes no further, so that it is not also a press outside the list.
#[derive(PartialEq)]
struct KeptControl {
    palette: Palette,
    /// What it is called, for whoever cannot see it.
    name: String,
    /// What it shows.
    words: String,
    padding: (f32, f32),
    font_size: f32,
    /// The ground it is drawn on, or none for a mark with no ground of its own.
    fill: Option<(u8, u8, u8)>,
    on_press: EventHandler<()>,
}

impl Component for KeptControl {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let press = self.on_press.clone();
        let mut control = rect()
            .padding(self.padding)
            .corner_radius(8.)
            .border(
                Border::new()
                    .fill(palette.send)
                    .width(if focus() == Focus::Keyboard { 2. } else { 0. })
                    .alignment(BorderAlignment::Inner),
            )
            .a11y_id(a11y_id)
            .a11y_focusable(true)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(self.name.clone())
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                a11y_id.request_focus();
                press.call(());
            })
            .child(
                label()
                    .text(self.words.clone())
                    .color(palette.text)
                    .font_size(self.font_size),
            );
        if let Some(fill) = self.fill {
            control = control.background(fill);
        }
        // A mark (the cross) is said in words beside it; words that are already on it (Clear all) need none.
        if self.words == self.name {
            control.into_element()
        } else {
            crate::tooltip::tip(
                palette,
                self.name.clone(),
                crate::tooltip::Side::Left,
                control,
            )
        }
    }
}
