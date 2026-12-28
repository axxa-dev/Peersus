//! Views of other applications on the pages of extensions (`peersus.views`). This window borrows them (`xen-lend`): it has the
//! person pair the two applications, and shows what the other one composes in a window of its own inside the page, which has the
//! pointer, the keyboard and the clipboard for it. The extension that named the view is told nothing of it.
//!
//! A view is asked for when its page first shows it and kept from then on, also while another page is open: a terminal goes on
//! while its person looks at something else. It is given back when no snapshot names it any more, when the person ends it, and
//! with the window.
//!
//! Over every view stands whose it is, painted here and not by the extension: a person has to know into which application they
//! type. A place on a page that is too small to see that in shows nothing. The person can split a place in two and have a second
//! view like the first: the other application is asked for it like for the first, and what goes on in one is nothing to the other.
mod words;

use super::{
    Action,
    flow::BUTTON,
    icons,
    shell::{Frame, ink},
};
use peersus_api::views::Show;
use peersus_core::{model::ShownView, plugins::PluginId};
use peersus_diagnostics::system_copy::as_before;
use std::{collections::BTreeMap, path::PathBuf, time::Duration};
use words::Offer;
use xen::{
    Align, Around, Description, Element, Event, Rect, Redraw, Render, Role, Scene, WindowCommand,
    WindowState, Windows,
};
use xen_lend::{
    Borrower, Ended, Friends, Id, InFile, Introduction, Meeting, Name, Pairing, Shut, Standing,
    Topic, View, wire::Reason,
};

#[cfg(test)]
mod tests;

/// The strip over a view that says whose it is.
const HEAD: f32 = 34.;
/// The least room a view is shown in, with that strip.
const LEAST: (f32, f32) = (200., 140.);
/// How long another application is called that is to be paired: its person has to open it for that first.
const MEETS: Duration = Duration::from_secs(180);

/// A place for a view as it is known here: the extension whose page has it, and that extension's own id of it.
pub(super) type Key = (PluginId, String);

/// The window of a lent view, and what can be pressed in its place. A number says which view it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// The window with what the other application composes.
    View,
    /// Its name: a press gives the view the keyboard.
    Name,
    /// Has a second view like it in one half of its place.
    Split,
    End,
    /// A button under the words that stand there while there is nothing to see, by its place.
    Offer(u8),
}

/// One view.
struct Pane {
    number: u32,
    /// Asked for once a page shows it. `None` again once the person ended it, until they ask anew.
    view: Option<View<Action>>,
    ended: bool,
    offers: Vec<Offer>,
    /// It has the keyboard.
    typed: bool,
}

/// What an extension names, and what stands in the place it has on a page.
struct Held {
    show: Show,
    /// One, or two once the person split the place.
    panes: Vec<Pane>,
    /// How many of them are seen in this frame of the window, and whether there was one in the frame before.
    shown: usize,
    was: bool,
    /// The one that has the keyboard or had it last. It gets it with its first picture if it is wanted there: the person opened
    /// the page, or pressed something in its place. Not while they write somewhere else on that page.
    turn: u32,
    wanted: bool,
}

/// This application and another, while the person introduces them to each other.
struct Meet {
    with: Id,
    pairing: Pairing,
    agreed: bool,
}

#[derive(Default)]
pub(super) struct Lent {
    /// Made for the first view that is shown, or why there can be none.
    borrower: Option<Result<Borrower, Shut>>,
    held: BTreeMap<Key, Held>,
    /// How many views were held so far: the last number that was given.
    numbers: u32,
    meet: Option<Meet>,
    redraw: Option<Redraw>,
    /// This window as the system describes it, and how large one of the units of its scene is.
    window: WindowState,
    scale: f32,
    /// Something of this window lies over its page and has the keyboard, or the person writes somewhere else on the page.
    covered: bool,
    writes: bool,
    /// What of this window lies over a corner of every page.
    pub(super) corner: Option<Rect>,
}

impl Lent {
    pub(super) fn mounted(&mut self, redraw: Redraw) {
        if let Some(Ok(borrower)) = &mut self.borrower {
            borrower.mounted(redraw.clone());
        }
        self.redraw = Some(redraw);
    }

    /// Takes in which views extensions name now. One that is not named any more, or names another by now, is given back.
    pub(super) fn follow(&mut self, shown: &[ShownView]) {
        self.held.retain(|(plugin, id), held| {
            let is = |one: &ShownView| {
                let (now, then) = (&one.show, &held.show);
                one.plugin == *plugin
                    && now.id == *id
                    && (&now.application, &now.view) == (&then.application, &then.view)
            };
            shown.iter().any(is)
        });
        for one in shown {
            let key = (one.plugin.clone(), one.show.id.clone());
            if let Some(held) = self.held.get_mut(&key) {
                held.show.help.clone_from(&one.show.help);
            } else {
                let number = self.number();
                self.held.insert(key, Held::new(one.show.clone(), number));
            }
        }
        let named = |with: &Id| {
            let mut held = self.held.values();
            held.any(|held| held.show.application == with.as_str())
        };
        if self.meet.as_ref().is_some_and(|meet| !named(&meet.with)) {
            self.meet = None;
        }
    }

    fn number(&mut self) -> u32 {
        self.numbers = self.numbers.wrapping_add(1);
        self.numbers
    }

    /// Takes in what the other applications said until now. The one that was paired meanwhile is asked.
    pub(super) fn woken(&mut self) {
        for held in self.held.values_mut() {
            held.woken();
        }
        let paired = |meet: &mut Meet| matches!(meet.pairing.meeting(), Meeting::Paired(_));
        if let Some(meet) = self.meet.take_if(paired) {
            for held in self.held.values_mut() {
                if held.show.application == meet.with.as_str() {
                    held.panes.iter_mut().for_each(Pane::again);
                }
            }
        }
    }

    /// A frame of this window begins. While something of the window lies over its page, `covered`, nobody types into what is
    /// under that.
    pub(super) fn begin(&mut self, scale: f32, covered: bool) {
        self.woken();
        (self.scale, self.covered, self.writes) = (scale, covered, false);
        for held in self.held.values_mut() {
            held.was = std::mem::take(&mut held.shown) > 0;
        }
    }

    pub(super) fn window_changed(&mut self, state: &WindowState) {
        self.window = *state;
    }

    /// A system that says nothing else of the window says at least this.
    pub(super) fn window_focused(&mut self, focused: bool) {
        self.window.focused = focused;
    }

    /// How large one of the scene's units is, which is the same in every window of the application.
    pub(super) fn scale(&self) -> f32 {
        self.scale
    }

    fn borrower(&mut self) -> Result<&Borrower, Shut> {
        let redraw = &self.redraw;
        let made = self.borrower.get_or_insert_with(|| {
            let friends = Friends::open(own(), InFile::new(directory()?.join("lent-views")))?;
            // One that was paired and is not running is started, by the program the system named then. It may leave a copy of
            // its memory after a crash as the system lets any program: only this one holds that back for itself.
            let mut borrower =
                Borrower::new(friends).starts_by(|command| as_before(|| command.spawn()));
            if let Some(redraw) = redraw {
                borrower.mounted(redraw.clone());
            }
            Ok(borrower)
        });
        made.as_ref().map_err(Clone::clone)
    }

    /// Where the view with this number stands.
    fn place(&mut self, number: u32) -> Option<&mut Held> {
        let mut held = self.held.values_mut();
        held.find(|held| held.panes.iter().any(|pane| pane.number == number))
    }

    /// Has what stands in the place `key` stand in `area` of its page: the view, or two of them, and what is to be done where
    /// there is none to see. While the person `writes` somewhere else on the page, it does not take the keyboard by itself.
    pub(super) fn paint(&mut self, frame: &mut Frame<'_>, key: &Key, area: Rect, writes: bool) {
        if !self.held.contains_key(key) || !fits(area) {
            return;
        }
        let shut = self.borrower().err();
        let Some(held) = self.held.get_mut(key) else {
            return;
        };
        let (halves, line) = halves(area);
        let room = halves.into_iter().all(fits);
        let two = held.panes.len() > 1;
        // Where there is no room for both, the first is seen until there is.
        let places = if two && room {
            frame.scene.quad(line, 0., ink(frame.palette.border));
            &halves[..]
        } else {
            &[area]
        };
        self.writes = writes;
        held.shown = places.len();
        held.wanted |= !held.was;

        let language = frame.language;
        let application = &held.show.application;
        let meet = self.meet.as_ref();
        let meet = meet.filter(|meet| meet.with.as_str() == *application);
        let mut returns = false;
        for (pane, area) in held.panes.iter_mut().zip(places) {
            if let Some(Ok(borrower)) = &self.borrower
                && pane.view.is_none()
                && !pane.ended
                && let Some(id) = Id::new(application)
            {
                let act = Action::Lent(pane.number, Act::View);
                pane.view = Some(borrower.ask(&id, &held.show.view, Topic::Nothing, act));
            }
            let name = pane.name(&held.show);
            let mut words = if let Some(shut) = &shut {
                words::over(language, &name, &held.show, &Ended::Shut(shut.clone()))
            } else if let Some(meet) = meet {
                words::meets(language, &name, meet)
            } else if pane.lives() {
                returns |= !held.was && pane.view.as_ref().is_some_and(View::has_picture);
                strip(frame, *area, &name, pane, room && !two, self.corner);
                pane.stand(frame, *area, &name, self.covered);
                continue;
            } else {
                words::over(language, &name, &held.show, pane.why())
            };
            if two {
                words.offers.push(("Close", Offer::Close));
            }
            let act = |at| Action::Lent(pane.number, Act::Offer(at));
            let says = words.offers.iter().map(|(says, _)| *says);
            let buttons: Vec<_> = says.zip((0..).map(act)).collect();
            words::talk(frame, *area, &words, &held.show.help, &buttons);
            let offers = words.offers.into_iter().map(|(_, offer)| offer);
            pane.offers = offers.collect();
        }
        if returns && let Some(redraw) = &self.redraw {
            // Nothing in it is new, and it is asked again whether it wants the keyboard.
            redraw.request();
        }
    }

    /// What the person did in the place of the view with this number.
    pub(super) fn event(&mut self, number: u32, act: Act, event: Event) -> bool {
        if event != Event::Press {
            return false;
        }
        if let Act::Offer(at) = act {
            return self.answer(number, at);
        }
        let second = self.number();
        let Some(held) = self.place(number) else {
            return false;
        };
        match act {
            Act::Name => held.takes(number),
            Act::Split => {
                // There is one half for it, however often that is pressed.
                held.panes.truncate(1);
                held.panes.push(Pane::new(second));
                held.takes(second);
            }
            Act::End if held.panes.len() > 1 => held.leave(number, true),
            Act::End => held.panes.iter_mut().for_each(Pane::end),
            Act::View | Act::Offer(_) => return false,
        }
        true
    }

    fn answer(&mut self, number: u32, at: u8) -> bool {
        let meet = &mut self.meet;
        let mut held = self.held.values_mut();
        let found = held.find_map(|held| {
            let pane = held.panes.iter_mut().find(|pane| pane.number == number)?;
            let offer = pane.offers.get(usize::from(at)).cloned()?;
            pane.offers.clear();
            Some((held, offer))
        });
        let Some((held, offer)) = found else {
            return false;
        };
        if offer == Offer::Close {
            held.leave(number, true);
            return true;
        }
        let Some(Ok(borrower)) = &self.borrower else {
            return false;
        };
        held.takes(number);
        let mut panes = held.panes.iter_mut();
        let Some(pane) = panes.find(|pane| pane.number == number) else {
            return false;
        };
        match offer {
            Offer::Ask => pane.again(),
            Offer::Pair => {
                *meet = Id::new(&held.show.application).map(|with| Meet {
                    pairing: borrower.pair(&with, MEETS),
                    with,
                    agreed: false,
                });
            }
            Offer::Stop => *meet = None,
            Offer::Same(digits, yes) => {
                if let Some(meet) = meet
                    && let Meeting::Meets(stranger) = meet.pairing.meeting()
                    && stranger.digits.to_string() == digits
                {
                    meet.pairing.agree(yes);
                    meet.agreed = yes;
                }
            }
            Offer::Accept(program) => {
                if let Some(friend) = pane.view.as_ref().and_then(View::friend)
                    && let Err(why) = borrower.friends().accept(&friend.key, program)
                {
                    tracing::warn!(%why, "The program of an application that lends could not be kept");
                }
                pane.again();
            }
            Offer::Close => {}
        }
        true
    }

    /// A press began somewhere in this window. Whoever presses something else does not wait for a view any more.
    pub(super) fn observe_press(&mut self) {
        for held in self.held.values_mut() {
            held.wanted = false;
        }
    }

    /// Names the windows there are inside this one for what is lent now.
    pub(super) fn windows(&self, windows: &mut Windows<Action>) {
        for pane in self.held.values().flat_map(|held| &held.panes) {
            if pane.lives() {
                windows.inside(Action::Lent(pane.number, Act::View));
            }
        }
    }

    // What follows is about the window of a view, which the host has at hand.

    pub(super) fn content(
        &mut self,
        at: Option<Action>,
    ) -> Option<&mut dyn Render<Action = Action>> {
        let Some(Action::Lent(number, Act::View)) = at else {
            return None;
        };
        let mut panes = self.held.values_mut().flat_map(|held| &mut held.panes);
        let pane = panes.find(|pane| pane.number == number)?;
        pane.view.as_mut().map(|view| view as _)
    }

    /// The keyboard, for one that waited for it and can be seen by now.
    pub(super) fn window_command(&mut self, number: u32) -> Option<WindowCommand> {
        let mut panes = self.held.values().flat_map(|held| &held.panes);
        let active = self.window.active || self.window.focused || panes.any(|pane| pane.typed);
        let free = active && !self.covered && !self.writes;
        let held = self.place(number)?;
        let mut seen = held.panes.iter().take(held.shown);
        let pane = seen.find(|pane| pane.number == number)?;
        let has = pane.view.as_ref().is_some_and(View::has_picture);
        (free && has && held.turn == number && std::mem::take(&mut held.wanted))
            .then_some(WindowCommand::Focus)
    }

    pub(super) fn focus(&mut self, number: u32, focused: bool) -> bool {
        let Some(held) = self.place(number) else {
            return false;
        };
        for pane in held.panes.iter_mut().filter(|pane| pane.number == number) {
            pane.typed = focused;
        }
        if focused {
            (held.turn, held.wanted) = (number, false);
        }
        // The line under its name says so, in the window around it.
        if let Some(redraw) = &self.redraw {
            redraw.request();
        }
        true
    }
}

/// Whether a view is seen in this place, with whose it is.
fn fits(area: Rect) -> bool {
    area.w >= LEAST.0 && area.h >= LEAST.1
}

/// The two halves of a place and the line between them: side by side where that is wide, and else one over the other, because
/// lines are long.
fn halves(area: Rect) -> ([Rect; 2], Rect) {
    if area.w * 3. >= area.h * 4. {
        let half = ((area.w - 1.) / 2.).floor();
        let second = area.at(half + 1., 0., area.w - half - 1., area.h);
        let first = area.at(0., 0., half, area.h);
        ([first, second], area.at(half, 0., 1., area.h))
    } else {
        let half = ((area.h - 1.) / 2.).floor();
        let second = area.band(half + 1., area.h - half - 1.);
        ([area.band(0., half), second], area.band(half, 1.))
    }
}

impl Held {
    fn new(show: Show, number: u32) -> Self {
        Self {
            show,
            panes: vec![Pane::new(number)],
            shown: 0,
            was: false,
            turn: number,
            wanted: false,
        }
    }

    /// The person wants to type into the view with this number.
    fn takes(&mut self, number: u32) {
        (self.turn, self.wanted) = (number, true);
    }

    /// The view with this number leaves its half to the other one, and the keyboard if it was `typed` into.
    fn leave(&mut self, number: u32, typed: bool) {
        self.panes.retain(|pane| pane.number != number);
        if let Some(other) = self.panes.first() {
            self.turn = other.number;
            self.wanted |= typed;
        }
    }

    fn woken(&mut self) {
        for view in self.panes.iter_mut().filter_map(|pane| pane.view.as_mut()) {
            view.news();
        }
        // Whoever left the shell in one half is done with that half.
        let mut left = self.panes.iter().filter(|pane| {
            let over = pane.view.as_ref().map(View::standing);
            matches!(
                over,
                Some(Standing::Ended(Ended::Over(Reason::Done | Reason::Gone)))
            )
        });
        if self.panes.len() > 1
            && let Some((number, typed)) = left.next().map(|pane| (pane.number, pane.typed))
        {
            self.leave(number, typed);
        }
        for pane in &mut self.panes {
            // Nobody is told what ended with its window.
            pane.typed &= pane.lives();
        }
    }
}

impl Pane {
    fn new(number: u32) -> Self {
        Self {
            number,
            view: None,
            ended: false,
            offers: Vec::new(),
            typed: false,
        }
    }

    /// Whether it is lent, or may be yet.
    fn lives(&self) -> bool {
        let view = self.view.as_ref();
        view.is_some_and(|view| !matches!(view.standing(), Standing::Ended(_)))
    }

    /// Why it is not.
    fn why(&self) -> &Ended {
        match self.view.as_ref().map(View::standing) {
            Some(Standing::Ended(why)) => why,
            _ => &Ended::Over(Reason::Done),
        }
    }

    /// What the person knows the other application by: the name it had when the two were paired, and before that its identity.
    fn name(&self, show: &Show) -> String {
        let friend = self.view.as_ref().and_then(View::friend);
        friend.map_or_else(
            || show.application.clone(),
            |friend| friend.name.as_str().to_owned(),
        )
    }

    /// It is asked for with the next frame that shows it.
    fn again(&mut self) {
        (self.view, self.ended, self.typed) = (None, false, false);
    }

    fn end(&mut self) {
        (self.view, self.ended, self.typed) = (None, true, false);
    }

    /// Has its window stand under the strip. Nobody reaches it under something that lies over the page.
    fn stand(&mut self, frame: &mut Frame<'_>, area: Rect, name: &str, covered: bool) {
        let Some(view) = &mut self.view else {
            return;
        };
        let (language, p) = (frame.language, frame.palette);
        let around = Around {
            ground: ink(p.background),
            ink: ink(p.text),
            accent: ink(p.send),
        };
        view.set_around(Some(around));
        let body = area.band(HEAD, area.h - HEAD);
        frame.scene.quad(body, 0., around.ground);
        if let Some(words) = words::waits(language, name, view) {
            words::talk(frame, body, &words, "", &[]);
        }
        let window = Action::Lent(self.number, Act::View);
        if covered {
            let inside = |scene: &mut Scene<Action>| scene.window(window, body);
            frame.scene.inert(body, inside);
        } else {
            frame.scene.window(window, body);
        }
    }
}

/// Where the key is kept that others know this application by, and whom it is paired with.
#[cfg(not(target_os = "android"))]
fn directory() -> Result<PathBuf, Shut> {
    peersus_app::instance::data_directory().ok_or(Shut::NoPlace)
}

/// Applications show nothing of each other there.
#[cfg(target_os = "android")]
fn directory() -> Result<PathBuf, Shut> {
    Err(Shut::NotHere)
}

/// What the others are told of this application.
#[expect(
    clippy::expect_used,
    reason = "both are written here, and a test reads them"
)]
fn own() -> Introduction {
    Introduction {
        id: Id::new("dev.axxa.peersus").expect("an identity"),
        name: Name::new("Peersus").expect("a name"),
    }
}

/// Over the view of `pane` in `area`: whose it is and what it calls itself, with a line under it that is lit while it has the
/// keyboard, what gives half of its place to a second one if it can be split, and what ends it. They are not under what lies
/// over a corner of the page.
fn strip(
    frame: &mut Frame<'_>,
    area: Rect,
    name: &str,
    pane: &Pane,
    splits: bool,
    corner: Option<Rect>,
) {
    let p = frame.palette;
    let bar = area.band(0., HEAD);
    let act = |act| Action::Lent(pane.number, act);
    let typed = pane.typed;
    frame.scene.quad(bar, 0., ink(p.surface));
    let line = if typed { p.send } else { p.border };
    frame.scene.quad(bar.band(HEAD - 1., 1.), 0., ink(line));

    let under = corner.map(|corner| corner.intersect(bar));
    let under = under.filter(|under| under.w > 0. && under.h > 0.);
    let end = under.map_or(bar.x + bar.w, |under| under.x);
    let mut title = Rect::new(bar.x + 12., bar.y, end - bar.x - 12., HEAD - 1.);
    let theme = frame.kit();
    // One that is only to be seen is the same twice.
    let acts = pane.view.as_ref().is_some_and(|view| view.rights().act);
    let split = (splits && acts).then_some((Act::Split, "split", "Split"));
    for (press, mark, says) in [(Act::End, "close", "Close")].into_iter().chain(split) {
        title.w -= BUTTON + 2.;
        let rect = Rect::new(title.x + title.w, bar.y + 2., BUTTON, BUTTON);
        let says = frame.tr(says);
        let open = frame.near(act(press));
        let icon = xen::element(|scene: &mut Scene<Action>, r: Rect| {
            icons::plain(scene, r.inset(8., 8.), mark, p.text, open);
        });
        let button = xen_kit::Button::new(act(press), icon, &theme).named(says);
        button.paint(frame.scene, rect);
        frame.tip(act(press), rect, says);
    }
    title.w = (title.w - 8.).max(0.);

    let into = Description::new(Role::Button, title)
        .target(act(Act::Name))
        .name(name);
    let press = |scene: &mut Scene<Action>| scene.control(title, act(Act::Name));
    frame.scene.describe(into, press);
    let mut said = "";
    if let Some(view) = &pane.view {
        said = match view.standing() {
            Standing::Late => frame.tr("does not answer"),
            Standing::Shows if view.wants_attention() => frame.tr("wants to be looked at"),
            Standing::Shows if !acts => frame.tr("only to be seen"),
            _ => view.title(),
        };
    }
    let wide = frame.width(name, 13., true).ceil().min(title.w);
    frame.clipped(title, |frame| {
        let at = title.at(0., 0., wide, title.h);
        frame.line(at, name, 13., p.text, true, Align::Start);
        let at = title.at(wide + 10., 0., (title.w - wide - 10.).max(0.), title.h);
        frame.cut_line(at, said, 13., p.muted);
    });
}
