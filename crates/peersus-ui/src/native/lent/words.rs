//! What stands in the place of a view while there is nothing to see of it: why, and what the person can do about it.
use super::Meet;
use crate::i18n::{self, Language};
use crate::native::{
    Action,
    flow::{BUTTON, Flow},
    shell::Frame,
};
use peersus_api::views::Show;
use std::path::PathBuf;
use xen::Rect;
use xen_lend::{Ended, Meeting, Shut, Standing, Topic, View, wire::Reason};

/// How wide the words are at most.
const WORDS: f32 = 440.;

/// What a button does, as it was painted: a press never answers something else than what was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Offer {
    Ask,
    Pair,
    Stop,
    /// Whether the other application shows these digits.
    Same(String, bool),
    /// The other application runs this program from now on.
    Accept(Option<PathBuf>),
    /// One of two leaves its half of the place to the other.
    Close,
}

/// What stands in a view's place while there is nothing to see of it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Words {
    pub(super) says: Vec<String>,
    /// The digits both applications show.
    pub(super) digits: Option<String>,
    /// Whether the extension's own words about the other application belong here.
    pub(super) help: bool,
    /// Each with what it says.
    pub(super) offers: Vec<(&'static str, Offer)>,
}

/// A program somebody else named, so that nothing in the name hides.
fn shown(program: &std::path::Path) -> String {
    Topic::Folder(program.to_owned()).to_string()
}

/// While two applications are being paired.
pub(super) fn meets(language: Language, name: &str, meet: &Meet) -> Words {
    let say = |english, more: &[(&str, &str)]| {
        let mut all = vec![("name", name)];
        all.extend(more);
        i18n::format(language, english, &all)
    };
    match meet.pairing.meeting() {
        Meeting::Meets(stranger) => {
            let called = stranger.says.name.as_str();
            let digits = stranger.digits.to_string();
            let say = |english, more: &[(&str, &str)]| {
                let mut all = vec![("name", called)];
                all.extend(more);
                i18n::format(language, english, &all)
            };
            if meet.agreed {
                return Words {
                    says: vec![say("Now say yes in {name} too.", &[])],
                    digits: Some(digits),
                    offers: vec![("Stop", Offer::Stop)],
                    ..Words::default()
                };
            }
            let runs = stranger.program.as_deref().map_or_else(
                || say("The system does not say which program it is.", &[]),
                |program| say("It runs {program}", &[("program", &shown(program))]),
            );
            let mut says = vec![
                say("Say yes only if {name} shows this number now.", &[]),
                runs,
            ];
            if let Some(friend) = &stranger.replaces {
                let friend = [("friend", friend.name.as_str())];
                says.push(say(
                    "It takes the place of {friend}, which is paired now.",
                    &friend,
                ));
            }
            Words {
                says,
                offers: vec![
                    ("No", Offer::Same(digits.clone(), false)),
                    ("Yes, the same", Offer::Same(digits.clone(), true)),
                ],
                digits: Some(digits),
                ..Words::default()
            }
        }
        Meeting::Unpaired(why) => {
            let closed = matches!(why, Ended::NotThere | Ended::TurnedAway);
            Words {
                says: vec![if closed {
                    say("{name} was not opened for pairing.", &[])
                } else {
                    say("{name} and Peersus were not paired.", &[])
                }],
                help: closed,
                offers: vec![("Pair", Offer::Pair)],
                ..Words::default()
            }
        }
        // The one that is paired by now is asked with the next frame.
        Meeting::Calls | Meeting::Paired(_) => Words {
            says: vec![say(
                "Open {name} and let it pair an application. Both show the same number then.",
                &[],
            )],
            help: true,
            offers: vec![("Stop", Offer::Stop)],
            ..Words::default()
        },
    }
}

/// While it is lent or about to be, and there is nothing to see of it.
pub(super) fn waits(language: Language, name: &str, view: &View<Action>) -> Option<Words> {
    let english = match view.standing() {
        Standing::Calls => "Calling {name}…",
        Standing::Asks => {
            "{name} asks whether it may be shown here. Answer in its window, which can be behind this one."
        }
        Standing::Covered => "{name} covers it for now.",
        _ => return None,
    };
    Some(Words {
        says: vec![i18n::format(language, english, &[("name", name)])],
        ..Words::default()
    })
}

/// Once it is not shown, and will not be unless it is asked for again.
pub(super) fn over(language: Language, name: &str, show: &Show, why: &Ended) -> Words {
    let ask = ("Ask again", Offer::Ask);
    let pair = ("Pair", Offer::Pair);
    let (english, help, offers) = match why {
        Ended::NotPaired => (
            "This page shows a part of {name}. Pair the two applications once; then {name} asks you before it shows anything.",
            true,
            vec![pair],
        ),
        Ended::NotThere => (
            "{name} does not answer. It is closed, or does not let other applications show it yet.",
            true,
            vec![ask],
        ),
        Ended::TurnedAway => (
            "{name} turned Peersus away. If it no longer knows Peersus, pair the two again.",
            true,
            vec![ask, pair],
        ),
        Ended::Stranger => (
            "Something else answers in the place of {name}. Pair the two again only if you know why.",
            false,
            vec![ask, pair],
        ),
        Ended::Moved(Some(_)) => (
            "{name} now runs {program}, which is not what you paired. An update can be the reason.",
            false,
            vec![],
        ),
        Ended::Moved(None) => (
            "The system no longer says which program {name} is.",
            false,
            vec![],
        ),
        Ended::Refused => ("You said no in {name}.", false, vec![ask]),
        Ended::Unknown => (
            "{name} shows nothing called {view} to other applications.",
            true,
            vec![ask],
        ),
        Ended::Over(Reason::Done | Reason::Gone) => {
            ("It has ended.", false, vec![("Open again", Offer::Ask)])
        }
        Ended::Over(Reason::Quit) => (
            "{name} was closed, or no longer lets other applications show it.",
            true,
            vec![ask],
        ),
        Ended::Over(Reason::Withdrawn) => ("{name} took it back.", false, vec![ask]),
        Ended::Over(Reason::Version) => (
            "{name} and Peersus do not understand each other. One of them needs an update.",
            false,
            vec![ask],
        ),
        Ended::Shut(Shut::NotHere) => (
            "Applications cannot show a part of each other on this system yet.",
            false,
            vec![],
        ),
        Ended::Shut(_) => ("{name} cannot be reached: {reason}", false, vec![ask]),
        _ => ("{name} stopped answering.", false, vec![ask]),
    };
    let (mut program, mut reason, mut offers) = (String::new(), String::new(), offers);
    if let Ended::Moved(moved) = why {
        program = moved.as_deref().map(shown).unwrap_or_default();
        offers.push(("It is the same", Offer::Accept(moved.clone())));
    }
    if let Ended::Shut(shut) = why {
        reason = shut.to_string();
    }
    let all = [
        ("name", name),
        ("view", show.view.as_str()),
        ("program", program.as_str()),
        ("reason", reason.as_str()),
    ];
    Words {
        says: vec![i18n::format(language, english, &all)],
        help,
        offers,
        ..Words::default()
    }
}

/// The words in a view's place, with what the extension says of the other application under them. They begin where a text does
/// and not in the middle: the other application asks in a window of its own, which the desktop puts there, and the person has to
/// see the number in both and what to press.
pub(super) fn talk(
    frame: &mut Frame<'_>,
    body: Rect,
    words: &Words,
    help: &str,
    buttons: &[(&'static str, Action)],
) {
    let p = frame.palette;
    let from = (body.w / 16.).min(28.);
    let flow = &mut Flow {
        x: body.x + from,
        w: (body.w - 2. * from).min(WORDS),
        y: body.y + from,
        draw: true,
    };
    frame.clipped(body, |frame| {
        for (at, line) in words.says.iter().enumerate() {
            let colour = if at == 0 { p.text } else { p.muted };
            frame.words(flow, line, 15., colour, false);
            flow.gap(8.);
            if let Some(digits) = words.digits.as_ref().filter(|_| at == 0) {
                frame.words(flow, digits, 34., p.text, true);
                flow.gap(8.);
            }
        }
        if words.help && !help.is_empty() {
            frame.words(flow, help, 13., p.muted, false);
            flow.gap(8.);
        }
        let mut row = Rect::default();
        let mut x = f32::INFINITY;
        for (says, act) in buttons {
            let says = frame.tr(says);
            let wide = frame.button_width(says).min(flow.w);
            if x + wide > flow.w {
                flow.gap(8.);
                (row, x) = (flow.take(BUTTON), 0.);
            }
            frame.button(row.at(x, 0., wide, BUTTON), says, *act, true);
            x += wide + 8.;
        }
    });
}
