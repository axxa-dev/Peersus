//! A page of an extension and another application of the same person, in one process and through a real channel.
use super::*;
use crate::{
    Page,
    native::{
        App,
        contributed::tests::{DESKTOP, centre, node, plugin, replace, showing, snapshot},
    },
    view::View as Shown,
};
use serde_json::json;
use std::time::Instant;
use xen::{Changed, Headless, KeyValue, Keystroke, Modifiers, NamedKey};
use xen_lend::{InMemory, Lasts, Lender, LoanId, News, Question, Rights};

const BOARD: &str = "dev.example.board";
const HELP: &str = "Turn it on in the board.";

/// The other application: what is typed into a view it lends stands in that one.
struct Board {
    lender: Lender,
    digits: Option<xen_lend::Digits>,
    asks: Option<Question>,
    at: Option<LoanId>,
    typed: Vec<(LoanId, String)>,
}

impl Board {
    fn typed(&mut self) -> Option<&mut String> {
        let at = self.at?;
        let mut typed = self.typed.iter_mut();
        typed.find_map(|(loan, typed)| (*loan == at).then_some(typed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Of(LoanId);

impl Render for Board {
    type Action = Of;
    fn mounted(&mut self, redraw: Redraw) {
        self.lender.open(redraw).unwrap();
    }
    fn woken(&mut self) -> Changed<Of> {
        while let Some(news) = self.lender.news() {
            match news {
                News::Meets(stranger) => self.digits = Some(stranger.digits),
                News::Asks(question) => self.asks = Some(question),
                News::Withdrawn(loan) | News::Ended(loan, _) => {
                    self.asks.take_if(|asks| asks.loan == loan);
                }
                _ => {}
            }
        }
        Changed::All
    }
    fn windows(&self, windows: &mut Windows<Of>) {
        self.lender.windows(windows, Of);
    }
    fn in_window(&mut self, window: Option<Of>) {
        self.at = window.map(|of| of.0);
    }
    fn key(&mut self, key: &Keystroke<'_>) -> bool {
        let typed = self.typed();
        typed.map(|typed| typed.extend(key.text)).is_some()
    }
    fn render(&mut self, s: &mut Scene<Of>, r: Rect) -> Option<Duration> {
        if let Some(typed) = self.typed() {
            let typed = format!("typed:{typed}");
            s.quad(r, 0., 0x203040);
            s.label(8., 8., 16., false, 0xffffff, &typed);
        }
        None
    }
}

struct Both {
    board: Headless<Board>,
    window: Headless<App>,
    _place: tempfile::TempDir,
}

fn friends(own: Introduction) -> Friends {
    Friends::open(own, InMemory::default()).unwrap()
}

fn page() -> peersus_api::elements::Node {
    let whole = json!({"unit":"percent","value":10000});
    let rest = json!({"unit":"flex","value":1});
    node(json!({"k":"box","style":{"height":rest},"children":[
        {"k":"text","text":"Above"},
        {"k":"view","id":"shell","style":{"width":whole,"height":rest,"border":true,"radius":[12,12,12,12]}}
    ]}))
}

fn named(id: &str) -> ShownView {
    ShownView {
        plugin: plugin(),
        show: Show {
            id: id.into(),
            application: BOARD.into(),
            view: "board".into(),
            help: HELP.into(),
        },
    }
}

impl Both {
    /// Two that never met, with the page of the extension open.
    fn new() -> Self {
        // Two applications meet only where nobody else can go.
        use std::os::unix::fs::PermissionsExt;
        let private = std::fs::Permissions::from_mode(0o700);
        let place = tempfile::Builder::new()
            .permissions(private)
            .tempdir()
            .unwrap();
        let own = Introduction {
            id: Id::new(BOARD).unwrap(),
            name: Name::new("Board").unwrap(),
        };
        let lender = Lender::new(friends(own)).offer(xen_lend::Offer::new("board"));
        let board = Board {
            lender: lender.at(place.path()),
            digits: None,
            asks: None,
            at: None,
            typed: Vec::new(),
        };
        let mut board = Headless::new(board, 1, 1);
        let mut desktop = WindowState::new((1., 1.), 1.);
        desktop.windows = true;
        board.window(desktop);

        let mut shown = snapshot(page());
        shown.shown_views = vec![named("shell")];
        // Its borrower meets the board in that place, and is there before the first frame looks for one.
        let mut window = showing(&snapshot(node(json!({"k":"column"}))), DESKTOP);
        let mut borrower = Borrower::new(friends(own_name())).at(place.path());
        borrower.mounted(window.app().redraw.clone().unwrap());
        window.app_mut().lent.borrower = Some(Ok(borrower));
        window.app_mut().view = Some(Shown::of(&shown));
        window.app_mut().follow_views();
        window.focus(true);
        window.frame();
        let mut both = Self {
            board,
            window,
            _place: place,
        };
        both.settle();
        both
    }

    /// Two that the person paired, in the windows of both. The one asks the other at once.
    fn paired() -> Self {
        let mut both = Self::new();
        both.press("Pair");
        both.board.app_mut().lender.pair(Duration::from_secs(10));
        let digits = both.wait(|both| both.board.app().digits);
        both.until(|both| both.says(&digits.to_string()));
        both.press("Yes, the same");
        assert!(both.says("Now say yes in Board too."), "{}", both.words());
        both.board.app_mut().lender.agree(digits, true);
        both.until(|both| both.board.app().asks.is_some());
        both.settle();
        both
    }

    /// The page shows the view, and it has the keyboard.
    fn lent() -> Self {
        let mut both = Self::paired();
        both.lend(Rights::ACT);
        both
    }

    fn lend(&mut self, rights: Rights) {
        let asks = self.wait(|both| both.board.app_mut().asks.take());
        let board = self.board.app_mut();
        board.typed.push((asks.loan, String::new()));
        board.lender.lend(asks.loan, rights, Lasts::Once).unwrap();
        self.until(|both| both.count("typed:") == both.loans());
        self.settle();
    }

    fn turn(&mut self) {
        if self.board.needs_frame() {
            self.board.frame();
        }
        if self.window.needs_frame() {
            self.window.frame();
        }
    }

    #[track_caller]
    fn wait<R>(&mut self, mut found: impl FnMut(&mut Self) -> Option<R>) -> R {
        let late = Instant::now() + Duration::from_secs(20);
        loop {
            self.turn();
            if let Some(found) = found(self) {
                return found;
            }
            assert!(Instant::now() < late, "it never came: {}", self.words());
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    #[track_caller]
    fn until(&mut self, mut it_is: impl FnMut(&mut Self) -> bool) {
        self.wait(|both| it_is(both).then_some(()));
    }

    /// Goes on until nothing is under way any more.
    fn settle(&mut self) {
        let mut quiet = Instant::now();
        while quiet.elapsed() < Duration::from_millis(40) {
            if self.board.needs_frame() || self.window.needs_frame() {
                quiet = Instant::now();
            }
            self.turn();
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// The windows that are seen, this one first.
    fn seen(&self) -> Vec<Option<Action>> {
        let all = self.window.windows().into_iter();
        let seen = all.filter_map(|(id, seen)| seen.then_some(Some(id)));
        std::iter::once(None).chain(seen).collect()
    }
    fn in_each<R>(&mut self, mut look: impl FnMut(&mut Headless<App>) -> Option<R>) -> Option<R> {
        let found = self.seen().into_iter().find_map(|window| {
            self.window
                .turn_to(window)
                .then(|| look(&mut self.window))?
        });
        self.window.turn_to(None);
        found
    }

    /// What is written in all of them, each text on one line.
    fn words(&mut self) -> String {
        let mut words = String::new();
        self.in_each(|window| {
            words.push_str(&window.scene().text.replace('\n', " "));
            words.push('|');
            None::<()>
        });
        words
    }
    fn says(&mut self, words: &str) -> bool {
        self.count(words) > 0
    }
    fn count(&mut self, words: &str) -> usize {
        self.words().matches(words).count()
    }

    /// Where the name stands over each view that is seen, and where something to press is, from the left and then from above.
    fn names(&self) -> Vec<Rect> {
        self.buttons("Board")
    }
    fn buttons(&self, name: &str) -> Vec<Rect> {
        let scene = self.window.scene();
        let all = scene.described().iter();
        let named = all.filter(|one| one.role == Role::Button && scene.name(one) == name);
        let mut found: Vec<Rect> = named.map(|one| one.bounds).collect();
        found.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        found
    }

    #[track_caller]
    fn press(&mut self, button: &str) {
        let pressed = self.in_each(|window| {
            let (x, y) = centre(window.find(Role::Button, button)?.bounds);
            window.click(x, y);
            Some(())
        });
        assert!(pressed.is_some(), "no {button}: {}", self.words());
        self.settle();
    }
    fn click(&mut self, at: Rect) {
        let (x, y) = centre(at);
        self.window.click(x, y);
        self.settle();
    }

    fn type_in(&mut self, text: &str) {
        for letter in text.chars() {
            let letter = letter.to_string();
            self.stroke(Keystroke::new(KeyValue::Character(&letter)).text(&letter));
        }
    }
    fn stroke(&mut self, stroke: Keystroke<'_>) {
        self.window.key(stroke);
        self.window.key_up(stroke);
        self.settle();
    }

    /// What was typed into each view there was, the first one first.
    fn typed(&self) -> Vec<&str> {
        let typed = self.board.app().typed.iter();
        typed.map(|(_, typed)| typed.as_str()).collect()
    }
    fn has_keyboard(&self) -> bool {
        let mut held = self.window.app().lent.held.values();
        held.any(|held| held.panes.iter().any(|pane| pane.typed))
    }
    fn loans(&self) -> usize {
        self.board.app().lender.loans().len()
    }
    fn open(&mut self, page: Page) {
        self.window.app_mut().page = page;
        self.window.frame();
        self.settle();
    }
}

fn own_name() -> Introduction {
    own()
}

#[test]
fn a_page_has_the_two_paired_then_shows_the_view_with_whose_it_is_and_types_into_it() {
    let mut both = Both::new();
    // Nobody is asked before the person paired the two, and the extension's words say where that is done.
    assert!(
        both.says("This page shows a part of dev.example.board."),
        "{}",
        both.words()
    );
    assert!(both.says(HELP) && both.board.app().asks.is_none());

    both = Both::paired();
    assert!(
        both.says("Board asks whether it may be shown here."),
        "{}",
        both.words()
    );
    assert!(!both.says(HELP));
    // Nothing is typed anywhere before there is something to see.
    both.type_in("no");
    both.lend(Rights::ACT);
    assert!(both.says("Above") && both.says("Board"), "{}", both.words());
    assert!(both.has_keyboard());
    both.type_in("ls s");
    assert_eq!(both.typed(), ["ls s"]);
    assert!(both.says("typed:ls s"), "{}", both.words());

    // The one stroke that leads out does, and what follows is this window's again. Its name leads back in.
    both.stroke(Keystroke::new(KeyValue::Named(NamedKey::Escape)).modifiers(Modifiers::SHIFT));
    both.type_in("x");
    assert_eq!((both.typed(), both.has_keyboard()), (vec!["ls s"], false));
    both.press("Board");
    both.type_in("y");
    assert_eq!(both.typed(), ["ls sy"]);
}

#[test]
fn a_view_goes_on_unseen_and_without_the_keyboard_while_another_page_is_open() {
    let mut both = Both::lent();
    let page = both.window.app().page;
    both.open(Page::Send);
    assert!(!both.says("typed:") && !both.has_keyboard());
    both.type_in("secret");
    assert_eq!((both.typed(), both.loans()), (vec![""], 1));
    both.open(page);
    // The same loan, there at once and typed into again: nobody is asked twice.
    assert!(both.says("typed:") && both.has_keyboard() && both.board.app().asks.is_none());
    both.type_in("ls");
    assert_eq!((both.typed(), both.loans()), (vec!["ls"], 1));

    // What lies over the page has the keyboard, and the view has it again afterwards.
    let covers = |both: &mut Both, covers| {
        both.window.app_mut().choosing = covers;
        both.window.frame();
        both.settle();
    };
    covers(&mut both, true);
    both.type_in("secret");
    assert_eq!(both.typed(), ["ls"], "typed into what is covered");
    covers(&mut both, false);
    both.press("Board");
    both.type_in("x");
    assert_eq!(both.typed(), ["lsx"]);
}

#[test]
fn a_view_is_given_back_by_its_button_and_when_its_extension_names_it_no_more() {
    let mut both = Both::lent();
    both.press("Close");
    both.until(|both| both.loans() == 0);
    assert!(
        both.says("It has ended.") && !both.says("typed:"),
        "{}",
        both.words()
    );
    // It is asked for again by the person alone.
    both.settle();
    assert!(both.board.app().asks.is_none());
    both.press("Open again");
    both.lend(Rights::ACT);
    assert_eq!(both.loans(), 1);

    // Another page does not end it, and another view under the same name does.
    replace(&mut both.window, page());
    both.settle();
    assert_eq!(both.loans(), 1);
    both.window
        .app_mut()
        .view
        .as_mut()
        .unwrap()
        .shown_views
        .clear();
    both.window.app_mut().follow_views();
    both.window.frame();
    both.until(|both| both.loans() == 0);
    assert!(
        !both.says("typed:") && !both.says("It has ended."),
        "{}",
        both.words()
    );
}

#[test]
fn what_the_other_application_does_is_said_in_the_views_place() {
    let mut both = Both::lent();
    let loan = both.board.app().lender.loans()[0].id;
    both.board.app_mut().lender.cover(loan, true);
    both.until(|both| both.says("Board covers it for now."));
    assert!(!both.says("typed:"));
    both.board.app_mut().lender.cover(loan, false);
    both.until(|both| both.says("typed:"));
    both.board.app_mut().lender.close();
    both.until(|both| both.says("Ask again"));
    assert!(!both.says("typed:"), "{}", both.words());
    // Nobody is there to be asked: the extension's words say what to do about it.
    both.press("Ask again");
    both.until(|both| both.says("Board does not answer."));
    assert!(both.says(HELP), "{}", both.words());
}

#[test]
fn a_view_that_is_only_to_be_seen_takes_no_key_and_says_so() {
    let mut both = Both::paired();
    both.lend(Rights::SEE);
    assert!(both.says("only to be seen"), "{}", both.words());
    both.type_in("ls");
    assert_eq!(both.typed(), [""]);
    // A second one would show the same.
    assert!(both.buttons("Split").is_empty() && both.buttons("Close").len() == 1);
}

#[test]
fn a_settings_card_and_a_place_too_small_show_nothing_of_a_view() {
    let mut both = Both::lent();
    let small = json!({"width":{"unit":"px","value":600},"height":{"unit":"px","value":100}});
    let small = json!({"k":"box","children":[{"k":"view","id":"shell","style":small}]});
    replace(&mut both.window, node(small));
    both.settle();
    assert!(
        !both.says("typed:") && !both.has_keyboard(),
        "{}",
        both.words()
    );
    // It is still lent, and there again once there is room.
    replace(&mut both.window, page());
    both.settle();
    assert!(both.says("typed:") && both.loans() == 1);
}

#[test]
fn this_application_is_told_of_as_one_that_can_be_paired() {
    let own = own();
    assert_eq!(
        (own.id.as_str(), own.name.as_str()),
        ("dev.axxa.peersus", "Peersus")
    );
}

#[test]
fn a_place_is_split_and_each_half_is_lent_and_typed_into_on_its_own() {
    let mut both = Both::lent();
    both.type_in("a");
    both.press("Split");
    // The other application is asked for the second as for the first, which is seen all the while.
    assert!(
        both.says("typed:a") && both.says("Board asks whether it may be shown here."),
        "{}",
        both.words()
    );
    assert!(both.buttons("Split").is_empty(), "a third one is offered");
    both.lend(Rights::ACT);
    both.type_in("b");
    assert_eq!((both.typed(), both.loans()), (vec!["a", "b"], 2));

    // They are beside each other, and the name of each leads into it.
    let names = both.names();
    assert!(names.len() == 2 && names[0].x + names[0].w < names[1].x);
    both.click(names[0]);
    both.type_in("c");
    assert_eq!(both.typed(), ["ac", "b"]);

    // Both go on while another page is open, and the one that was typed into last is again.
    let page = both.window.app().page;
    both.open(Page::Send);
    both.open(page);
    both.type_in("d");
    assert_eq!((both.typed(), both.loans()), (vec!["acd", "b"], 2));

    // The one that is closed leaves its half to the other, which can be split again.
    both.click(both.buttons("Close")[0]);
    both.until(|both| both.loans() == 1);
    both.settle();
    both.type_in("e");
    assert_eq!(both.typed(), ["acd", "be"]);
    assert_eq!((both.names().len(), both.buttons("Split").len()), (1, 1));
    assert!(both.board.app().asks.is_none());
}

#[test]
fn a_half_goes_with_what_ran_in_it_and_says_why_where_that_is_not_what_the_person_did() {
    let mut both = Both::lent();
    both.press("Split");
    both.lend(Rights::ACT);
    let leave = |both: &mut Both| {
        let loan = both.board.app().lender.loans().last().unwrap().id;
        both.board.app_mut().lender.end(loan);
    };
    leave(&mut both);
    both.until(|both| both.names().len() == 1);
    both.settle();
    assert!(!both.says("It has ended."), "{}", both.words());
    both.type_in("x");
    assert_eq!(both.typed(), ["x", ""]);

    // The other application ends: each half says so, and one of them can be closed.
    both.press("Split");
    both.lend(Rights::ACT);
    both.board.app_mut().lender.close();
    both.until(|both| both.count("Ask again") == 2);
    both.press("Close");
    assert_eq!(both.count("Ask again"), 1, "{}", both.words());
    assert!(!both.says("Close"), "the last one is closed away");
}

#[test]
fn the_last_view_of_a_place_says_that_it_has_ended() {
    let mut both = Both::lent();
    let loan = both.board.app().lender.loans()[0].id;
    both.board.app_mut().lender.end(loan);
    both.until(|both| both.says("It has ended."));
    assert!(!both.says("typed:"), "{}", both.words());
    both.press("Open again");
    both.lend(Rights::ACT);
    assert_eq!(both.loans(), 1);
}

#[test]
fn a_place_without_room_for_two_is_not_split_and_shows_one_of_them() {
    let small = |w: u32, h: u32| {
        let style = json!({"width":{"unit":"px","value":w},"height":{"unit":"px","value":h}});
        node(json!({"k":"box","children":[{"k":"view","id":"shell","style":style}]}))
    };
    let mut both = Both::lent();
    both.press("Split");
    both.lend(Rights::ACT);
    replace(&mut both.window, small(380, 260));
    both.settle();
    assert_eq!((both.names().len(), both.loans()), (1, 2));
    // Whoever types now does not type into the one that is not seen.
    both.type_in("secret");
    assert_eq!(both.typed(), ["", ""]);
    both.press("Close");
    both.until(|both| both.loans() == 1);
    assert_eq!((both.names().len(), both.buttons("Split").len()), (1, 0));
    replace(&mut both.window, page());
    both.settle();
    assert_eq!(both.buttons("Split").len(), 1);
}

#[test]
fn halves_are_beside_each_other_in_a_wide_place_and_over_each_other_in_a_high_one() {
    let (halves, line) = super::halves(Rect::new(10., 20., 1001., 600.));
    let half = |x, y, w, h| Rect::new(x, y, w, h);
    assert_eq!(
        (halves, line),
        (
            [half(10., 20., 500., 600.), half(511., 20., 500., 600.)],
            half(510., 20., 1., 600.)
        )
    );
    let (halves, line) = super::halves(Rect::new(10., 20., 700., 602.));
    assert_eq!(
        (halves, line),
        (
            [half(10., 20., 700., 300.), half(10., 321., 700., 301.)],
            half(10., 320., 700., 1.)
        )
    );
}

#[test]
fn nothing_to_press_over_a_view_is_under_the_bell() {
    let mut both = Both::lent();
    let view = both.window.app_mut().view.as_mut().unwrap();
    view.kept = vec![crate::view::KeptCard {
        id: 42,
        from: Some("Practice".into()),
        text: "An earlier event".into(),
        count: 1,
        own: false,
    }];
    for (width, height) in [DESKTOP, (760, 900)] {
        both.window.resize(width, height);
        both.window.frame();
        both.settle();
        let bell = both.buttons("Notifications: 1");
        assert_eq!(bell.len(), 1);
        for name in ["Board", "Split", "Close"] {
            let buttons = both.buttons(name);
            assert_eq!(buttons.len(), 1, "{name} at {width}×{height}");
            let under = buttons[0].intersect(bell[0]);
            assert!(under.w <= 0. || under.h <= 0., "{name}: {under:?}");
        }
    }
}
