# Maintained token-pasting dependency

Baseline: published freya-components 0.6.0-alpha.5, [revision `e154b2d1dd9d`](https://github.com/marc2332/freya/commit/e154b2d1dd9da002a7d7791be88dcbe5ef1367dc). The released source and MIT license are retained. Layout and gesture code uses the upstream positive `f64` scroll positions from [#2587](https://github.com/marc2332/freya/pull/2587).

Local change: replace only the `paste` dependency with `pastey` 0.2.3 using its documented Cargo package alias. Source calls remain unchanged. This removes the unmaintained dependency covered by RUSTSEC-2024-0436 without suppressing the advisory or removing application functionality. The packaging manifest and its source manifest describe the same dependency.

Compatibility reference: https://docs.rs/pastey/0.2.3/pastey/ documents this exact alias migration. Compatibility still requires compiling the actual consumers and running their behavior tests; the documentation alone is not verification.

Removal: drop this local patch when a compatible released upstream package uses a maintained replacement. Run the strict cross-target advisory gate and desktop/Android regression checks after removal.

# Input role and re-press hook

`src/input.rs` retains `Input::role`, the optional `InputPressedAgain` callback that reopens a dismissed Android keyboard, and the field-anchored toolbar on a held press. `InputEditLabels` localizes Select all, Copy, Cut and Paste; masked inputs offer only Select all and Paste. The toolbar and key bindings run through alpha.2's single asynchronous edit-and-validate path, so clipboard paste completes before validation and publication.

Removal: drop when upstream exposes an input role, a re-press hook, and a configurable held-press toolbar with equivalent masking and localization.

# The focused input describes itself to a platform input method

Local change in `src/input.rs`, a change to the contract of every `Input`, not of one field. Two optional global contexts, absent by default (desktop and the headless runner behave as upstream unless a test provides them):

- `InputEditorObserver`: while an input has focus and is not masked, it is called with the input's accessibility id and an `InputEditorState` (the text including any composition, the selection as anchor and cursor, the composition's range; UTF-16 units) once for each change. A masked input (`InputMode::Hidden`) is never described, whatever the platform asks.
- `InputEditorRequests`: the focused input takes `InputEditorRequest`s (`Select`, `ComposeRegion`, `FinishComposing`) when it receives a key `NamedKey::Unidentified`, and applies them to its editor; when the committed text changes, the bound value follows, so the value sync does not undo them. `FinishComposing` keeps the composition where it is, with the selection where it was.

Why: Android's keyboard (Gboard) edits a field through an `InputConnection` and must be told the field's text and selection, as an `EditText` tells it. Peersus's Android bridge (`crates/peersus-ui-android/src/text_input.rs`, `TextInputTarget.java`) told it nothing, so it corrected and selected blind. Seen on the NX (2026-12-12): after an autocorrection (`teh` → `the`), a long press in the device name field removed text (`Claude the` became `Claud`) and Gboard offered to undo an edit it believed it had made; its cursor keys and select mode reached no field. The bridge is the only consumer; it drops a request asked of a field that no longer has focus.

Tests: `tests/input_editor.rs` (run through `peersus-ui` as `toolkit_input_editor`): the focused input's text, selection and composition; the three requests and the bound value; a masked input never described, and focus moving back describes the plain input again.

Removal: drop when upstream `Input` exposes its editor state and takes selection and composition edits from a platform input method; then move the Android bridge to that API.

# Touch markers of a text field

Local change in `src/input.rs`. After a touch (always on Android; on desktop when the press is a touch, never with a mouse), the focused `Input` behaves as a touch text field: a touch shows a marker under the cursor for four seconds (typing hides it), a held touch selects the word under it (all of a masked text) and opens the edit toolbar, a double tap that selects a word opens it too, and a selection has a draggable marker at each end. Dragging a marker moves only its end (the ends never meet) or the cursor; the toolbar is hidden while a marker moves and comes back when it is let go. Markers are drawn on the overlay layer against the field, with a 44 px target around a 22 px mark, in the focus border colour; none while composing, on the placeholder, or for an end scrolled out of view. The toolbar reads in a touch field's order: Cut, Copy, Paste, Select all (Paste, Select all on a masked field).

Why: Android's own text fields have these markers; without them a selection in Peersus could not be adjusted by a finger, and the owner asked for the native behaviour (2026-12-12, compared on a phone with an `EditText`).

Tests: `tests/input_editor.rs` (`a_touch_shows_a_cursor_marker_that_typing_hides`, `a_held_touch_selects_the_word_and_its_end_marker_moves_that_end`).

Removal: drop when upstream `Input` draws touch selection handles with equivalent masking.

# Edit menu on a right click

[#2598](https://github.com/marc2332/freya/pull/2598) now supplies right-button routing. `src/input.rs` uses that routing for the same localized field-anchored toolbar as a held press, rather than showing both this toolbar and the upstream English cursor-positioned menu. The lift that opened it still keeps it open.

Removal: drop the menu override when the upstream input context menu can use the same presentation, actions and localization as the touch toolbar.

# A touch lift after a pause flings nothing

Local change in `src/scrollviews/use_scroll_controller.rs` (`release_drag`): a drag released more than `FLING_RELEASE_TIMEOUT` (100 ms) after its last move does not fling. The touchpad path (`scroll_gesture_phase`) already had this check and the touch path did not, so a finger held still for a second and then lifted threw the page by the speed it had before the pause (seen in a log on the ROG: about 630 px at the lift after 0.8 s of rest).

Alpha.4 still applies the timeout only to `scroll_gesture_phase(TouchPhase::Ended)` upstream. The finger-release handler in each scroll view calls `release_drag` directly after `TouchDrag::release`; [#2643](https://github.com/marc2332/freya/pull/2643) checks the owning finger, not elapsed time.

Removal: drop when upstream's touch release has the same check.

# A reversed flick flings with the finger

Local change in `src/scrollviews/use_scroll_controller.rs` (`Drag::track`): the velocity of a fling caught by a touch (`begin_drag`) is kept only on an axis the finger keeps moving along; where a movement goes the other way, the old velocity is replaced by the new sample instead of averaged with it. Upstream averaged them, so flicking up and down repeatedly threw the page back against a short reversal (headless: about 280 px the wrong way after one movement), which on Android read as stuttering only when the direction alternated. Repeated flicks the same way still add up.

Tests: `tests/scroll_gesture.rs` (`android_reversed_flick_flings_with_the_finger`, fails on the unchanged tracker), now run through `peersus-ui` with the other scroll tests.

Removal: drop when upstream's drag tracker does not carry momentum against the finger.

# One scroll view per touch drag

Dropped the local ownership implementation: [#2538](https://github.com/marc2332/freya/pull/2538) includes both single ownership and the direction-aware selection added downstream, including giving the outer view a drag when the inner view is already at the relevant end. The production scroll views and ownership tests now come from upstream. Peersus still runs its longer drag trajectories in `tests/scrollview_nested.rs`, migrated to positive offsets and checked by the headless `toolkit_` tests.

# A touch across a slider scrolls the page

`src/slider.rs` joins the upstream `touch_drag` controller, whose `DRAG_THRESHOLD` is exposed within this crate. A slider registers room in both directions along its axis, using positive `f64` scroll coordinates. A drag across it goes to the page; a drag along it or a stationary tap changes the value. With [#2643](https://github.com/marc2332/freya/pull/2643), the slider tracks the accepted `finger_id`, forwards it to movement and release, and clears the gesture on cancellation. Mouse, keyboard and wheel keep their existing paths.

Seen on the NX (2026-11-17): flicking Settings up and down with the finger starting on the interface size slider set the interface to 185 %, and the page did not scroll.

Tests: the local `tests/slider_touch.rs` (the cross-axis case fails on the unpatched slider) and the released `tests/slider.rs` run through `peersus-ui`. The local touch and scroll regressions use the alpha.4 runner methods ([#2649](https://github.com/marc2332/freya/pull/2649)); `tests/scroll_gesture.rs` also retains upstream's second-finger and cancellation coverage.

Removal: drop when upstream's slider gives a touch to the page that scrolls it.
