//! The focused input tells a platform input method what it holds, and takes the edits that method asks for beside its keys
//! (`InputEditorObserver`, `InputEditorRequests`): the local patch for Android's keyboard, which corrects and selects by them.
use std::{cell::RefCell, collections::VecDeque, rc::Rc, time::Duration};

use freya::prelude::*;
use freya_core::integration::{ImeEventName, PlatformEvent};
use freya_testing::prelude::*;

#[derive(Clone, Default)]
struct Ime {
    told: Rc<RefCell<Vec<(AccessibilityId, InputEditorState)>>>,
    asked: Rc<RefCell<VecDeque<InputEditorRequest>>>,
}

impl Ime {
    fn last(&self) -> InputEditorState {
        self.told
            .borrow()
            .last()
            .expect("an input was described")
            .1
            .clone()
    }

    fn ask(&self, test: &mut TestingRunner, request: InputEditorRequest) {
        self.asked.borrow_mut().push_back(request);
        test.press_key(Key::Named(NamedKey::Unidentified));
    }
}

const PLAIN: (f64, f64) = (60., 30.);
const MASKED: (f64, f64) = (60., 130.);

/// A plain input holding "Desk" over a masked one holding a secret, each in a row 100 high.
fn page() -> (TestingRunner, Ime, State<String>) {
    let ime = Ime::default();
    let given = ime.clone();
    let (mut test, plain) = TestingRunner::new(
        || {
            let plain = use_consume::<State<String>>();
            let secret = use_state(|| "hunter2".to_owned());
            rect()
                .child(
                    rect()
                        .height(Size::px(100.))
                        .child(Input::new(plain).width(Size::px(300.))),
                )
                .child(
                    rect().height(Size::px(100.)).child(
                        Input::new(secret)
                            .mode(InputMode::Hidden('*'))
                            .width(Size::px(300.)),
                    ),
                )
        },
        (400., 300.).into(),
        move |runner| {
            let (told, asked) = (given.told.clone(), given.asked.clone());
            GlobalContexts::get().insert_context(InputEditorObserver(Rc::new(move |id, state| {
                told.borrow_mut().push((id, state.clone()));
            })));
            GlobalContexts::get().insert_context(InputEditorRequests(Rc::new(move || {
                asked.borrow_mut().pop_front()
            })));
            runner.provide_root_context(|| State::create("Desk".to_owned()))
        },
        1.,
    );
    test.sync_and_update();
    (test, ime, plain)
}

fn preedit(test: &mut TestingRunner, text: &str) {
    test.send_event(PlatformEvent::ImePreedit {
        name: ImeEventName::Preedit,
        cursor: None,
        text: text.to_owned(),
    });
    test.sync_and_update();
}

/// Focused, the input says what it holds and where its cursor is; the composition is part of the text and has its range.
#[test]
fn the_focused_input_tells_its_text_selection_and_composition() {
    let (mut test, ime, _) = page();
    assert!(
        ime.told.borrow().is_empty(),
        "nothing is told before an input has focus"
    );
    test.click_at(PLAIN);
    test.press_key(Key::Named(NamedKey::End));
    assert_eq!(
        ime.last(),
        InputEditorState {
            text: "Desk".into(),
            selection: (4, 4),
            composing: None
        }
    );
    preedit(&mut test, "to");
    assert_eq!(
        ime.last(),
        InputEditorState {
            text: "Deskto".into(),
            selection: (6, 6),
            composing: Some((4, 6))
        }
    );
}

/// The method's own edits: a selection, a finished word taken back into composition, and a composition kept as text. The value
/// the input is bound to follows what is committed.
#[test]
fn the_focused_input_takes_the_selection_and_composition_the_method_asks_for() {
    let (mut test, ime, plain) = page();
    test.click_at(PLAIN);
    ime.ask(
        &mut test,
        InputEditorRequest::Select {
            anchor: 1,
            cursor: 3,
        },
    );
    assert_eq!(ime.last().selection, (1, 3));
    ime.ask(
        &mut test,
        InputEditorRequest::ComposeRegion { from: 0, to: 4 },
    );
    assert_eq!(
        ime.last(),
        InputEditorState {
            text: "Desk".into(),
            selection: (4, 4),
            composing: Some((0, 4))
        }
    );
    assert_eq!(*plain.peek(), "", "the composed word is not committed text");
    // A correction replaces the word, and finishing keeps it where it is.
    preedit(&mut test, "Disk");
    ime.ask(
        &mut test,
        InputEditorRequest::Select {
            anchor: 0,
            cursor: 0,
        },
    );
    ime.ask(&mut test, InputEditorRequest::FinishComposing);
    assert_eq!(
        ime.last(),
        InputEditorState {
            text: "Disk".into(),
            selection: (0, 0),
            composing: None
        }
    );
    assert_eq!(*plain.peek(), "Disk");
    // An unidentified key with nothing asked changes nothing.
    test.press_key(Key::Named(NamedKey::Unidentified));
    assert_eq!(*plain.peek(), "Disk");
}

/// A selection made leftwards keeps its moving end: told as (anchor, cursor), and Shift with an arrow moves the cursor end.
#[test]
fn a_leftward_selection_keeps_its_moving_end() {
    let (mut test, ime, _) = page();
    test.click_at(PLAIN);
    ime.ask(
        &mut test,
        InputEditorRequest::Select {
            anchor: 3,
            cursor: 1,
        },
    );
    assert_eq!(ime.last().selection, (3, 1));
    test.send_event(PlatformEvent::Keyboard {
        name: KeyboardEventName::KeyDown,
        key: Key::Named(NamedKey::ArrowLeft),
        code: Code::ArrowLeft,
        modifiers: Modifiers::SHIFT,
    });
    test.sync_and_update();
    assert_eq!(ime.last().selection, (3, 0));
}

/// A masked input is never described, and moving focus to it tells nothing of either input.
#[test]
fn a_masked_input_is_never_described() {
    let (mut test, ime, _) = page();
    test.click_at(PLAIN);
    test.sync_and_update();
    let plain_id = ime
        .told
        .borrow()
        .last()
        .expect("the plain input was described")
        .0;
    let before = ime.told.borrow().len();
    test.click_at(MASKED);
    test.write_text("x");
    assert_eq!(ime.told.borrow().len(), before, "{:?}", ime.told.borrow());
    assert!(
        ime.told
            .borrow()
            .iter()
            .all(|(id, state)| *id == plain_id && !state.text.contains("hunter"))
    );
    // Back on the plain input, it is told again from the start.
    test.click_at(PLAIN);
    test.sync_and_update();
    assert_eq!(ime.told.borrow().len(), before + 1);
    assert_eq!(ime.last().text, "Desk");
}

/// The touch markers on the page, left to right, as (left, top) of the room a finger takes each by.
fn markers(test: &TestingRunner) -> Vec<(f32, f32)> {
    let mut found: Vec<(f32, f32)> = test
        .query(&find::predicate("a touch marker", |node, _| {
            let area = node.layout().area;
            area.width() == 44. && area.height() == 44.
        }))
        .all()
        .into_iter()
        .map(|node| (node.layout().area.min_x(), node.layout().area.min_y()))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found
}

fn tap_touch(test: &mut TestingRunner, at: (f64, f64)) {
    test.press_touch_at(at);
    test.sync_and_update();
    test.release_touch_at(at);
    test.sync_and_update();
}

/// A touch puts the cursor with a marker under it, which typing takes away; a mouse never shows one.
#[test]
fn a_touch_shows_a_cursor_marker_that_typing_hides() {
    let (mut test, _, _) = page();
    test.click_at(PLAIN);
    test.sync_and_update();
    assert!(markers(&test).is_empty(), "a mouse click shows no marker");
    tap_touch(&mut test, PLAIN);
    assert_eq!(markers(&test).len(), 1, "a touch shows the cursor's marker");
    test.write_text("x");
    test.sync_and_update();
    assert!(markers(&test).is_empty(), "typing hides it");
}

/// A touch held on a word selects it, with a marker at each end and the edit toolbar; dragging the end marker moves only that
/// end, the toolbar away while it moves and back when it is let go.
#[test]
fn a_held_touch_selects_the_word_and_its_end_marker_moves_that_end() {
    let (mut test, ime, _) = page();
    // On the word, not past its end.
    let word = (24., 30.);
    test.press_touch_at(word);
    test.sync_and_update();
    test.poll(Duration::from_millis(50), Duration::from_millis(700));
    test.release_touch_at(word);
    test.sync_and_update();
    assert_eq!(ime.last().selection, (0, 4), "the held word is selected");
    let ends = markers(&test);
    assert_eq!(ends.len(), 2, "a marker at each end: {ends:?}");
    assert!(test.query(&find::text("Cut")).find().is_some(), "the toolbar shows");

    // The end marker's room starts at the end of the text; take it a little inside and drag it to the start of the text.
    let grab = (f64::from(ends[1].0) + 10., f64::from(ends[1].1) + 10.);
    // The middle of the word, where the finger is when it holds the marker that far left.
    let start_x = f64::from(ends[0].0) + 44.;
    let middle = (start_x + f64::from(ends[1].0)) / 2. + 10.;
    test.press_touch_at(grab);
    test.sync_and_update();
    test.move_touch_to((middle, grab.1));
    test.sync_and_update();
    assert!(test.query(&find::text("Cut")).find().is_none(), "no toolbar while a marker moves");
    let (anchor, cursor) = ime.last().selection;
    assert_eq!(anchor, 0, "the start stays where it was");
    assert!(cursor > 0 && cursor < 4, "the end moved inside the word: {cursor}");
    test.release_touch_at((middle, grab.1));
    test.sync_and_update();
    assert!(test.query(&find::text("Cut")).find().is_some(), "the toolbar is back");
    assert_eq!(markers(&test).len(), 2);
}
