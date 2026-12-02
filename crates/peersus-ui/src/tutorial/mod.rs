//! First-run practice on the actual window. The coach owns the lesson and its illustrations;
//! the window gets an isolated Snapshot and Command endpoint, not another set of app screens.
mod flow;
mod sandbox;
mod scenes;
mod sim;
mod spotlight;

pub(crate) use flow::Step;
use flow::{Outcome, Press, Tour};
#[cfg(all(test, feature = "headless"))]
pub(crate) use sim::{Rng, Round, Wrong};
#[cfg(all(test, feature = "headless"))]
pub(crate) use spotlight::MeasuredSpot;
pub(crate) use spotlight::{Anchor, Spotlight};

use freya::prelude::*;
use peersus_core::{config::SettingsPatch, model::Command, plugins::PluginId};
use std::{path::PathBuf, rc::Rc, time::Duration};

use crate::{
    Link, Page, PublishedView, back, back_hint, field, i18n, link, mono,
    send_page::InitialSend,
    theme::Palette,
    view::{self, CircleAct, SafeArea, WindowBar},
};
use sandbox::Sandbox;
use spotlight::{COACH_LAYER, Shade};

/// Deterministic numbers when a headless window needs to play both sides of the pairing.
#[cfg(all(test, feature = "headless"))]
#[derive(Clone, Copy)]
pub(crate) struct Seed(pub(crate) u64);

fn seed() -> u64 {
    #[cfg(all(test, feature = "headless"))]
    if let Some(seed) =
        GlobalContexts::try_get().and_then(|contexts| contexts.try_get_context::<Seed>())
    {
        return seed.0;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    nanos ^ u64::from(std::process::id()).rotate_left(32)
}

/// The sole writable bridge out of the practice: an explicit name confirmation or finish.
async fn save(owner: &Link, name: Option<String>, finish: bool) -> Result<(), &'static str> {
    let current = owner.client().snapshot();
    let device_name = name.filter(|name| *name != current.settings.device_name);
    let tutorial_seen = (finish && !current.settings.tutorial_seen).then_some(true);
    if owner.read_only() || (device_name.is_none() && tutorial_seen.is_none()) {
        return Ok(());
    }
    owner
        .client()
        .command(Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                device_name,
                tutorial_seen,
                ..Default::default()
            }),
        })
        .await
        .map(|_| ())
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Control {
    pub(crate) run: State<Option<Step>>,
    tour: State<Tour>,
    sandbox: State<Option<Rc<Sandbox>>>,
    model: State<Option<PublishedView>>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Presentation {
    pub(crate) view: PublishedView,
    pub(crate) link: Link,
    pub(crate) step: Step,
    pub(crate) restore: u64,
    pub(crate) recipient: Option<String>,
    pub(crate) extension: Option<(PluginId, String)>,
    pub(crate) send: InitialSend,
}

impl Control {
    pub(crate) fn use_tour(owner: Option<&Link>, language: i18n::Language) -> Self {
        use_hook(move || {
            let control = Self {
                run: State::create(None),
                tour: State::create(Tour::new(seed())),
                sandbox: State::create(None),
                model: State::create(None),
            };
            if let Some(owner) = owner
                && !owner.read_only()
                && !owner.client().snapshot().settings.tutorial_seen
                && !std::env::var("PEERSUS_PAGE").is_ok_and(|page| !page.is_empty())
            {
                control.start(owner, language);
            }
            control
        })
    }

    pub(crate) fn restart(mut self, owner: &Link, language: i18n::Language) {
        if self.run.peek().is_none() {
            let again = self.tour.peek().restarted();
            self.tour.set(again);
            self.start(owner, language);
        }
    }

    fn start(mut self, owner: &Link, language: i18n::Language) {
        let (sandbox, mut commands) = Sandbox::new(owner, language);
        let sandbox = Rc::new(sandbox);
        let endpoint = Rc::downgrade(&sandbox);
        self.sandbox.set(Some(sandbox));
        self.run.set(Some(Step::Intro));
        self.publish();
        // A producer can finish after Back or Skip. This task cannot answer on behalf of
        // a different rehearsal, nor keep its own client alive once its window lets go.
        // It belongs to the window, not to the press that started it: a replay is started from a button in Settings, and a task of that
        // button's scope would end with Settings, leaving every practice command answered "Application stopped" (the code of step 3 then
        // never comes, and the circle asks for a file again).
        spawn_in_scope(
            async move {
                while commands
                    .answer_next(|command| {
                        let sandbox = endpoint.upgrade()?;
                        if !Rc::ptr_eq(self.sandbox.peek().as_ref()?, &sandbox) {
                            return None;
                        }
                        let step = (*self.run.peek())?;
                        let (reply, press) = sandbox.command(step, &self.tour.peek(), command)?;
                        if reply.is_ok()
                            && let Some(press) = press
                            && !self.press(press)
                        {
                            return Some(Err("That practice action is not available now"));
                        }
                        Some(reply)
                    })
                    .await
                {}
            },
            ScopeId::ROOT,
        );
    }

    fn publish(mut self) {
        if let Some(step) = *self.run.peek()
            && let Some(sandbox) = self.sandbox.peek().as_ref()
        {
            let snapshot = sandbox.publish(step, &self.tour.peek());
            let mut next = view::View::of(&snapshot);
            // These are already in the practice history by the time Receive is opened.
            // Send uses its returned batch ids; Transfers still lists the full record.
            next.transfers_at_start = [sandbox::QR_TRANSFER, sandbox::SENT]
                .map(str::to_owned)
                .into();
            if self.model.peek().as_ref().is_none_or(|old| **old != next) {
                self.model.set(Some(next.into()));
            }
        }
    }

    pub(crate) fn presentation(self) -> Option<Presentation> {
        let step = (*self.run.read())?;
        let sandbox = self.sandbox.read();
        let sandbox = sandbox.as_ref()?;
        let tour = self.tour.read();
        let restored = match step {
            Step::SentByCode => Some(sandbox::QR_TRANSFER),
            Step::SentDirect => Some(sandbox::SENT),
            _ => None,
        };
        Some(Presentation {
            view: self.model.read().clone()?,
            link: sandbox.link.clone(),
            step,
            restore: tour.restore,
            recipient: tour.data.peer.and_then(|index| sandbox.peer_id(index)),
            extension: sandbox.choice(tour.data.extension),
            send: InitialSend {
                paths: matches!(step, Step::MakeCode | Step::SavedPeer | Step::HoldCircle)
                    .then(|| PathBuf::from(sandbox::FILE))
                    .into_iter()
                    .collect(),
                batch: restored.map(str::to_owned).into_iter().collect(),
            },
        })
    }

    fn press(mut self, press: Press) -> bool {
        let Some(step) = *self.run.peek() else {
            return false;
        };
        let mut next = self.tour.peek().clone();
        let fraction = (press == Press::CancelTransfer).then(|| {
            let reduced = self
                .sandbox
                .peek()
                .as_ref()
                .is_some_and(|s| s.link.client().snapshot().settings.reduced_motion);
            sandbox::ongoing(&next, reduced).percent
        });
        match next.press(step, press) {
            Outcome::Ignored => return false,
            Outcome::Stayed => self.tour.set(next),
            Outcome::Moved(to) => {
                if let Some(fraction) = fraction {
                    next.data.cancelled_percent = fraction;
                }
                self.tour.set(next);
                self.run.set(Some(to));
            }
        }
        self.publish();
        true
    }

    pub(crate) fn navigate(mut self, page: Page) {
        let Some(step) = *self.run.peek() else {
            return;
        };
        let mut next = self.tour.peek().clone();
        if let Some(to) = next.navigate(step, page) {
            self.tour.set(next);
            self.run.set(Some(to));
            self.publish();
        }
    }

    pub(crate) fn pick(self) {
        self.press(Press::Circle(CircleAct::Choose));
    }

    pub(crate) fn peer(self, id: &str) {
        let index = self
            .sandbox
            .peek()
            .as_ref()
            .and_then(|sandbox| sandbox.peer_index(id));
        if let Some(index) = index {
            self.press(Press::Peer(index));
        }
    }

    pub(crate) fn switcher(self, open: bool) {
        self.press(Press::Switcher(open));
    }

    pub(crate) fn extension(self, plugin: &PluginId, page: &str) {
        let index = self
            .sandbox
            .peek()
            .as_ref()
            .and_then(|sandbox| sandbox.extension(plugin, page));
        if let Some(index) = index {
            self.press(Press::Extension(index));
        }
    }

    fn previous(mut self) {
        if self.run.peek().is_none() {
            return;
        }
        let mut next = self.tour.peek().clone();
        if let Some(step) = next.back() {
            self.tour.set(next);
            self.run.set(Some(step));
            self.publish();
        }
    }

    fn elapse(mut self, step: Step) {
        let mut next = self.tour.peek().clone();
        if let Some(to) = next.elapse(step) {
            self.tour.set(next);
            self.run.set(Some(to));
            self.publish();
        }
    }

    fn finish(mut self) {
        self.run.set(None);
        self.model.set(None);
        self.sandbox.set(None);
    }
}

pub(crate) fn target(step: Step, pair: Option<String>) -> Option<Anchor> {
    Some(match step {
        Step::Name | Step::SamplePicker => Anchor::Coach,
        Step::ChooseFile | Step::MakeCode | Step::HoldCircle => Anchor::SendCircle,
        Step::SentByCode | Step::SentDirect | Step::Switched => Anchor::Continue,
        Step::SavedPeer => Anchor::SendDevices,
        Step::Offer => Anchor::Offer,
        Step::AddPeer => Anchor::AddDevice,
        Step::PairNumber => Anchor::Pairing(pair?),
        Step::Transfers => Anchor::Transfer(sandbox::ONGOING.to_owned()),
        Step::Switcher => Anchor::SwitcherButton,
        Step::SwitchChoice => Anchor::SwitcherMenu,
        _ => Anchor::Navigation(step.next_place()?),
    })
}

/// The one button inside the lit control that the step asks for, when the control holds more than one: never a number of the pairing,
/// which the person is to find by themselves.
pub(crate) fn press(step: Step) -> Option<Anchor> {
    match step {
        Step::Offer => Some(Anchor::Accept),
        Step::Transfers => Some(Anchor::Cancel(sandbox::ONGOING.to_owned())),
        _ => None,
    }
}

#[derive(PartialEq)]
pub(crate) struct Coach {
    pub(crate) control: Control,
    pub(crate) owner: Link,
    pub(crate) step: Step,
    pub(crate) spotlight: Spotlight,
    pub(crate) safe: SafeArea,
    pub(crate) dock: WindowBar,
    pub(crate) form: view::Form,
    pub(crate) room: (f32, f32),
    pub(crate) palette: Palette,
    pub(crate) reduced: bool,
    pub(crate) system_back: bool,
}

impl Component for Coach {
    fn render(&self) -> impl IntoElement {
        let (control, step, palette, reduced) =
            (self.control, self.step, self.palette, self.reduced);
        let mut busy = use_state(|| false);
        let mut error = use_state(|| None::<&'static str>);
        let mut name = use_state(|| self.owner.client().snapshot().settings.device_name.clone());
        let state = control.tour.read();
        let generation = state.generation;
        let can_go_back = state.can_go_back();
        let clock = step.timed(reduced).map(|(time, _)| time);
        let refresh = !reduced
            && matches!(
                step,
                Step::Sending | Step::Receiving | Step::Transfers | Step::Fireworks
            );
        use_side_effect_with_deps(
            &(step, generation, clock, refresh),
            move |&(step, generation, clock, refresh)| {
                if clock.is_none() && !refresh {
                    return;
                }
                let last = clock.unwrap_or(sim::ONGOING_MS);
                let interval = if refresh { 125 } else { last };
                spawn(async move {
                    let mut elapsed = 0;
                    while elapsed < last {
                        let wait = interval.min(last - elapsed);
                        if link::after(Duration::from_millis(wait)).await.is_err()
                            || *control.run.peek() != Some(step)
                            || control.tour.peek().generation != generation
                        {
                            return;
                        }
                        elapsed += wait;
                        if elapsed >= last && clock.is_some() {
                            control.elapse(step);
                        } else {
                            control.publish();
                        }
                    }
                });
            },
        );
        let stack = consume_context::<back::BackStack>();
        let back = EventHandler::new(move |()| control.previous());
        back::use_page_back(true, back);
        let owner = self.owner.clone();
        let submit = EventHandler::new(move |finish: bool| {
            if *busy.peek() || *control.run.peek() != Some(step) {
                return;
            }
            let typed = name.peek().trim().to_owned();
            let changed = (step == Step::Name && !typed.is_empty()).then_some(typed);
            busy.set(true);
            error.set(None);
            let owner = owner.clone();
            spawn_in_window(async move {
                let result = save(&owner, changed.clone(), finish).await;
                let Some(mut saving) = busy.try_write() else {
                    return;
                };
                *saving = false;
                drop(saving);
                if !finish
                    && (*control.run.peek() != Some(step)
                        || control.tour.peek().generation != generation)
                {
                    return;
                }
                match result {
                    Ok(()) => {
                        if let Some(changed) = changed
                            && let Some(mut name) = name.try_write()
                        {
                            *name = changed;
                        }
                        if finish {
                            control.finish();
                        } else {
                            control.press(Press::Named);
                        }
                    }
                    Err(reason) => {
                        if let Some(mut shown) = error.try_write() {
                            *shown = Some(reason);
                        }
                    }
                }
            });
        });
        let skip = {
            let submit = submit.clone();
            move |_| submit.call(true)
        };
        let back = move |_| {
            stack.close_top();
        };
        let text = |words| {
            label()
                .width(Size::fill())
                .text(i18n::tr(words))
                .color(palette.muted)
                .font_size(15.)
        };
        let title = |words| {
            label()
                .width(Size::fill())
                .text(i18n::tr(words))
                .color(palette.text)
                .font_size(30.)
                .font_weight(FontWeight::BOLD)
        };
        let bar_top = self.safe.top + self.dock.clearance().0 + 8.;
        let foot = self.safe.bottom + self.dock.clearance().1;
        let right = self.safe.right + 12.;
        // The bar of the practice moves out from over the control to press whenever it would stand over it: under it, or beside it when
        // there is no room under it (the rows of the switcher's open list, the switcher beside the logo on a narrow phone, the circle of
        // a phone held sideways). Not for what is the practice's own (its note, its Continue): that is in the bar, and would push the bar
        // away from itself. The practice is laid out inside the system's bars, and the controls are measured in the window: the place is
        // chosen in the window's pixels and given back in the practice's.
        let (inside_left, inside_top) = (self.safe.left, self.safe.top);
        let (bar_top, bar_right) = target(step, sandbox::pair_request(&state))
            .filter(|anchor| !matches!(anchor, Anchor::Coach | Anchor::Continue))
            .map_or((bar_top, self.room.0 - right), |anchor| {
                let (top, right) = self.spotlight.controls_place(
                    &anchor,
                    bar_top + inside_top,
                    self.room.0 - right + inside_left,
                    self.room.1 - foot - 8. + inside_top,
                );
                (top - inside_top, right - inside_left)
            });
        let right = self.room.0 - bar_right;
        let width = (self.room.0 - self.safe.left - self.safe.right - 28.).clamp(150., 450.);
        let stacked = width < 360.;
        let on_continue = move |_| {
            control.press(Press::Continue);
        };
        let count = i18n::format(
            i18n::language(),
            "Step {number} of {total}",
            &[("number", &step.number().to_string()), ("total", "9")],
        );
        let bar = rect()
            .layer(COACH_LAYER)
            .position(Position::new_absolute().top(bar_top).right(right))
            .on_sized(self.spotlight.measure_bar())
            .spacing(4.)
            .cross_align(Alignment::end())
            .max_width(Size::px(width))
            .child(
                rect()
                    .maybe(!stacked, |el| {
                        el.horizontal().content(Content::wrap_spacing(6.))
                    })
                    .padding(6.)
                    .corner_radius(10.)
                    .background(palette.raised)
                    .cross_align(if stacked {
                        Alignment::end()
                    } else {
                        Alignment::center()
                    })
                    .spacing(6.)
                    .child(
                        rect()
                            .interactive(false)
                            .spacing(3.)
                            .child(mono(count, palette.text, 11.))
                            .child(mono(
                                i18n::tr("Practice · nothing is sent"),
                                palette.muted,
                                10.,
                            )),
                    )
                    .child(
                        rect()
                            .horizontal()
                            .spacing(6.)
                            .child(
                                Button::new()
                                    .outline()
                                    .enabled(can_go_back && !busy())
                                    .on_press(back)
                                    .child(i18n::tr("Back")),
                            )
                            .child(
                                Button::new()
                                    .outline()
                                    .enabled(!busy())
                                    .on_press(skip)
                                    .child(i18n::tr("Skip tutorial")),
                            ),
                    ),
            )
            .maybe_child(
                matches!(step, Step::SentByCode | Step::SentDirect | Step::Switched).then(|| {
                    Anchor::Continue.mark(
                        rect().child(
                            Button::new()
                                .filled()
                                .on_press(on_continue)
                                .child(i18n::tr("Continue")),
                        ),
                    )
                }),
            )
            .maybe_child(error().map(|message| {
                label()
                    .text(i18n::tr(message))
                    .color(palette.bad)
                    .font_size(14.)
            }));
        // The card over the whole window, for exactly the steps that hide the page (`Step::covers_page`).
        let scene = step.covers_page().then(|| match step {
            Step::Intro => rect().spacing(14.).cross_align(Alignment::center())
                .child(scenes::IntroMark { palette, reduced })
                .child(title("Make files fly.").text_align(TextAlign::Center))
                .child(text("Send between your devices, directly, without an account or a cloud folder.").text_align(TextAlign::Center))
                .child(Button::new().filled().on_press(move |_| { control.press(Press::Start); }).child(i18n::tr("Start"))),
            Step::Name => Anchor::Coach.mark(rect().width(Size::fill()).spacing(12.)
                .child(title("Name this device"))
                .child(text("Your other devices will list it by this name, so pick one you will recognise."))
                .child(field::device_name(name).width(Size::fill()))
                .child({ let submit = submit.clone(); Button::new().filled().enabled(!busy()).on_press(move |_| submit.call(false)).child(i18n::tr("Show the tutorial")) })
                .child({ let submit = submit.clone(); Button::new().enabled(!busy()).on_press(move |_| submit.call(true)).child(i18n::tr("Skip")) })),
            Step::SamplePicker => Anchor::Coach.mark(rect().width(Size::fill()).spacing(12.)
                .child(title("Choose the example file"))
                .child(Button::new().filled().on_press(move |_| { control.press(Press::Sample); })
                    .child(rect().horizontal().cross_align(Alignment::center()).spacing(10.)
                        .child(SvgViewer::new(include_bytes!("../../assets/vacation.svg")).width(Size::px(42.)).height(Size::px(42.)))
                        .child(sandbox::FILE)))),
            // Done, the last of them.
            _ => rect().spacing(14.).cross_align(Alignment::center())
                .child(title("You’re all set.").text_align(TextAlign::Center))
                .child(text("You can show the tutorial again in Settings › About.").text_align(TextAlign::Center))
                .maybe_child(self.system_back.then(|| text("Swipe inward from the edge to go back one step, here and in Settings. You can try it now.").text_align(TextAlign::Center)))
                .child(Button::new().filled().enabled(!busy()).on_press(move |_| submit.call(true)).child(i18n::tr("Done"))),
        });
        let modal = scene.map(|scene| {
            rect()
                .layer(Layer::OverlayLevel(3))
                .position(Position::new_absolute().top(0.).left(0.))
                .expanded()
                .center()
                .background(Color::BLACK.with_a(135))
                .on_press(|_| {})
                .child(
                    rect()
                        .width(Size::px(width))
                        .padding(16.)
                        .corner_radius(16.)
                        .background(palette.surface)
                        .child(scene),
                )
        });
        let scan = (step == Step::ScanCode).then(|| {
            let code = control
                .sandbox
                .read()
                .as_ref()
                .and_then(|s| s.invitation.clone())
                .unwrap_or_default();
            let foot = foot
                + if self.form == view::Form::Compact {
                    72.
                } else {
                    12.
                };
            rect()
                .layer(Layer::OverlayLevel(3))
                .position(
                    Position::new_absolute()
                        .left(self.safe.left + 12.)
                        .bottom(foot),
                )
                .width(Size::px(width.min(360.)))
                .padding(14.)
                .corner_radius(16.)
                .background(palette.surface)
                .interactive(false)
                .child(scenes::ScanScene {
                    palette,
                    reduced,
                    width,
                    height: self.room.1 * 0.4,
                    code,
                })
        });
        let pair = state
            .data
            .round
            .as_ref()
            .filter(|_| step == Step::PairNumber)
            .map(|round| {
                rect()
                    .key((generation, round.attempt))
                    .child(scenes::PairScene {
                        palette,
                        reduced,
                        name: i18n::tr(sim::NEWCOMER).to_owned(),
                        numbers: round.theirs,
                        chose: round.chose,
                        width,
                        wrong: round.wrong,
                    })
                    .into_element()
            });
        let note = if step == Step::Offer && state.data.declined {
            format!(
                "{}\n{}",
                flow::note(step, &state.data, i18n::language()).unwrap_or_default(),
                i18n::tr("In practice the offer stays, so that you can try Accept.")
            )
        } else {
            flow::note(step, &state.data, i18n::language()).unwrap_or_default()
        };
        let spot = target(step, sandbox::pair_request(&state));
        rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::percent(100.))
            .height(Size::percent(100.))
            .maybe_child(modal)
            .maybe_child(scan)
            .maybe_child(spot.map(|anchor| Shade {
                spotlight: self.spotlight,
                anchor,
                step,
                palette,
                reduced,
                head: self.safe.top + self.dock.clearance().0,
                foot,
                note,
                scene: pair,
                press: press(step),
            }))
            .child(bar)
            .maybe_child(
                (step == Step::Done && self.system_back).then_some(back_hint::Gesture {
                    palette,
                    reduced_motion: reduced,
                }),
            )
    }
}
