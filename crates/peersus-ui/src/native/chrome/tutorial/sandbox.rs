//! The practice fixture supplies the same Snapshot and Command contract as the owner. None of
//! these sample ids, paths, or extension views is admitted by a real owner.
use std::{path::Path, sync::Arc, time::Instant};

use peersus_api::{
    contributions::{Page, Placement, Surface},
    elements::{Colour, Length, Node, Shape, Style, Tone},
    manifest::{Execution, Manifest},
};
use peersus_app::runtime::{Client, LocalCommands, Reply};
use peersus_core::{
    Settings,
    model::{
        Command, FileDestination, FilesCode, PageView, PairingPrompt, Peer, PeerId, PluginInfo,
        PluginStatus, Snapshot, Standing, Transfer, TransferState,
    },
    plugins::PluginId,
};
use peersus_net::invitation::Invitation;
use tokio::sync::watch;

use super::{
    Step, Tour,
    flow::{FIREWORKS_CHOICE, Press},
    sim, unix_now,
};
use crate::{
    i18n::{self, Language},
    link::Link,
    view::CircleAct,
};

pub(super) const FILE: &str = "vacation.svg";
pub(super) const QR_TRANSFER: &str = "practice-code-file";
pub(super) const SENT: &str = "practice-sent-file";
pub(super) const INCOMING: &str = "practice-incoming-file";
pub(super) const ONGOING: &str = "practice-ongoing-file";
const FAILED: &str = "practice-failed-file";
const CODE_GENERATION: u64 = 1;
const EXTENSIONS: [(&str, &str, &str); 3] = [
    ("practice-chat", "Chat", "chat"),
    ("practice-location", "Location", "location"),
    ("practice-tutorial", "Tutorial", "plugins"),
];
const PAGE: &str = "example";
const SELECTED: &str = "This practice uses only the example files.";

/// The sample invitation goes through the real QR encoder. It has a public test-vector key,
/// no routes or admitted bearer, and is already expired, so a real scanner cannot join it.
fn sample_invitation() -> Option<String> {
    serde_json::from_value::<Invitation>(serde_json::json!({
        "address": {
            "id": "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "addrs": [],
        },
        "capability": vec![0_u8; 32],
        "expires_at": 1,
    }))
    .ok()?
    .encode()
    .ok()
}

pub(super) struct Sandbox {
    pub(super) link: Link,
    snapshots: watch::Sender<Arc<Snapshot>>,
    base: Snapshot,
    pub(super) language: Language,
    pub(super) invitation: Option<String>,
}

impl Sandbox {
    pub(super) fn new(owner: &Link, language: Language) -> (Self, LocalCommands) {
        let base = fixture(&owner.client().snapshot().settings, language);
        let (snapshots, receiver) = watch::channel(Arc::new(base.clone()));
        let (client, commands) = Client::local(receiver);
        let (link, invitation) = (owner.over_local(client, SELECTED), sample_invitation());
        (
            Self {
                link,
                snapshots,
                base,
                language,
                invitation,
            },
            commands,
        )
    }

    pub(super) fn choice(&self, index: usize) -> Option<(PluginId, String)> {
        Some((self.base.plugins.get(index)?.id.clone(), PAGE.to_owned()))
    }

    pub(super) fn extension(&self, id: &PluginId, page: &str) -> Option<usize> {
        (page == PAGE)
            .then(|| self.base.plugins.iter().position(|sample| sample.id == *id))
            .flatten()
    }

    pub(super) fn peer_index(&self, id: &str) -> Option<usize> {
        self.base.peers.iter().position(|sample| sample.id.0 == id)
    }

    pub(super) fn peer_id(&self, index: usize) -> Option<String> {
        self.base.peers.get(index).map(|peer| peer.id.0.clone())
    }

    /// Only the expected step and sample ids can produce effects or a success reply. In
    /// particular a Code/Send producer may never smuggle one of the user's files into the fixture.
    pub(super) fn command(
        &self,
        step: Step,
        tour: &Tour,
        command: Command,
    ) -> Option<(Result<Reply, &'static str>, Option<Press>)> {
        let applied = |press| Some((Ok(Reply::Applied), Some(press)));
        match (step, command) {
            (Step::MakeCode, Command::BeginFilesInvitation { count: 1 }) => {
                let code = self
                    .invitation
                    .clone()
                    .ok_or("The example code could not be made");
                Some((
                    code.map(|code| Reply::FilesInvitation {
                        code,
                        generation: CODE_GENERATION,
                        expires_at: unix_now() + crate::view::CODE_LIFE_SECONDS,
                    }),
                    Some(Press::Circle(CircleAct::MakeCode)),
                ))
            }
            (
                Step::ShowCode | Step::ScanCode,
                Command::QueueFiles {
                    destination:
                        FileDestination::Invitation {
                            generation: CODE_GENERATION,
                        },
                    paths,
                },
            ) if paths == [Path::new(FILE)] => Some((Ok(Reply::Transfers(Vec::new())), None)),
            (
                Step::ShowCode | Step::ScanCode,
                Command::FinishFilesInvitation {
                    generation: CODE_GENERATION,
                    refused: 0,
                },
            ) => Some((Ok(Reply::Applied), None)),
            (
                Step::HoldCircle,
                Command::QueueFiles {
                    destination: FileDestination::Peer { peer },
                    paths,
                },
            ) if paths == [Path::new(FILE)] && self.peer_index(&peer.0) == tour.data.peer => {
                Some((
                    Ok(Reply::Transfers(vec![SENT.to_owned()])),
                    Some(Press::Circle(CircleAct::Send)),
                ))
            }
            (Step::Offer, Command::AcceptTransfer { transfer, .. }) if transfer == INCOMING => {
                applied(Press::Accept)
            }
            (Step::Offer, Command::CancelTransfer { transfer }) if transfer == INCOMING => {
                applied(Press::Decline)
            }
            (Step::AddPeer, Command::CreateInvitation {}) => Some((
                self.invitation
                    .clone()
                    .map(Reply::Invitation)
                    .ok_or("The example code could not be made"),
                Some(Press::AddPeer),
            )),
            (Step::PairNumber, Command::ChoosePairing { request, number })
                if pair_request(tour).as_deref() == Some(request.as_str()) =>
            {
                applied(Press::Number(number))
            }
            (Step::PairNumber, Command::RejectPairing { request })
                if pair_request(tour).as_deref() == Some(request.as_str()) =>
            {
                applied(Press::Refuse)
            }
            (Step::Transfers, Command::CancelTransfer { transfer }) if transfer == ONGOING => {
                applied(Press::CancelTransfer)
            }
            (_, Command::QueueFiles { .. }) => Some((Err(SELECTED), None)),
            _ => None,
        }
    }

    pub(super) fn publish(&self, step: Step, tour: &Tour) -> Arc<Snapshot> {
        let next = Arc::new(self.snapshot(step, tour));
        self.snapshots.send_replace(next.clone());
        next
    }

    fn snapshot(&self, step: Step, tour: &Tour) -> Snapshot {
        let mut next = self.base.clone();
        let data = &tour.data;
        let reduced = next.settings.reduced_motion;
        let now = unix_now();
        let peer = &next.peers[data.peer.unwrap_or(0)];
        let elapsed = tour.entered.elapsed();
        let since = tour.entered_unix;
        let run = |run: sim::Run, done: Option<Instant>| {
            let moment = run.at(if done.is_some() || reduced {
                1.
            } else {
                elapsed.as_secs_f32() * 1_000. / run.millis as f32
            });
            let state = if done.is_some() {
                TransferState::Complete
            } else {
                TransferState::Running
            };
            let start = done.map_or(since, |at| {
                now.saturating_sub(at.elapsed().as_secs() + run.millis / 1_000)
            });
            (start, state, moment.done)
        };
        let mut transfers = Vec::new();
        if matches!(step, Step::ShowCode | Step::ScanCode) || data.qr_sent_at.is_some() {
            next.files_code = Some(FilesCode {
                generation: CODE_GENERATION,
                live: matches!(step, Step::ShowCode | Step::ScanCode),
                pending: false,
            });
        }
        if let Some(sent) = data.qr_sent_at {
            let peer = sample_peer("practice-scanner", "Other phone", self.language);
            transfers.push(Transfer {
                code: Some(CODE_GENERATION),
                ..transfer(
                    QR_TRANSFER,
                    FILE,
                    sim::SAMPLE_BYTES,
                    &peer,
                    now.saturating_sub(sent.elapsed().as_secs()),
                    TransferState::Complete,
                    sim::SAMPLE_BYTES,
                )
            });
        }
        if step == Step::Sending || data.sent_at.is_some() {
            let (start, state, bytes) = run(
                sim::Run::whole(sim::SAMPLE_BYTES, sim::SEND_MS),
                data.sent_at,
            );
            transfers.push(transfer(
                SENT,
                FILE,
                sim::SAMPLE_BYTES,
                peer,
                start,
                state,
                bytes,
            ));
        }
        if step == Step::Offer {
            transfers.push(Transfer {
                incoming: true,
                expires_at: Some(since + 120),
                ..transfer(
                    INCOMING,
                    sim::INCOMING_NAME,
                    sim::INCOMING_BYTES,
                    peer,
                    since,
                    TransferState::Offered,
                    0,
                )
            });
        } else if step == Step::Receiving || data.received_at.is_some() {
            let (start, state, bytes) = run(
                sim::Run::whole(sim::INCOMING_BYTES, sim::RECEIVE_MS),
                data.received_at,
            );
            transfers.push(Transfer {
                incoming: true,
                ..transfer(
                    INCOMING,
                    sim::INCOMING_NAME,
                    sim::INCOMING_BYTES,
                    peer,
                    start,
                    state,
                    bytes,
                )
            });
        }
        if step >= Step::Transfers {
            let (percent, state) = if data.cancelled {
                (data.cancelled_percent, TransferState::Cancelled)
            } else {
                (ongoing(tour, reduced).percent, TransferState::Running)
            };
            transfers.push(transfer(
                ONGOING,
                sim::ONGOING_NAME,
                sim::ONGOING_BYTES,
                peer,
                since.saturating_sub(28),
                state,
                sim::ONGOING_BYTES * u64::from(percent) / 100,
            ));
            transfers.push(transfer(
                FAILED,
                sim::FAILED_NAME,
                sim::FAILED_BYTES,
                &next.peers[1],
                now.saturating_sub(7_320),
                TransferState::Failed {
                    reason: sim::FAILED_REASON.to_owned(),
                },
                sim::FAILED_BYTES * 62 / 100,
            ));
        }
        next.transfers = transfers;
        if data.paired {
            next.peers
                .push(sample_peer("practice-tablet", sim::NEWCOMER, self.language));
        }
        if step == Step::PairNumber
            && let Some(round) = &data.round
        {
            next.pairing.push(PairingPrompt {
                id: request(tour.generation, round.attempt),
                name: i18n::translate(self.language, sim::NEWCOMER).to_owned(),
                options: round.ours,
                selected: false,
                remaining_seconds: 60,
            });
        }
        if step >= Step::Switcher {
            next.page_views = extension_views(
                &next.plugins,
                self.language,
                &data.peer_name(self.language),
                if step == Step::Fireworks && !reduced {
                    (elapsed.as_secs_f32() / 1.7).min(1.)
                } else {
                    1.
                },
            );
        }
        next
    }
}

pub(super) fn ongoing(tour: &Tour, reduced: bool) -> sim::Moment {
    sim::Run {
        bytes: sim::ONGOING_BYTES,
        from: sim::ONGOING_FROM,
        to: sim::ONGOING_TO,
        millis: sim::ONGOING_MS,
    }
    .at(if reduced {
        1.
    } else {
        tour.entered.elapsed().as_secs_f32() * 1_000. / sim::ONGOING_MS as f32
    })
}

fn request(generation: u64, attempt: u8) -> String {
    format!("practice-pair-{generation}-{attempt}")
}

pub(super) fn pair_request(tour: &Tour) -> Option<String> {
    tour.data
        .round
        .as_ref()
        .map(|round| request(tour.generation, round.attempt))
}

fn sample_peer(id: &str, name: &str, language: Language) -> Peer {
    Peer {
        id: PeerId(id.to_owned()),
        name: i18n::translate(language, name).to_owned(),
        paired_at: 1,
        last_seen: None,
        online: true,
        sleeping: false,
        statuses: Vec::new(),
        grants: Default::default(),
        plugin_values: Default::default(),
    }
}

fn transfer(
    id: &str,
    name: &str,
    bytes: u64,
    peer: &Peer,
    started_at: u64,
    state: TransferState,
    completed_bytes: u64,
) -> Transfer {
    Transfer {
        id: id.to_owned(),
        name: name.to_owned(),
        bytes,
        peer: peer.id.clone(),
        peer_name: Some(peer.name.clone()),
        started_at,
        state,
        completed_bytes,
        item: Default::default(),
        folders: Vec::new(),
        incoming: false,
        code: None,
        expires_at: None,
        saved_as: None,
        placed_at: None,
    }
}

fn fixture(settings: &Settings, language: Language) -> Snapshot {
    Snapshot {
        settings: Settings {
            desktop_bar_position: settings.desktop_bar_position,
            reduced_motion: settings.reduced_motion,
            // Practise the default hold gesture and grouped navigation, not a change to
            // the owner's preferences. Everything else uses sandbox defaults.
            ..Settings::default()
        },
        peers: ["practice-ana", "practice-laptop", "practice-mihai"]
            .into_iter()
            .zip(sim::SAVED)
            .map(|(id, name)| sample_peer(id, name, language))
            .collect(),
        plugins: EXTENSIONS
            .into_iter()
            .filter_map(|(id, title, icon)| sample_extension(id, title, icon, language))
            .collect(),
        grants: Default::default(),
        staged: Vec::new(),
        store: Default::default(),
        update: Default::default(),
        actions: Vec::new(),
        transfers: Vec::new(),
        staged_text: None,
        pairing: Vec::new(),
        extension_prompts: Vec::new(),
        notifications: Vec::new(),
        kept: Vec::new(),
        opened: None,
        errors: Vec::new(),
        errors_said: 0,
        profile_picture: None,
        peer_pictures: Default::default(),
        displays: Vec::new(),
        peer_displays: Default::default(),
        files_code: None,
        link_tests: Default::default(),
        typed_addresses: Default::default(),
        listening_port: None,
        relay: None,
        relay_probes: Default::default(),
        page_views: Vec::new(),
        kept_layers: Vec::new(),
        shown_views: Vec::new(),
        nearby: Default::default(),
        languages: Default::default(),
        themes: Default::default(),
        diagnostics: Default::default(),
    }
}

fn sample_extension(id: &str, title: &str, icon: &str, language: Language) -> Option<PluginInfo> {
    let mut manifest = Manifest::new(Execution::Process);
    manifest.contributions.pages.push(Page {
        id: PAGE.to_owned(),
        label: i18n::translate(language, title).to_owned(),
        icon: Some(icon.to_owned()),
        placement: Placement::Primary,
        surface: Some(Surface::Elements),
        source: None,
        needs_device: false,
        capability: None,
        platforms: Vec::new(),
    });
    Some(PluginInfo {
        id: PluginId::new(id).ok()?,
        manifest,
        standing: Standing::Ready,
        status: PluginStatus::Running,
        started_in_ms: None,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: true,
        from_store: false,
    })
}

fn extension_views(
    plugins: &[PluginInfo],
    language: Language,
    peer: &str,
    phase: f32,
) -> Vec<PageView> {
    let text = |text, tone| Node::Text {
        text,
        tone,
        lines: None,
        size: None,
        overflow: Default::default(),
    };
    let tr = |words| i18n::translate(language, words).to_owned();
    plugins
        .iter()
        .enumerate()
        .map(|(index, plugin)| {
            let title = text(
                plugin.manifest.contributions.pages[0].label.clone(),
                Tone::Title,
            );
            let children = match index {
                FIREWORKS_CHOICE => vec![
                    title,
                    text(
                        tr("Practice fireworks. No extension was installed."),
                        Tone::Body,
                    ),
                    fireworks(phase),
                ],
                1 => vec![
                    title,
                    text(
                        tr("A map of devices that allowed location sharing."),
                        Tone::Body,
                    ),
                    Node::Icon {
                        name: "location".to_owned(),
                        size: 52,
                    },
                ],
                _ => vec![
                    title,
                    text(tr("Conversations with your devices"), Tone::Body),
                    text(
                        i18n::format(
                            language,
                            "{name}: I sent you the photos.",
                            &[("name", peer)],
                        ),
                        Tone::Muted,
                    ),
                ],
            };
            PageView {
                plugin: plugin.id.clone(),
                page: PAGE.to_owned(),
                view: Node::Box {
                    id: None,
                    observe: Vec::new(),
                    style: Style {
                        width: Length::Percent(10_000),
                        padding: 14,
                        gap: 12,
                        radius: [14; 4],
                        background: Colour::Surface,
                        ..Default::default()
                    },
                    children,
                },
            }
        })
        .collect()
}

/// This is the sample contribution's scene, expressed in public element data. The application
/// uses the same generic drawing element it uses for any extension; there is no special renderer.
fn fireworks(phase: f32) -> Node {
    let mut shapes = Vec::new();
    for (index, (x, y, colour)) in [
        (53., 85., Colour::Accent),
        (125., 55., Colour::Success),
        (219., 92., Colour::Danger),
    ]
    .into_iter()
    .enumerate()
    {
        let t = ((phase - index as f32 * 0.14) / 0.62).clamp(0., 1.);
        if t == 0. {
            continue;
        }
        let mut path = String::new();
        for ray in 0..15 {
            use std::fmt::Write as _;
            let (dy, dx) = (ray as f32 * std::f32::consts::TAU / 15. + index as f32).sin_cos();
            let outer = 8. + t * if ray % 2 == 0 { 44. } else { 35. };
            let inner = outer - 5.;
            let _ = write!(
                path,
                "M {:.1} {:.1} L {:.1} {:.1} ",
                x + dx * inner,
                y + dy * inner,
                x + dx * outer,
                y + dy * outer
            );
        }
        shapes.push(Shape {
            path,
            stroke: colour,
            line: 18,
            fill: Colour::Transparent,
            opacity: None,
            round: true,
        });
    }
    Node::Drawing {
        width: 272,
        height: 150,
        layers: Vec::new(),
        shapes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_is_a_real_encodable_invitation_but_it_cannot_be_joined() {
        let invitation = sample_invitation().unwrap();
        let compact = Invitation::compact_for_qr(&invitation).unwrap();
        assert_eq!(
            crate::qr::invitation_to_join(&compact),
            Some(invitation.clone())
        );
        assert!(matches!(
            Invitation::decode(&invitation, unix_now()),
            Err(peersus_net::invitation::Error::Expired)
        ));
        assert!(crate::qr::raster(&compact).is_some());
    }

    #[tokio::test]
    async fn local_client_refuses_unhandled_requests_and_publishes_to_all_observers() {
        let base = fixture(&Settings::default(), Language::ENGLISH);
        let (snapshots, receiver) = watch::channel(Arc::new(base.clone()));
        let (client, mut commands) = Client::local(receiver);
        let mut observed = client.subscribe();
        let run = tokio::spawn(async move {
            while commands
                .answer_next(|command| match command {
                    Command::ForgetPeer { peer } => {
                        snapshots.send_modify(|current| {
                            Arc::make_mut(current)
                                .peers
                                .retain(|entry| entry.id != peer)
                        });
                        Some(Ok(Reply::Applied))
                    }
                    _ => None,
                })
                .await
            {}
        });
        let peer = base.peers[0].id.clone();
        assert!(matches!(
            client.command(Command::ClearHistory {}).await,
            Err("Not available in this local session")
        ));
        assert_eq!(*client.snapshot(), base);
        assert!(!observed.has_changed().unwrap());
        assert!(matches!(
            client
                .command(Command::ForgetPeer { peer: peer.clone() })
                .await,
            Ok(Reply::Applied)
        ));
        observed.changed().await.unwrap();
        assert_eq!(*observed.borrow(), client.snapshot());
        assert!(client.snapshot().peers.iter().all(|entry| entry.id != peer));
        drop(client);
        run.await.unwrap();
    }
}
