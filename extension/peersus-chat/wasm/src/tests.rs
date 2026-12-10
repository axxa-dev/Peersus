/// Writes the pages Chat itself renders (a conversation with voice messages and a thread, a recording under way, a stopped
/// recording) as JSON into `$CHAT_PAGE_DUMP`, for the application's headless window to draw (`peersus-ui`'s
/// `draws_extension_pages_from_files`). Run by hand: `CHAT_PAGE_DUMP=dir cargo test dump_pages -- --ignored`.
#[test]
#[ignore]
fn dump_pages() {
    use crate::ui::{Context, Draft, Features, Media, Page, Thumbs, VOICE_NAME};
    use peersus_api::{
        audio::Levels,
        elements::Event,
        extension_data::{Sealed, WallTime},
    };
    use std::collections::BTreeMap;
    let Some(dir) = std::env::var_os("CHAT_PAGE_DUMP") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (token(1), token(2));
    let (mut left, mut right) = (Engine::default(), Engine::default());
    left.set_route(b.clone(), Route::Ready);
    right.set_route(a.clone(), Route::Ready);
    let wall = Some(WallTime {
        unix_minute: 29_000_000,
        utc_offset_minutes: 120,
    });
    (left.wall, right.wall) = (wall, wall);
    let voice = |seconds: u32, wave: &str| Body {
        kind: "audio".into(),
        text: None,
        attachments: vec![Attachment {
            name: VOICE_NAME.into(),
            media_type: "audio/wav".into(),
            bytes: 44 + 32_000 * seconds,
            sha256: token(u64::from(seconds) + 40),
            wave: Some(wave.into()),
        }],
        reply: None,
        sent: None,
    };
    let mut n = 0;
    let mut from_right = |right: &mut Engine, left: &mut Engine, body: Body| {
        n += 1;
        right
            .queue(RoomKey::Direct(a.clone()), token(4), body, None)
            .ok();
        send(right, left, &a, &b, n * 60_000, Policy::default());
    };
    from_right(&mut right, &mut left, body("Protocol Omega is in effect!"));
    let root = right.data.rows.values().next().unwrap().target();
    from_right(
        &mut right,
        &mut left,
        Body {
            reply: Some(root.clone()),
            ..body("What is that again?")
        },
    );
    from_right(&mut right, &mut left, body("voice from them"));
    left.queue(
        RoomKey::Direct(b.clone()),
        token(3),
        body("We'll discuss at the mission brief."),
        None,
    )
    .unwrap();
    // One shorter than its own time: the bubble is then as wide as the time under it.
    left.queue(RoomKey::Direct(b.clone()), token(3), body("test"), None)
        .unwrap();
    left.queue(
        RoomKey::Direct(b.clone()),
        token(3),
        voice(12, "00135789abcdeedcba98765432123456789aa000"),
        Some("asset/mine".into()),
    )
    .unwrap();
    // The message from them is a voice message as this device holds it.
    for row in left.data.rows.values_mut() {
        if row.body.as_ref().and_then(|b| b.text.as_deref()) == Some("voice from them") {
            row.body = Some(voice(5, "0000002479bcdeb97a8cfedb9752000000000000"));
            row.asset = Some("asset/theirs".into());
        }
    }
    // The other device by a name, as a paired one is shown: these pictures are also the store's.
    let directory = BTreeMap::from([(
        b.clone(),
        crate::ui::Peer {
            alias: "phone-alias".into(),
            name: "Ana's phone".into(),
            route: Route::Ready,
            sleeping: false,
            policy: Policy::default(),
            can_reply: true,
        },
    )]);
    let thumbs = Thumbs::default();
    let context = Context {
        engine: &left,
        directory: &directory,
        locale: Default::default(),
        features: Features {
            visibility: true,
            press: true,
            listen: true,
            record: true,
            ..Features::default()
        },
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    };
    let room = RoomKey::Direct(b.clone());
    for (name, width) in [("phone", 335_000), ("narrow", 412_000), ("wide", 1_100_000)] {
        let page = |state: &str| -> Page {
            let mut page = Page::default();
            let _ = page.event(
                context,
                Event::Size {
                    id: "width".into(),
                    x: 0,
                    y: 0,
                    width,
                    height: 900_000,
                },
            );
            page.open(room.clone());
            match state {
                "recording" => {
                    page.recording = Some((room.clone(), 0));
                    page.live = Some(Levels {
                        elapsed_ms: 3_400,
                        levels: (0..34).map(|i| ((i * 37) % 255) as u8).collect(),
                        bands: (0..32u32).map(|i| (40 + (i * 53) % 200) as u8).collect(),
                    });
                }
                "stopped" => {
                    page.draft = Some(Draft {
                        selected: Media::Audio,
                        media_type: Some("audio/wav"),
                        name: VOICE_NAME.into(),
                        stage: Sealed {
                            stage: 1,
                            bytes: 44 + 32_000 * 3,
                            sha256: token(9),
                        },
                        expires: u64::MAX,
                        wave: Some("000000000024689bdfffdb97653468abcb975300".into()),
                    });
                }
                _ => {}
            }
            page
        };
        for state in ["conversation", "recording", "stopped"] {
            let value = page(state).render(context, true);
            std::fs::write(
                dir.join(format!("chat-{state}-{name}.json")),
                serde_json::to_vec(&value).unwrap(),
            )
            .unwrap();
        }
    }
    // The list and the pins: other conversations beside this one, two of them pinned, and two messages pinned in it.
    let mut pinned = Engine::new(left.data.clone());
    pinned.wall = wall;
    let others = [
        (token(5), "Mihai's laptop", "See you at eight."),
        (
            token(6),
            "Studio desktop",
            "The files are on the shared drive.",
        ),
        (token(7), "Ioana's tablet", "Thanks!"),
    ];
    let mut directory = BTreeMap::new();
    for (peer, name, said) in [(b.clone(), "Ana's phone", "")].into_iter().chain(others) {
        if !said.is_empty() {
            pinned
                .queue(RoomKey::Direct(peer.clone()), token(3), body(said), None)
                .unwrap();
        }
        directory.insert(
            peer,
            crate::ui::Peer {
                alias: format!("alias-{name}"),
                name: name.into(),
                route: Route::Ready,
                sleeping: false,
                policy: Policy::default(),
                can_reply: true,
            },
        );
    }
    pinned.pin_room(&room, true).unwrap();
    pinned.pin_room(&RoomKey::Direct(token(6)), true).unwrap();
    let said: Vec<String> = pinned
        .data
        .rows
        .values()
        .filter(|row| row.room == room && row.body.as_ref().is_some_and(|b| b.text.is_some()))
        .map(Row::storage_key)
        .collect();
    for key in said.iter().take(2) {
        pinned.pin_row(&room, key, true).unwrap();
    }
    for (name, width) in [("phone", 335_000), ("wide", 1_100_000)] {
        for (low, bottom) in [("", false), ("low", true)] {
            let context = Context {
                engine: &pinned,
                directory: &directory,
                features: Features {
                    bottom,
                    ..context.features
                },
                ..context
            };
            let mut page = Page::default();
            let _ = page.event(
                context,
                Event::Size {
                    id: "width".into(),
                    x: 0,
                    y: 0,
                    width,
                    height: 900_000,
                },
            );
            let write = |state: &str, page: &mut Page| {
                std::fs::write(
                    dir.join(format!("chat-{state}{low}-{name}.json")),
                    serde_json::to_vec(&page.render(context, true)).unwrap(),
                )
                .unwrap();
            };
            write("list", &mut page);
            let _ = page.event(
                context,
                Event::Hold {
                    id: format!("row-{}", room.namespace()),
                },
            );
            write("listmenu", &mut page);
            if !bottom {
                page.open(room.clone());
                write("pinned", &mut page);
                let _ = page.event(context, Event::Press { id: "pins".into() });
                write("pins", &mut page);
            }
        }
    }
}

use super::{core::*, wire::*};
use peersus_api::extension_data::ScopeId;
use std::collections::BTreeSet;

fn token(n: u64) -> ScopeId {
    ScopeId::try_from(format!("{n:064x}")).unwrap()
}
fn body(text: &str) -> Body {
    Body::text(text.to_owned())
}
fn reserve(engine: &mut Engine, peer: &ScopeId, now: u64) -> Option<Offer> {
    engine.next(peer, now, token(750)).unwrap()
}
pub(crate) fn send(
    from: &mut Engine,
    to: &mut Engine,
    destination: &ScopeId,
    source: &ScopeId,
    now: u64,
    policy: Policy,
) -> Offer {
    let offer = reserve(from, destination, now).unwrap();
    let answer = to
        .receive(
            source,
            offer.packet.clone(),
            &offer.clear,
            now,
            policy,
            None,
        )
        .unwrap();
    from.answer(destination, offer.key.clone(), answer, now)
        .unwrap();
    offer
}

#[test]
fn a_message_queued_while_away_shows_when_it_was_written_and_a_wrong_clock_moves_nothing_far() {
    use peersus_api::extension_data::WallTime;
    let wall = |minute| WallTime {
        unix_minute: minute,
        utc_offset_minutes: 120,
    };
    let (a, b) = (token(1), token(2));
    let room = RoomKey::Direct(b.clone());
    let mut left = Engine::default();
    let mut right = Engine::default();
    left.set_route(b.clone(), Route::Ready);
    // Written at minute 29_000_000, delivered ten hours later.
    left.wall = Some(wall(29_000_000));
    left.queue(room.clone(), token(3), body("written early"), None)
        .unwrap();
    right.wall = Some(wall(29_000_600));
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    let shown = |engine: &Engine, text: &str| {
        engine
            .data
            .rows
            .values()
            .find(|row| row.body.as_ref().and_then(|b| b.text.as_deref()) == Some(text))
            .unwrap()
            .at
    };
    assert_eq!(shown(&left, "written early"), Some(wall(29_000_000)));
    assert_eq!(shown(&right, "written early"), Some(wall(29_000_000)));
    // A writer whose clock is a day ahead does not make a message from the future: it is shown when it arrived.
    left.wall = Some(wall(29_002_040));
    left.queue(room.clone(), token(3), body("from a fast clock"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 2, Policy::default());
    assert_eq!(shown(&right, "from a fast clock"), Some(wall(29_000_600)));
    // Without the date and time here, nothing is shown, whatever the writer said.
    right.wall = None;
    left.queue(room, token(3), body("no clock here"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 3, Policy::default());
    assert_eq!(shown(&right, "no clock here"), None);
}

#[test]
fn offline_queue_remains_after_restart_then_peer_ack_sets_sent_and_seen() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let room = RoomKey::Direct(b.clone());
    left.queue(room.clone(), token(3), body("from the local outbox"), None)
        .unwrap();
    let bytes = serde_json::to_vec(&left.data).unwrap();
    let mut left = Engine::new(serde_json::from_slice(&bytes).unwrap());
    assert!(reserve(&mut left, &b, 0).is_none());
    let key = left.data.rows.values().next().unwrap().key.clone();
    assert_eq!(
        left.data.rows.values().next().unwrap().delivery[&b],
        Delivery::Queued
    );
    left.set_route(b.clone(), Route::Ready);
    let mut right = Engine::default();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    assert_eq!(
        left.data.rows.values().next().unwrap().delivery[&b],
        Delivery::Sent
    );
    right.set_route(a.clone(), Route::Ready);
    let row = right
        .data
        .rows
        .values()
        .find(|row| row.key == key)
        .unwrap()
        .storage_key();
    right
        .observe_rows(&RoomKey::Direct(a.clone()), &[row], true, true)
        .unwrap();
    send(&mut right, &mut left, &a, &b, 2, Policy::default());
    assert_eq!(
        left.data.rows.values().next().unwrap().delivery[&b],
        Delivery::Seen
    );
}

#[test]
fn duplicates_and_reordered_frames_do_not_resurrect_history() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    left.set_route(b.clone(), Route::Ready);
    let first = left
        .queue(room.clone(), token(3), body("hello"), None)
        .unwrap();
    let original = send(&mut left, &mut right, &b, &a, 1, Policy::default());
    assert_eq!(
        right
            .receive(&a, original.packet.clone(), &[], 2, Policy::default(), None)
            .unwrap(),
        Verdict::Applied
    );
    assert_eq!(right.data.rows.len(), 1);
    left.delete(&room, &first, Delete::Everyone).unwrap();
    send(
        &mut left,
        &mut right,
        &b,
        &a,
        200,
        Policy {
            delete: true,
            clear: false,
        },
    );
    let restored = serde_json::from_slice(&serde_json::to_vec(&right.data).unwrap()).unwrap();
    let mut right = Engine::new(restored);
    assert_eq!(
        right
            .receive(&a, original.packet, &[], 201, Policy::default(), None)
            .unwrap(),
        Verdict::Stale
    );
    assert!(right.data.rows.values().next().unwrap().body.is_none());
}

#[test]
fn an_unsent_message_has_only_total_delete_and_never_dispatches() {
    let b = token(2);
    let room = RoomKey::Direct(b.clone());
    let mut chat = Engine::default();
    let key = chat
        .queue(room.clone(), token(3), body("queued"), None)
        .unwrap();
    assert_eq!(chat.options(&room, &key), &[Delete::Unsent]);
    assert!(chat.delete(&room, &key, Delete::Everyone).is_err());
    chat.delete(&room, &key, Delete::Unsent).unwrap();
    chat.set_route(b.clone(), Route::Ready);
    assert!(reserve(&mut chat, &b, 1).is_none());
    assert!(chat.data.rows.is_empty());
}

#[test]
fn a_receiver_may_decline_deletion_and_sender_retains_local_only_indicator() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    left.set_route(b.clone(), Route::Ready);
    let id = left
        .queue(room.clone(), token(3), body("retain the remote copy"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    assert_eq!(left.options(&room, &id), &[Delete::Local, Delete::Everyone]);
    left.delete(&room, &id, Delete::Everyone).unwrap();
    let denied = send(&mut left, &mut right, &b, &a, 2, Policy::default());
    assert!(left.data.rows.values().next().unwrap().body.is_none());
    assert_eq!(
        left.data.rows.values().next().unwrap().removed[&b],
        Removal::LocalOnly
    );
    assert!(right.data.rows.values().next().unwrap().body.is_some());
    assert_eq!(
        right
            .receive(
                &a,
                denied.packet,
                &[],
                3,
                Policy {
                    delete: true,
                    clear: true
                },
                None
            )
            .unwrap(),
        Verdict::Declined
    );
}

#[test]
fn deleting_locally_does_not_emit_a_remote_request() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    left.set_route(b.clone(), Route::Ready);
    let id = left
        .queue(room.clone(), token(3), body("local only"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    left.delete(&room, &id, Delete::Local).unwrap();
    assert!(reserve(&mut left, &b, 2).is_none());
    assert!(left.data.rows.values().next().unwrap().body.is_none());
    assert!(right.data.rows.values().next().unwrap().body.is_some());
}

#[test]
fn local_clear_emits_nothing_and_remote_clear_only_removes_named_shared_rows() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    let reverse = RoomKey::Direct(a.clone());
    left.set_route(b.clone(), Route::Ready);
    left.queue(room.clone(), token(3), body("keep remotely"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    left.clear(&room, false, false).unwrap();
    assert!(reserve(&mut left, &b, 2).is_none());
    assert_eq!(right.data.rows.len(), 1);
    let shared = left
        .queue(room.clone(), token(3), body("clear on both"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 3, Policy::default());
    let shared_key = right
        .data
        .rows
        .values()
        .find(|row| row.key == shared)
        .unwrap()
        .storage_key();
    right
        .queue(
            reverse,
            token(4),
            body("the requester never received this"),
            None,
        )
        .unwrap();
    left.clear(&room, true, false).unwrap();
    send(
        &mut left,
        &mut right,
        &b,
        &a,
        4,
        Policy {
            delete: false,
            clear: true,
        },
    );
    // Only the message the requester holds goes: the one it cleared earlier on its own side, and the receiver's own that
    // never reached it, stay, and the latter is still waiting to be sent.
    assert!(!right.data.rows.contains_key(&shared_key));
    let texts: BTreeSet<_> = right
        .data
        .rows
        .values()
        .filter_map(|row| row.body.as_ref()?.text.as_deref())
        .collect();
    assert_eq!(
        texts,
        BTreeSet::from(["keep remotely", "the requester never received this"])
    );
    let unsent = right.data.rows.values().find(|row| row.mine).unwrap();
    assert_eq!(unsent.delivery[&a], Delivery::Queued);
    assert_eq!(left.data.rooms[&room].cleared[&b], Removal::Applied);
}

#[test]
fn total_conversation_purge_prunes_messages_and_existing_remote_requests() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    left.set_route(b.clone(), Route::Ready);
    let id = left
        .queue(room.clone(), token(3), body("already sent"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    left.delete(&room, &id, Delete::Everyone).unwrap();
    left.queue(room.clone(), token(3), body("never deliver"), None)
        .unwrap();
    left.clear(&room, false, true).unwrap();
    assert!(left.data.rooms.is_empty());
    assert!(left.data.rows.is_empty());
    assert!(left.data.jobs.is_empty());
    assert!(reserve(&mut left, &b, 2).is_none());
}

#[test]
fn malformed_oversized_and_flooded_peer_input_is_not_stored() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    assert!(
        left.queue(room.clone(), token(3), body(&"x".repeat(1001)), None)
            .is_err()
    );
    left.set_route(b.clone(), Route::Ready);
    left.queue(room.clone(), token(3), body("one"), None)
        .unwrap();
    let offer = reserve(&mut left, &b, 1).unwrap();
    let mut wire = encode(&offer.packet, &[]).unwrap();
    wire.extend([1]);
    assert!(decode(&wire).is_err());
    for _ in 0..12 {
        let _ = right.receive(&a, offer.packet.clone(), &[], 1, Policy::default(), None);
    }
    assert_eq!(
        right.receive(&a, offer.packet, &[], 1, Policy::default(), None),
        Err(Fault::Rate)
    );
    assert_eq!(right.data.rows.len(), 1);
}

#[test]
fn group_definition_and_message_reach_two_recipients_independently() {
    let (a, b, c) = (token(1), token(2), token(3));
    let (sa, sb, sc, scope) = (token(11), token(12), token(13), token(50));
    let mut left = Engine::default();
    let mut middle = Engine::default();
    let mut right = Engine::default();
    let group = Group {
        id: scope.clone(),
        title: "Workshop".into(),
        creator: sa.clone(),
        roster: vec![
            Member {
                id: sa.clone(),
                label: "First".into(),
            },
            Member {
                id: sb.clone(),
                label: "Second".into(),
            },
            Member {
                id: sc.clone(),
                label: "Third".into(),
            },
        ],
    };
    left.set_group_routes(
        scope.clone(),
        sa.clone(),
        [(b.clone(), sb.clone()), (c.clone(), sc.clone())].into(),
    );
    middle.set_group_routes(
        scope.clone(),
        sb.clone(),
        [(a.clone(), sa.clone()), (c.clone(), sc.clone())].into(),
    );
    right.set_group_routes(
        scope.clone(),
        sc.clone(),
        [(a.clone(), sa.clone()), (b.clone(), sb.clone())].into(),
    );
    let room = left.create_group(group.clone(), sa).unwrap();
    let id = left
        .queue(room.clone(), token(101), body("one group message"), None)
        .unwrap();
    left.set_route(b.clone(), Route::Ready);
    left.set_route(c.clone(), Route::Offline);
    send(&mut left, &mut middle, &b, &a, 1, Policy::default());
    send(&mut left, &mut middle, &b, &a, 2, Policy::default());
    assert!(middle.data.rooms[&room].group.as_ref() == Some(&group));
    assert!(reserve(&mut left, &c, 3).is_none());
    let source = &left.data.rows.values().next().unwrap().delivery;
    assert_eq!(source[&sb], Delivery::Sent);
    assert_eq!(source[&sc], Delivery::Queued);
    left.set_route(c.clone(), Route::Ready);
    send(&mut left, &mut right, &c, &a, 4, Policy::default());
    send(&mut left, &mut right, &c, &a, 5, Policy::default());
    assert!(right.data.rooms[&room].group.as_ref() == Some(&group));
    assert_eq!(right.data.rows.values().next().unwrap().key, id);
    assert_eq!(
        left.data.rows.values().next().unwrap().delivery[&sc],
        Delivery::Sent
    );
}

#[test]
fn only_a_foreground_visible_row_gets_an_automatic_seen_receipt() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(a.clone());
    left.set_route(b.clone(), Route::Ready);
    left.queue(RoomKey::Direct(b.clone()), token(3), body("visible"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    left.queue(
        RoomKey::Direct(b.clone()),
        token(3),
        body("outside viewport"),
        None,
    )
    .unwrap();
    send(&mut left, &mut right, &b, &a, 2, Policy::default());
    let key = right
        .data
        .rows
        .values()
        .find(|row| row.body.as_ref().and_then(|b| b.text.as_deref()) == Some("visible"))
        .unwrap()
        .storage_key();
    right
        .observe_rows(&room, std::slice::from_ref(&key), false, true)
        .unwrap();
    right
        .observe_rows(&room, std::slice::from_ref(&key), true, false)
        .unwrap();
    assert!(right.data.jobs.is_empty());
    right
        .observe_rows(
            &RoomKey::Direct(b.clone()),
            std::slice::from_ref(&key),
            true,
            true,
        )
        .unwrap();
    assert!(right.data.jobs.is_empty());
    right.observe_rows(&room, &[key], true, true).unwrap();
    assert_eq!(right.data.jobs.len(), 1);
    right.set_route(a.clone(), Route::Ready);
    send(&mut right, &mut left, &a, &b, 3, Policy::default());
    assert_eq!(
        left.data
            .rows
            .values()
            .filter(|row| row.delivery[&b] == Delivery::Seen)
            .count(),
        1
    );
}

#[test]
fn reactions_replace_only_the_actors_previous_emoji() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    left.set_route(b.clone(), Route::Ready);
    right.set_route(a.clone(), Route::Ready);
    left.queue(room.clone(), token(3), body("react to this"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    let key_left = left.data.rows.values().next().unwrap().storage_key();
    let key_right = right.data.rows.values().next().unwrap().storage_key();
    left.react(&room, &key_left, Some("👍".into())).unwrap();
    send(&mut left, &mut right, &b, &a, 2, Policy::default());
    right
        .react(&RoomKey::Direct(a.clone()), &key_right, Some("❤️".into()))
        .unwrap();
    send(&mut right, &mut left, &a, &b, 3, Policy::default());
    left.react(&room, &key_left, None).unwrap();
    send(&mut left, &mut right, &b, &a, 4, Policy::default());
    let r = &right.data.rows.values().next().unwrap().reactions;
    assert_eq!(r["self"].emoji.as_deref(), Some("❤️"));
    assert_eq!(r["other"].emoji, None);
}

#[test]
fn a_declined_remote_clear_does_not_destroy_the_recipients_copy() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    left.set_route(b.clone(), Route::Ready);
    left.queue(room.clone(), token(3), body("Keep the other copy"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    left.clear(&room, true, false).unwrap();
    send(
        &mut left,
        &mut right,
        &b,
        &a,
        2,
        Policy {
            delete: true,
            clear: false,
        },
    );
    assert!(left.data.rows.is_empty());
    assert_eq!(left.data.rooms[&room].cleared[&b], Removal::LocalOnly);
    assert_eq!(right.data.rows.len(), 1);
}

#[test]
fn an_attachment_is_not_delivered_by_its_header_or_chunk_acknowledgements() {
    let (a, b) = (token(1), token(2));
    let mut left = Engine::default();
    let mut right = Engine::default();
    let room = RoomKey::Direct(b.clone());
    left.set_route(b.clone(), Route::Ready);
    let file = Body {
        kind: "file".into(),
        text: None,
        attachments: vec![Attachment {
            name: "sample.txt".into(),
            media_type: "application/octet-stream".into(),
            bytes: 4,
            sha256: token(14),
            wave: None,
        }],
        reply: None,
        sent: None,
    };
    let id = left
        .queue(
            room.clone(),
            token(60),
            file.clone(),
            Some("assets/local".into()),
        )
        .unwrap();
    let first = send(&mut left, &mut right, &b, &a, 1, Policy::default());
    assert_eq!(
        left.data.rows.values().next().unwrap().delivery[&b],
        Delivery::Unconfirmed
    );
    let second = reserve(&mut left, &b, 2).unwrap();
    let frame = encode(&second.packet, b"data").unwrap();
    assert!(matches!(
        decode(&frame).unwrap(),
        (
            Packet::Mutation {
                change: Op::Chunk { offset: 0, len: 4 },
                ..
            },
            b"data"
        )
    ));
    assert!(right.data.rows.is_empty());
    left.answer(&b, first.key.clone(), Verdict::Offset(4), 2)
        .unwrap();
    assert_eq!(
        left.data.rows.values().next().unwrap().delivery[&b],
        Delivery::Unconfirmed
    );
    let third = reserve(&mut left, &b, 3).unwrap();
    assert!(matches!(
        third.packet,
        Packet::Mutation {
            change: Op::Finish,
            ..
        }
    ));
    let result = right
        .finish_attachment(
            &a,
            first.key.clone(),
            Scope::Direct,
            crate::core::IncomingMessage {
                id,
                order: 1,
                body: file,
                seal: None,
                writer: None,
            },
            3,
            "assets/remote".into(),
        )
        .unwrap();
    assert_eq!(result, Verdict::Applied);
    left.answer(&b, first.key, result, 3).unwrap();
    assert_eq!(
        left.data.rows.values().next().unwrap().delivery[&b],
        Delivery::Sent
    );
}

#[test]
fn a_grant_withdrawn_after_an_attempt_requires_an_explicit_retry() {
    let b = token(2);
    let mut engine = Engine::default();
    engine.set_route(b.clone(), Route::Ready);
    engine
        .queue(
            RoomKey::Direct(b.clone()),
            token(3),
            body("attempted"),
            None,
        )
        .unwrap();
    let attempt = reserve(&mut engine, &b, 1).unwrap();
    engine.hold_revoked(|_| false);
    let encoded = serde_json::to_vec(&engine.data).unwrap();
    let mut engine = Engine::new(serde_json::from_slice(&encoded).unwrap());
    engine.set_route(b.clone(), Route::Ready);
    assert!(reserve(&mut engine, &b, 2).is_none());
    engine.retry(&b);
    assert_eq!(reserve(&mut engine, &b, 3).unwrap().key, attempt.key);
}

#[test]
fn a_message_keeps_its_id_and_observer_while_its_menu_opens_over_it() {
    use crate::ui::{Context, Effect, Features, Page};
    use peersus_api::elements::{Event, Node, Observe};
    use std::collections::{BTreeMap, BTreeSet};

    fn inspect(node: &Node, ids: &mut BTreeSet<String>, buttons: &mut BTreeMap<String, String>) {
        let id = match node {
            Node::Box { id, .. } => id.as_ref(),
            Node::Button { id, label, .. } => {
                buttons.insert(label.clone(), id.clone());
                Some(id)
            }
            Node::Interval { id, .. } | Node::Devices { id, .. } | Node::Field { id, .. } => {
                Some(id)
            }
            _ => None,
        };
        if let Some(id) = id {
            assert!(ids.insert(id.clone()), "duplicate element id: {id}");
        }
        match node {
            Node::Box { children, .. } | Node::Column { children } | Node::Row { children } => {
                for child in children {
                    inspect(child, ids, buttons);
                }
            }
            Node::Interval { child, .. } => inspect(child, ids, buttons),
            _ => {}
        }
    }
    fn observer(node: &Node) -> Option<&str> {
        match node {
            Node::Box { id, observe, .. } if observe.contains(&Observe::Visibility) => {
                assert!(observe.contains(&Observe::Press), "a message is pressed");
                id.as_deref()
            }
            Node::Box { children, .. } | Node::Column { children } | Node::Row { children } => {
                children.iter().find_map(observer)
            }
            Node::Interval { child, .. } => observer(child),
            _ => None,
        }
    }
    fn controls(page: &mut Page, context: Context<'_>) -> (Node, BTreeMap<String, String>) {
        let tree = Node::parse(&page.render(context, true)).unwrap();
        tree.validate().unwrap();
        let mut buttons = BTreeMap::new();
        inspect(&tree, &mut BTreeSet::new(), &mut buttons);
        (tree, buttons)
    }
    let press = |id: &str| Event::Press { id: id.to_owned() };
    let hold = |id: &str| Event::Hold { id: id.to_owned() };

    let (sender, recipient) = (token(1), token(2));
    let mut remote = Engine::default();
    remote.set_route(recipient.clone(), Route::Ready);
    remote
        .queue(
            RoomKey::Direct(recipient.clone()),
            token(3),
            body("hello"),
            None,
        )
        .unwrap();
    let mut engine = Engine::default();
    send(
        &mut remote,
        &mut engine,
        &recipient,
        &sender,
        1,
        Policy::default(),
    );
    let room = RoomKey::Direct(sender);
    let row = engine.data.rows.values().next().unwrap().storage_key();
    engine.react(&room, &row, Some("❤️".into())).unwrap();
    let directory = BTreeMap::new();
    let thumbs = crate::ui::Thumbs::default();
    let context = Context {
        engine: &engine,
        directory: &directory,
        locale: Default::default(),
        features: Features {
            visibility: true,
            press: true,
            ..Features::default()
        },
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    };
    let mut page = Page::default();
    page.open(room.clone());
    let (first, _) = controls(&mut page, context);
    let message = observer(&first).unwrap().to_owned();

    // A tap on a message that is no photo opens nothing; a long press opens its menu over it.
    assert!(page.event(context, press(&message)).is_none());
    let (_, buttons) = controls(&mut page, context);
    assert!(!buttons.contains_key("Details"));
    assert!(page.event(context, hold(&message)).is_none());
    let (open, menu) = controls(&mut page, context);
    assert_eq!(
        observer(&open),
        Some(message.as_str()),
        "the message stays where it is behind the menu"
    );
    assert!(menu.contains_key("Details"));
    // My reaction is marked in the menu, and choosing it again takes it back.
    assert!(matches!(
        page.event(context, Event::Press { id: menu["[❤️]"].clone() }),
        Some(Effect::React(which, key, None)) if which == room && key == row
    ));
    let (closed, buttons) = controls(&mut page, context);
    assert!(!buttons.contains_key("Details"));
    assert_eq!(observer(&closed), Some(message.as_str()));

    page.go_inbox();
    controls(&mut page, context);
    page.open(room.clone());
    let (reopened, _) = controls(&mut page, context);
    assert_eq!(observer(&reopened), Some(message.as_str()));
    assert!(matches!(
        page.event(context, Event::Visibility { id: message, visible: true, foreground: true }),
        Some(Effect::Seen(which, key)) if which == room && key == row
    ));
}

#[test]
fn photo_pictures_are_kept_within_the_application_s_bytes_and_shown_within_the_bubble() {
    use crate::ui::{THUMB_EDGE, Thumb, Thumbs, shown};
    let mut thumbs = Thumbs::default();
    // A photo that could not be made is not kept, and takes no room.
    thumbs.made("assets/a/failed".into(), None);
    assert!(thumbs.get("assets/a/failed").is_none());
    let picture = |edge: u32| (edge as usize).pow(2) * 4;
    let reserved = picture(crate::ui::VIEW_EDGE) + 2 * picture(THUMB_EDGE);
    let room = (peersus_api::pictures::MAX_KEPT_BYTES - reserved) / picture(THUMB_EDGE);
    let mut gone = Vec::new();
    for n in 0..40 {
        gone.extend(thumbs.make_room());
        let id = thumbs.id();
        thumbs.made(
            format!("assets/a/{n}"),
            Some(Thumb {
                id,
                width: THUMB_EDGE as u16,
                height: THUMB_EDGE as u16,
            }),
        );
        let kept = (0..=n)
            .filter(|k| thumbs.get(&format!("assets/a/{k}")).is_some())
            .count();
        // The opened photo, draft photo, and transient replacement fit alongside every cached thumbnail.
        assert!(kept * picture(THUMB_EDGE) + reserved <= peersus_api::pictures::MAX_KEPT_BYTES);
    }
    // The oldest were let go of, by the ids the application keeps them under, and the newest are still shown.
    assert_eq!(gone.len(), 40 - room);
    assert_eq!(gone.first().map(String::as_str), Some("photo/1"));
    assert!(thumbs.get("assets/a/0").is_none());
    assert_eq!(
        thumbs.get("assets/a/39").map(|t| t.id.as_str()),
        Some("photo/40")
    );
    assert_eq!(
        shown(&Thumb {
            id: "p".into(),
            width: 256,
            height: 192
        }),
        (220, 165)
    );
    assert_eq!(
        shown(&Thumb {
            id: "p".into(),
            width: 100,
            height: 256
        }),
        (100, 256)
    );
    assert_eq!(
        shown(&Thumb {
            id: "p".into(),
            width: 40,
            height: 30
        }),
        (40, 30)
    );
}

#[test]
fn a_group_message_s_menu_and_details_show_its_writer_s_profile_and_offer_to_write_to_them_alone() {
    use crate::ui::{Context, Effect, Features, Page, Peer, Thumbs};
    use peersus_api::elements::{Event, Node, Observe};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Seen {
        message: Option<String>,
        texts: Vec<String>,
        avatars: Vec<(String, u16)>,
        buttons: BTreeMap<String, String>,
    }
    fn walk(node: &Node, seen: &mut Seen) {
        match node {
            Node::Box {
                id,
                observe,
                children,
                ..
            } => {
                if observe.contains(&Observe::Visibility) && seen.message.is_none() {
                    seen.message.clone_from(id);
                }
                children.iter().for_each(|child| walk(child, seen));
            }
            Node::Column { children } | Node::Row { children } => {
                children.iter().for_each(|child| walk(child, seen));
            }
            Node::Interval { child, .. } => walk(child, seen),
            Node::Text { text, .. } => seen.texts.push(text.clone()),
            Node::Avatar { device, size, .. } => seen.avatars.push((device.clone(), *size)),
            Node::Button { id, label, .. } => {
                seen.buttons.insert(label.clone(), id.clone());
            }
            _ => {}
        }
    }
    fn look(page: &mut Page, context: Context<'_>) -> Seen {
        let tree = Node::parse(&page.render(context, true)).unwrap();
        tree.validate().unwrap();
        let mut seen = Seen::default();
        walk(&tree, &mut seen);
        seen
    }

    // A group of three: the writer is known to the group as "First", and to this device as "Laptop".
    let (a, b, c) = (token(1), token(2), token(3));
    let (sa, sb, sc, scope) = (token(11), token(12), token(13), token(50));
    let group = Group {
        id: scope.clone(),
        title: "Workshop".into(),
        creator: sa.clone(),
        roster: vec![
            Member {
                id: sa.clone(),
                label: "First".into(),
            },
            Member {
                id: sb.clone(),
                label: "Second".into(),
            },
            Member {
                id: sc.clone(),
                label: "Third".into(),
            },
        ],
    };
    let mut left = Engine::default();
    let mut engine = Engine::default();
    left.set_group_routes(
        scope.clone(),
        sa.clone(),
        [(b.clone(), sb.clone()), (c.clone(), sc.clone())].into(),
    );
    engine.set_group_routes(scope.clone(), sb, [(a.clone(), sa.clone()), (c, sc)].into());
    let room = left.create_group(group, sa).unwrap();
    left.queue(room.clone(), token(101), body("hello group"), None)
        .unwrap();
    left.set_route(b.clone(), Route::Ready);
    send(&mut left, &mut engine, &b, &a, 1, Policy::default());
    send(&mut left, &mut engine, &b, &a, 2, Policy::default());
    let directory = BTreeMap::from([(
        a.clone(),
        Peer {
            alias: "laptop-alias".into(),
            name: "Laptop".into(),
            route: Route::Ready,
            sleeping: false,
            policy: Policy::default(),
            can_reply: true,
        },
    )]);
    let thumbs = Thumbs::default();
    let context = Context {
        engine: &engine,
        directory: &directory,
        locale: Default::default(),
        features: Features {
            visibility: true,
            press: true,
            ..Features::default()
        },
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    };
    let mut page = Page::default();
    page.open(room.clone());
    let message = look(&mut page, context).message.unwrap();

    // A long press: the menu starts with who wrote it, with their picture.
    assert!(page.event(context, Event::Hold { id: message }).is_none());
    let menu = look(&mut page, context);
    assert!(
        menu.avatars.contains(&("laptop-alias".into(), 80)),
        "the writer's picture is missing from the menu: {:?}",
        menu.avatars
    );
    for line in [
        "First",
        "Laptop",
        "Online",
        "In Workshop",
        "1 group in common",
    ] {
        assert!(
            menu.texts.iter().any(|text| text == line),
            "{line:?} missing from {:?}",
            menu.texts
        );
    }

    // Details shows the same writer, picture and name, above what the bubble does not show.
    assert!(
        page.event(
            context,
            Event::Press {
                id: menu.buttons["Details"].clone()
            }
        )
        .is_none()
    );
    let details = look(&mut page, context);
    assert!(details.avatars.contains(&("laptop-alias".into(), 80)));
    assert!(details.texts.iter().any(|text| text == "First"));
    assert!(details.texts.iter().any(|text| text == "Message details"));

    // And from there, writing to them alone opens the conversation with their device.
    assert!(matches!(
        page.event(context, Event::Press { id: details.buttons["Write privately"].clone() }),
        Some(Effect::Open(RoomKey::Direct(peer))) if peer == a
    ));
}

#[test]
fn back_closes_what_is_open_then_leaves_the_conversation_and_my_own_message_shows_my_own_picture() {
    use crate::ui::{Context, Features, Page};
    use peersus_api::elements::{Event, Node, Observe, THIS_DEVICE};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Seen {
        pressed: Option<String>,
        back: Vec<String>,
        texts: Vec<String>,
        avatars: Vec<String>,
        buttons: BTreeMap<String, String>,
    }
    fn walk(node: &Node, seen: &mut Seen) {
        match node {
            Node::Box {
                id,
                observe,
                children,
                ..
            } => {
                // The first pressed box that is not a control drawn with a picture: a message.
                if observe.contains(&Observe::Press)
                    && seen.pressed.is_none()
                    && !children
                        .iter()
                        .any(|child| matches!(child, Node::Icon { .. }))
                {
                    seen.pressed.clone_from(id);
                }
                if observe.contains(&Observe::Back) {
                    seen.back.extend(id.clone());
                }
                children.iter().for_each(|child| walk(child, seen));
            }
            Node::Column { children } | Node::Row { children } => {
                children.iter().for_each(|child| walk(child, seen));
            }
            Node::Interval { child, .. } => walk(child, seen),
            Node::Text { text, .. } => seen.texts.push(text.clone()),
            Node::Avatar { device, .. } => seen.avatars.push(device.clone()),
            Node::Button { id, label, .. } => {
                seen.buttons.insert(label.clone(), id.clone());
            }
            _ => {}
        }
    }
    fn look(page: &mut Page, context: Context<'_>) -> Seen {
        let tree = Node::parse(&page.render(context, true)).unwrap();
        tree.validate().unwrap();
        let mut seen = Seen::default();
        walk(&tree, &mut seen);
        seen
    }

    let peer = token(2);
    let room = RoomKey::Direct(peer.clone());
    let mut engine = Engine::default();
    engine.set_route(peer, Route::Ready);
    engine
        .queue(room.clone(), token(3), body("mine"), None)
        .unwrap();
    let (directory, thumbs) = (BTreeMap::new(), crate::ui::Thumbs::default());
    let context = |back| Context {
        engine: &engine,
        directory: &directory,
        locale: Default::default(),
        features: Features {
            visibility: true,
            press: true,
            back,
            ..Features::default()
        },
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    };
    let mut page = Page::default();
    // On the list, Back is the application's: the page takes none.
    assert!(look(&mut page, context(true)).back.is_empty());
    page.open(room.clone());
    // An application without Back for pages is not asked to give one.
    assert!(look(&mut page, context(false)).back.is_empty());
    let open = look(&mut page, context(true));
    let [back] = open.back.as_slice() else {
        panic!("one box takes Back in a conversation: {:?}", open.back);
    };
    let back = back.clone();

    // My own message's menu shows my own picture, which the application draws, and says it is mine.
    let message = open.pressed.unwrap();
    assert!(
        page.event(context(true), Event::Hold { id: message })
            .is_none()
    );
    let menu = look(&mut page, context(true));
    assert!(
        menu.avatars.iter().any(|device| device == THIS_DEVICE),
        "{:?}",
        menu.avatars
    );
    assert!(menu.texts.iter().any(|text| text == "You"));
    assert!(menu.buttons.contains_key("Details"));

    // Back closes the menu and stays in the conversation, then leaves the conversation for the list.
    assert!(
        page.event(context(true), Event::Back { id: back })
            .is_none()
    );
    let closed = look(&mut page, context(true));
    assert!(!closed.buttons.contains_key("Details"));
    assert_eq!(page.room(), Some(&room));
    let back = closed.back[0].clone();
    assert!(
        page.event(context(true), Event::Back { id: back })
            .is_none()
    );
    assert_eq!(page.room(), None);
    assert!(look(&mut page, context(true)).back.is_empty());
}

#[test]
fn a_long_conversation_with_times_replies_and_voice_messages_is_cut_down_to_fit_never_refused() {
    use crate::ui::{Context, Features, Page, Thumbs, VOICE_NAME};
    use peersus_api::{elements::Node, extension_data::WallTime};
    use std::collections::BTreeMap;

    let (a, b) = (token(1), token(2));
    let (mut left, mut right) = (Engine::default(), Engine::default());
    left.set_route(b.clone(), Route::Ready);
    right.set_route(a.clone(), Route::Ready);
    let wall = Some(WallTime {
        unix_minute: 29_000_000,
        utc_offset_minutes: 120,
    });
    (left.wall, right.wall) = (wall, wall);
    for n in 0..120u64 {
        // A minute apart, well within the receiver's rate.
        let now = (n + 1) * 60_000;
        let mut message = body(&format!("message number {n} with some words to show"));
        // Every third message answers the one before it.
        if n % 3 == 2 {
            message.reply = right
                .data
                .rows
                .values()
                .max_by_key(|row| row.order)
                .map(|row| row.target());
        }
        right
            .queue(RoomKey::Direct(a.clone()), token(4), message, None)
            .unwrap();
        send(&mut right, &mut left, &a, &b, now, Policy::default());
    }
    // And voice messages among them, as this device holds them.
    for (i, row) in left
        .data
        .rows
        .values_mut()
        .enumerate()
        .filter(|(i, _)| i % 5 == 0)
    {
        row.body = Some(Body {
            kind: "audio".into(),
            text: None,
            attachments: vec![Attachment {
                name: VOICE_NAME.into(),
                media_type: "audio/wav".into(),
                bytes: 44 + 32_000 * (i as u32 % 9 + 1),
                sha256: token(9),
                wave: None,
            }],
            reply: None,
            sent: None,
        });
        row.asset = Some(format!("asset/{i}"));
    }
    let (directory, thumbs) = (BTreeMap::new(), Thumbs::default());
    let context = Context {
        engine: &left,
        directory: &directory,
        locale: Default::default(),
        features: Features {
            visibility: true,
            press: true,
            listen: true,
            record: true,
            ..Features::default()
        },
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    };
    // On a phone and in a desktop window, where the list sits beside the conversation.
    for width in [400_000, 1_400_000] {
        let mut page = Page::default();
        let _ = page.event(
            context,
            peersus_api::elements::Event::Size {
                id: "width".into(),
                x: 0,
                y: 0,
                width,
                height: 900_000,
            },
        );
        page.open(RoomKey::Direct(b.clone()));
        let tree = Node::parse(&page.render(context, true)).unwrap();
        tree.validate().unwrap();
        let mut texts = Vec::new();
        tree.visit(&mut |node| {
            if let Node::Text { text, .. } = node {
                texts.push(text.clone());
            }
        });
        assert!(
            !texts.iter().any(|t| t.contains("too large")),
            "{width}: {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|t| t == "message number 119 with some words to show"),
            "{width}: {texts:?}"
        );
    }
}

#[test]
fn a_file_the_application_hands_over_goes_to_the_open_conversation_as_what_it_is() {
    use crate::ui::{Context, Effect, Features, Media, Page, Thumbs};
    use peersus_api::{
        contributions::MediaClass,
        elements::{Event, Node, Observe},
    };
    use std::collections::BTreeMap;

    fn takers(node: &Node, found: &mut Vec<String>) {
        match node {
            Node::Box {
                id,
                observe,
                children,
                ..
            } => {
                if observe.contains(&Observe::File) {
                    found.extend(id.clone());
                }
                children.iter().for_each(|child| takers(child, found));
            }
            Node::Column { children } | Node::Row { children } => {
                children.iter().for_each(|child| takers(child, found));
            }
            Node::Interval { child, .. } => takers(child, found),
            _ => {}
        }
    }
    fn look(page: &mut Page, context: Context<'_>) -> Vec<String> {
        let tree = Node::parse(&page.render(context, true)).unwrap();
        tree.validate().unwrap();
        let mut found = Vec::new();
        takers(&tree, &mut found);
        found
    }

    let peer = token(2);
    let room = RoomKey::Direct(peer.clone());
    let mut engine = Engine::default();
    engine.set_route(peer, Route::Ready);
    let (directory, thumbs) = (BTreeMap::new(), Thumbs::default());
    let context = |file| Context {
        engine: &engine,
        directory: &directory,
        locale: Default::default(),
        features: Features {
            file,
            ..Features::default()
        },
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    };
    let mut page = Page::default();
    // The list has no conversation to take a file, and an application that hands none over is asked for none.
    assert!(look(&mut page, context(true)).is_empty());
    page.open(room.clone());
    assert!(look(&mut page, context(false)).is_empty());
    // Not while a voice message is recorded there.
    page.recording = Some((room.clone(), 0));
    assert!(look(&mut page, context(true)).is_empty());
    page.recording = None;

    // What the application says the file is decides how it is offered: what is neither a photo nor a sound is a file.
    for (context_id, class, media) in [
        (5, MediaClass::Image, Media::Photo),
        (6, MediaClass::Audio, Media::Audio),
        (7, MediaClass::Video, Media::File),
        (8, MediaClass::Other, Media::File),
    ] {
        let found = look(&mut page, context(true));
        let [id] = found.as_slice() else {
            panic!("one box takes a file in a conversation: {found:?}");
        };
        let effect = page.event(
            context(true),
            Event::File {
                id: id.clone(),
                context: context_id,
                class,
                mime: "application/octet-stream".into(),
            },
        );
        assert!(
            matches!(&effect, Some(Effect::Given(to, given, as_media))
                if to == &room && *given == context_id && *as_media == media),
            "{effect:?}"
        );
    }
    // A file for a box of an older view names nothing here.
    let stale = page.event(
        context(true),
        Event::File {
            id: "gone".into(),
            context: 9,
            class: MediaClass::Image,
            mime: "image/png".into(),
        },
    );
    assert!(stale.is_none(), "{stale:?}");
}

/// A time beside the words reads as part of them ("test 23:05"). It has the last line of the bubble, at the right and
/// smaller, under a message of one word as under one of several lines.
#[test]
fn the_time_of_a_message_stands_under_its_words_at_the_right_and_never_beside_them() {
    use crate::ui::{Context, Features, Page, Thumbs};
    use peersus_api::{
        elements::{Length, Node},
        extension_data::WallTime,
    };
    use std::collections::BTreeMap;

    let b = token(2);
    let mut left = Engine::default();
    left.set_route(b.clone(), Route::Ready);
    left.wall = Some(WallTime {
        unix_minute: 29_000_000,
        utc_offset_minutes: 120,
    });
    let short = "ok";
    let long = "a message long enough to need more than one line of a phone, with words to spare";
    for words in [short, long] {
        left.queue(RoomKey::Direct(b.clone()), token(3), body(words), None)
            .unwrap();
    }
    let (directory, thumbs) = (BTreeMap::new(), Thumbs::default());
    let context = Context {
        engine: &left,
        directory: &directory,
        locale: Default::default(),
        features: Features::default(),
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    };
    let mut page = Page::default();
    let _ = page.event(
        context,
        peersus_api::elements::Event::Size {
            id: "width".into(),
            x: 0,
            y: 0,
            width: 400_000,
            height: 900_000,
        },
    );
    page.open(RoomKey::Direct(b.clone()));
    let tree = Node::parse(&page.render(context, true)).unwrap();
    tree.validate().unwrap();
    let mut lines = Vec::new();
    tree.visit(&mut |node| {
        let Node::Box {
            style, children, ..
        } = node
        else {
            return;
        };
        let Some(words) = children.iter().find_map(|child| match child {
            Node::Text { text, .. } if text == short || text == long => Some(text.clone()),
            _ => None,
        }) else {
            return;
        };
        // The words are stacked over what follows them: nothing stands beside them.
        assert!(!style.horizontal, "{words}");
        let Some(Node::Box {
            style: line,
            children: mark,
            ..
        }) = children.last()
        else {
            panic!("{words}: no line under the words");
        };
        // The line rests what it holds on its right edge, and holds the time alone, smaller than the words.
        assert!(line.horizontal && line.bottom, "{words}");
        let mut time = None;
        mark.iter().for_each(|part| {
            part.visit(&mut |node| {
                if let Node::Text { text, size, .. } = node {
                    time = Some((text.clone(), *size));
                }
            })
        });
        let (time, size) = time.unwrap();
        assert!(time.contains(':') && time.len() == 5, "{words}: {time}");
        assert_eq!(size, Some(11), "{words}");
        lines.push((words, line.width));
    });
    // A short message's bubble is as wide as the wider of its words and its time; a long one's line spans the bubble.
    assert_eq!(
        lines,
        [
            (short.to_owned(), Length::FillMinimum),
            (long.to_owned(), Length::Percent(10_000)),
        ]
    );
}

#[test]
fn an_audio_message_this_device_holds_plays_in_its_bubble_and_shows_how_far_it_is() {
    use crate::ui::{Context, Effect, Features, Listening, Page, Thumbs};
    use peersus_api::elements::{Event, Node};
    use std::collections::BTreeMap;

    fn look(page: &mut Page, context: Context<'_>) -> (Vec<String>, BTreeMap<String, String>) {
        fn walk(node: &Node, texts: &mut Vec<String>, buttons: &mut BTreeMap<String, String>) {
            match node {
                Node::Box { children, .. } | Node::Column { children } | Node::Row { children } => {
                    children
                        .iter()
                        .for_each(|child| walk(child, texts, buttons));
                }
                Node::Interval { child, .. } => walk(child, texts, buttons),
                Node::Text { text, .. } => texts.push(text.clone()),
                Node::Button { id, label, .. } => {
                    buttons.insert(label.clone(), id.clone());
                }
                _ => {}
            }
        }
        let tree = Node::parse(&page.render(context, true)).unwrap();
        tree.validate().unwrap();
        let (mut texts, mut buttons) = (Vec::new(), BTreeMap::new());
        walk(&tree, &mut texts, &mut buttons);
        (texts, buttons)
    }

    let (sender, recipient) = (token(1), token(2));
    let mut remote = Engine::default();
    remote.set_route(recipient.clone(), Route::Ready);
    remote
        .queue(
            RoomKey::Direct(recipient.clone()),
            token(3),
            body("x"),
            None,
        )
        .unwrap();
    let mut engine = Engine::default();
    send(
        &mut remote,
        &mut engine,
        &recipient,
        &sender,
        1,
        Policy::default(),
    );
    let room = RoomKey::Direct(sender);
    let row = engine.data.rows.values_mut().next().unwrap();
    let key = row.storage_key();
    row.body = Some(Body {
        kind: "audio".into(),
        text: None,
        attachments: vec![Attachment {
            name: "voice.ogg".into(),
            media_type: "audio/ogg".into(),
            bytes: 2048,
            sha256: token(9),
            wave: None,
        }],
        reply: None,
        sent: None,
    });
    row.asset = Some("asset/voice".into());
    let (directory, thumbs) = (BTreeMap::new(), Thumbs::default());
    let context = |listen, listening| Context {
        engine: &engine,
        directory: &directory,
        locale: Default::default(),
        features: Features {
            listen,
            ..Features::default()
        },
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening,
    };
    let mut page = Page::default();
    page.open(room.clone());

    // A process with no decoder shows the file as a file.
    assert!(!look(&mut page, context(false, None)).1.contains_key("Play"));

    // A chosen sound keeps its name above and shows its size until it plays.
    let (texts, buttons) = look(&mut page, context(true, None));
    assert!(
        texts.iter().any(|t| t == "voice.ogg") && texts.iter().any(|t| t == "2 KiB"),
        "{texts:?}"
    );
    let play = buttons["Play"].clone();
    match page.event(context(true, None), Event::Press { id: play }) {
        Some(Effect::Listen(which, row)) => assert_eq!((which, row), (room.clone(), key.clone())),
        other => panic!("pressing play did {other:?}"),
    }

    let heard = Listening {
        row: key,
        playing: true,
        position_ms: 65_400,
        length_ms: Some(125_000),
        decoder: 1,
        decoded_all: false,
        asked: 0,
    };
    let (texts, buttons) = look(&mut page, context(true, Some(&heard)));
    assert!(buttons.contains_key("Pause") && !buttons.contains_key("Play"));
    assert!(texts.iter().any(|t| t == "1:05"), "{texts:?}");
}

#[test]
fn a_recorded_voice_message_carries_the_waveform_it_was_heard_with_and_fills_it_as_it_plays() {
    use peersus_api::elements::Node;
    let file = |bytes| Attachment {
        name: crate::ui::VOICE_NAME.into(),
        media_type: "audio/wav".into(),
        bytes,
        sha256: token(9),
        wave: None,
    };
    // 44 bytes of header and 7 seconds of one 16-bit channel at 16 kHz.
    assert_eq!(
        crate::ui::recorded_length(&file(44 + 7 * 32_000)),
        Some(7_000)
    );
    let chosen = Attachment {
        name: "song.wav".into(),
        ..file(44 + 7 * 32_000)
    };
    assert_eq!(crate::ui::recorded_length(&chosen), None);

    // The writer's levels, loud in the middle, become forty digits: the loudest of each part.
    let levels: Vec<u8> = (0..80)
        .map(|i| if (30..50).contains(&i) { 255 } else { 0 })
        .collect();
    let wave = crate::wire::wave(&levels).unwrap();
    assert_eq!(wave.len(), crate::wire::WAVE_BARS);
    assert_eq!(&wave[..15], "000000000000000");
    assert_eq!(&wave[15..25], "ffffffffff");
    assert_eq!(crate::wire::wave(&[]), None);
    // Only forty hexadecimal digits are a waveform a message may carry.
    let with = |wave: &str| Body {
        kind: "audio".into(),
        text: None,
        attachments: vec![Attachment {
            wave: Some(wave.into()),
            ..file(64)
        }],
        reply: None,
        sent: None,
    };
    assert!(with(&wave).valid());
    assert!(!with("f").valid());
    assert!(!with(&"g".repeat(crate::wire::WAVE_BARS)).valid());

    // Silence is the shortest bar, a loud step a tall one, and the places not yet played are faded.
    let places = |node: &Node| {
        let mut found = Vec::new();
        node.visit(&mut |n| {
            if let Node::Box {
                style, children, ..
            } = n
                && children.is_empty()
            {
                found.push((style.height, style.opacity.is_some()));
            }
        });
        found
    };
    use peersus_api::elements::Length::Px;
    let drawn = places(&crate::ui::spectrum(&[0, 15, 8], Some(1)));
    assert_eq!(drawn, [(Px(6), false), (Px(32), true), (Px(19), true)]);
    assert!(
        places(&crate::ui::spectrum(&[15; 3], None))
            .iter()
            .all(|(_, faded)| !faded)
    );

    // A message with no waveform gets one measured from the WAV this device holds: silence, then a loud half.
    let mut heard = Vec::new();
    heard.extend(std::iter::repeat_n(0i16, 800));
    heard.extend(std::iter::repeat_n(i16::MAX, 800));
    let measured = crate::ui::measure_wav(&crate::sdk::audio::wav(&heard)).unwrap();
    assert_eq!(measured.len(), crate::wire::WAVE_BARS);
    assert_eq!(&measured[..20], "0".repeat(20));
    assert_eq!(&measured[20..], "f".repeat(20));
    assert_eq!(crate::ui::measure_wav(b"not a sound"), None);
    assert_eq!(crate::ui::measure_wav(&crate::sdk::audio::wav(&[])), None);
    let mut waves = crate::ui::Waves::default();
    waves.made("asset/one".into(), Some(measured.clone()));
    waves.made("asset/two".into(), None);
    assert_eq!(waves.get("asset/one"), Some(measured.as_str()));
    assert_eq!(waves.get("asset/two"), None);
}

/// Run by hand (`CHAT_WAV=file cargo test measures_a_file -- --ignored --nocapture`): the waveform measured from a real file.
#[test]
#[ignore]
fn measures_a_file() {
    let Some(path) = std::env::var_os("CHAT_WAV") else {
        return;
    };
    println!(
        "wave {:?}",
        crate::ui::measure_wav(&std::fs::read(path).unwrap())
    );
}

#[test]
fn a_conversation_s_notification_word_names_it_back_and_is_an_identifier() {
    for room in [RoomKey::Direct(token(5)), RoomKey::Group(token(6))] {
        let word = room.namespace();
        assert!(peersus_api::name::valid(&word), "{word}");
        assert_eq!(RoomKey::try_from(word).ok(), Some(room));
    }
    assert!(RoomKey::try_from("room.7".to_owned()).is_err());
}

#[test]
fn a_reply_names_the_message_it_answers_and_both_devices_find_it_from_either_side() {
    fn row<'e>(engine: &'e Engine, text: &str) -> &'e Row {
        engine
            .data
            .rows
            .values()
            .find(|row| row.body.as_ref().and_then(|b| b.text.as_deref()) == Some(text))
            .unwrap()
    }
    fn answered<'e>(engine: &'e Engine, text: &str) -> Option<&'e str> {
        engine
            .replied(row(engine, text))
            .and_then(|row| row.body.as_ref()?.text.as_deref())
    }
    let (a, b) = (token(1), token(2));
    let (mut left, mut right) = (Engine::default(), Engine::default());
    left.set_route(b.clone(), Route::Ready);
    right.set_route(a.clone(), Route::Ready);
    let (to_right, to_left) = (RoomKey::Direct(b.clone()), RoomKey::Direct(a.clone()));
    left.queue(to_right.clone(), token(3), body("question"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());

    // The other device answers my message.
    let reply = Body {
        reply: Some(row(&right, "question").target()),
        ..body("answer")
    };
    right.queue(to_left, token(4), reply, None).unwrap();
    send(&mut right, &mut left, &a, &b, 2, Policy::default());
    assert_eq!(answered(&right, "answer"), Some("question"));
    assert_eq!(answered(&left, "answer"), Some("question"));

    // I answer my own message.
    let reply = Body {
        reply: Some(row(&left, "question").target()),
        ..body("and more")
    };
    left.queue(to_right, token(3), reply, None).unwrap();
    send(&mut left, &mut right, &b, &a, 3, Policy::default());
    assert_eq!(answered(&left, "and more"), Some("question"));
    assert_eq!(answered(&right, "and more"), Some("question"));

    // A reply that names no message is refused.
    let mut broken = body("broken");
    broken.reply = Some(Target {
        actor: Actor::Sender,
        id: Id {
            epoch: token(3),
            no: 0,
        },
    });
    assert!(!broken.valid());
}

#[test]
fn replies_sit_in_the_thread_of_the_message_they_answer_and_the_menu_starts_one() {
    use crate::ui::{Context, Features, Page, Thumbs};
    use peersus_api::elements::{Event, Node, Observe};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Seen {
        message: Option<String>,
        texts: Vec<String>,
        buttons: BTreeMap<String, String>,
    }
    fn walk(node: &Node, seen: &mut Seen) {
        match node {
            Node::Box {
                id,
                observe,
                children,
                ..
            } => {
                if observe.contains(&Observe::Visibility) && seen.message.is_none() {
                    seen.message.clone_from(id);
                }
                // A pressed box drawn with a picture is a control: its words, then the picture's name.
                if observe.contains(&Observe::Press)
                    && let Some(id) = id
                    && let Some(Node::Icon { name, .. }) = children
                        .iter()
                        .find(|child| matches!(child, Node::Icon { .. }))
                    && let Some(Node::Text { text, .. }) = children.first()
                {
                    seen.buttons.insert(format!("{text} {name}"), id.clone());
                }
                children.iter().for_each(|child| walk(child, seen));
            }
            Node::Column { children } | Node::Row { children } => {
                children.iter().for_each(|child| walk(child, seen));
            }
            Node::Interval { child, .. } => walk(child, seen),
            Node::Text { text, .. } => seen.texts.push(text.clone()),
            Node::Button { id, label, .. } => {
                seen.buttons.insert(label.clone(), id.clone());
            }
            _ => {}
        }
    }
    fn look(page: &mut Page, context: Context<'_>) -> Seen {
        let tree = Node::parse(&page.render(context, true)).unwrap();
        tree.validate().unwrap();
        let mut seen = Seen::default();
        walk(&tree, &mut seen);
        seen
    }

    // My question, then a later message of mine, then four answers from the other device: the first to the question, the
    // others to that answer (a reply to a reply is in the same thread).
    let (a, b) = (token(1), token(2));
    let (mut left, mut right) = (Engine::default(), Engine::default());
    left.set_route(b.clone(), Route::Ready);
    right.set_route(a.clone(), Route::Ready);
    for (n, text) in ["question", "later"].into_iter().enumerate() {
        left.queue(RoomKey::Direct(b.clone()), token(3), body(text), None)
            .unwrap();
        send(
            &mut left,
            &mut right,
            &b,
            &a,
            n as u64 + 1,
            Policy::default(),
        );
    }
    let mut answered = "question";
    for (n, text) in ["answer", "second", "third", "fourth"]
        .into_iter()
        .enumerate()
    {
        let target = right
            .data
            .rows
            .values()
            .find(|row| row.body.as_ref().and_then(|b| b.text.as_deref()) == Some(answered))
            .unwrap()
            .target();
        let reply = Body {
            reply: Some(target),
            ..body(text)
        };
        right
            .queue(RoomKey::Direct(a.clone()), token(4), reply, None)
            .unwrap();
        send(
            &mut right,
            &mut left,
            &a,
            &b,
            n as u64 + 10,
            Policy::default(),
        );
        answered = "answer";
    }

    let (directory, thumbs) = (BTreeMap::new(), Thumbs::default());
    let context = Context {
        engine: &left,
        directory: &directory,
        locale: Default::default(),
        features: Features {
            visibility: true,
            press: true,
            ..Features::default()
        },
        thumbs: &thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    };
    let mut page = Page::default();
    page.open(RoomKey::Direct(b.clone()));

    // The question comes after my later message, as recent as its newest reply, with its thread under it: "4 replies",
    // the replies in order, and "Add a reply…". The three that answer the first reply quote it; the first answers the
    // question right above and quotes nothing.
    let seen = look(&mut page, context);
    let at = |text: &str| seen.texts.iter().position(|t| t == text);
    let answer = seen.texts.iter().filter(|t| *t == "answer").count();
    assert!(
        at("later").is_some()
            && at("later") < at("question")
            && at("question") < at("answer")
            && at("answer") < at("second")
            && at("second") < at("third")
            && at("third") < at("fourth")
            && at("fourth") < at("Add a reply…")
            && answer == 4
            && at("You").is_none(),
        "{:?}",
        seen.texts
    );
    // Folding leaves only the count under the question; opening shows the thread again.
    let fold = seen.buttons["4 replies chevron-up"].clone();
    assert!(page.event(context, Event::Press { id: fold }).is_none());
    let folded = look(&mut page, context);
    assert!(
        !folded
            .texts
            .iter()
            .any(|t| t == "second" || t == "Add a reply…"),
        "{:?}",
        folded.texts
    );
    let open = folded.buttons["4 replies chevron-down"].clone();
    assert!(page.event(context, Event::Press { id: open }).is_none());
    assert!(look(&mut page, context).texts.iter().any(|t| t == "fourth"));

    // A long press offers to reply; the composer then shows what is answered.
    assert!(
        page.event(
            context,
            Event::Hold {
                id: seen.message.unwrap()
            }
        )
        .is_none()
    );
    let reply = look(&mut page, context).buttons["Reply"].clone();
    assert!(page.event(context, Event::Press { id: reply }).is_none());
    let composing = look(&mut page, context);
    assert!(composing.texts.iter().any(|t| t == "Replying to"));

    // Cancel sends the next message without the quote.
    let cancel = composing.buttons["Cancel"].clone();
    assert!(page.event(context, Event::Press { id: cancel }).is_none());
    assert!(page.replying.is_none());
    assert!(
        !look(&mut page, context)
            .texts
            .iter()
            .any(|t| t == "Replying to")
    );

    // A message sent while replying ends the reply.
    page.replying = Some(
        left.data
            .rows
            .values()
            .find(|r| !r.mine)
            .unwrap()
            .storage_key(),
    );
    assert!(
        look(&mut page, context)
            .texts
            .iter()
            .any(|t| t == "Replying to")
    );
    page.submitted(Ok(()));
    assert!(page.replying.is_none());
}

#[test]
fn a_message_past_the_order_bound_is_taken_at_the_bound_and_its_retry_is_the_same_message() {
    let (a, b) = (token(1), token(2));
    let room = RoomKey::Direct(b.clone());
    let mut left = Engine::default();
    let mut right = Engine::default();
    left.set_route(b.clone(), Route::Ready);
    left.queue(room.clone(), token(3), body("first"), None)
        .unwrap();
    send(&mut left, &mut right, &b, &a, 1, Policy::default());
    let start = right.data.rooms[&RoomKey::Direct(a.clone())].order;
    // The writer's order moved far, as it does after a message from someone this device has not heard from.
    left.data.rooms.get_mut(&room).unwrap().order += 1 << 30;
    left.queue(room.clone(), token(3), body("far ahead"), None)
        .unwrap();
    let offer = reserve(&mut left, &b, 2).unwrap();
    let take = |right: &mut Engine| {
        right
            .receive(
                &a,
                offer.packet.clone(),
                &offer.clear,
                2,
                Policy::default(),
                None,
            )
            .unwrap()
    };
    assert_eq!(take(&mut right), Verdict::Applied);
    let bound = start + (1 << 24);
    let kept = right
        .data
        .rows
        .values()
        .find(|row| row.body.as_ref().and_then(|b| b.text.as_deref()) == Some("far ahead"))
        .unwrap();
    assert_eq!(kept.order, bound);
    assert_eq!(right.data.rooms[&RoomKey::Direct(a.clone())].order, bound);
    // Sent again in a new packet (its answer lost), it is the message already kept at the bound, not a conflict.
    let mut again = offer.packet.clone();
    if let Packet::Mutation { key, .. } = &mut again {
        key.seq += 1;
    }
    assert_eq!(
        right
            .receive(&a, again, &offer.clear, 3, Policy::default(), None)
            .unwrap(),
        Verdict::Applied
    );
    assert_eq!(right.data.rows.len(), 2);
}

fn group_chat([a, b, c]: [&ScopeId; 3], [sa, sb, sc]: [&ScopeId; 3]) -> (RoomKey, [Engine; 3]) {
    let scope = token(50);
    let mut left = Engine::default();
    let mut middle = Engine::default();
    let mut right = Engine::default();
    let group = Group {
        id: scope.clone(),
        title: "Workshop".into(),
        creator: sa.clone(),
        roster: [(sa, "First"), (sb, "Second"), (sc, "Third")]
            .into_iter()
            .map(|(id, label)| Member {
                id: id.clone(),
                label: label.into(),
            })
            .collect(),
    };
    left.set_group_routes(
        scope.clone(),
        sa.clone(),
        [(b.clone(), sb.clone()), (c.clone(), sc.clone())].into(),
    );
    middle.set_group_routes(
        scope.clone(),
        sb.clone(),
        [(a.clone(), sa.clone()), (c.clone(), sc.clone())].into(),
    );
    right.set_group_routes(
        scope.clone(),
        sc.clone(),
        [(a.clone(), sa.clone()), (b.clone(), sb.clone())].into(),
    );
    let room = left.create_group(group, sa.clone()).unwrap();
    left.set_route(b.clone(), Route::Ready);
    left.set_route(c.clone(), Route::Ready);
    middle.set_route(a.clone(), Route::Ready);
    right.set_route(a.clone(), Route::Ready);
    right.set_route(b.clone(), Route::Ready);
    send(&mut left, &mut middle, b, a, 1, Policy::default());
    send(&mut left, &mut right, c, a, 1, Policy::default());
    (room, [left, middle, right])
}

fn request_clear(
    from: &mut Engine,
    to: &mut Engine,
    room: &RoomKey,
    source: &ScopeId,
    destination: &ScopeId,
    now: u64,
) {
    from.clear(room, true, false).unwrap();
    send(
        from,
        to,
        destination,
        source,
        now,
        Policy {
            delete: false,
            clear: true,
        },
    );
}

#[test]
fn a_group_message_still_owed_to_another_member_survives_one_member_s_clear() {
    let (a, b, c) = (token(1), token(2), token(3));
    let (sa, sb, sc) = (token(11), token(12), token(13));
    let (room, [mut left, mut middle, mut right]) = group_chat([&a, &b, &c], [&sa, &sb, &sc]);
    let id = left
        .queue(room.clone(), token(101), body("for everyone"), None)
        .unwrap();
    send(&mut left, &mut middle, &b, &a, 2, Policy::default());
    // The second member clears its history while the third has not received the message yet.
    request_clear(&mut middle, &mut left, &room, &b, &a, 3);
    // Kept while the third member waits for it, marked to go.
    let kept = left.data.rows.values().find(|row| row.key == id).unwrap();
    assert_eq!(kept.delivery[&sc], Delivery::Queued);
    assert!(kept.clearing);
    let key = kept.storage_key();
    let owed = left.data.jobs.clone();
    assert_eq!(
        left.react(&room, &key, Some("👍".into())),
        Err(Fault::Missing)
    );
    assert!(left.data.rows[&key].reactions.is_empty());
    assert!(left.data.jobs == owed);
    // The third member still gets it, and then the clear the second asked for is done.
    assert!(right.data.rows.is_empty());
    send(&mut left, &mut right, &c, &a, 5, Policy::default());
    assert!(right.data.rows.values().any(|row| row.key == id));
    assert!(!left.data.rows.values().any(|row| row.key == id));
}

#[test]
fn a_seen_receipt_finishes_a_deferred_clear_without_removing_other_owed_rows() {
    let (a, b, c) = (token(1), token(2), token(3));
    let (sa, sb, sc) = (token(11), token(12), token(13));
    let (room, [mut left, mut middle, mut right]) = group_chat([&a, &b, &c], [&sa, &sb, &sc]);
    let mut keys = Vec::new();
    for (now, text) in [(2, "receipt will arrive"), (3, "still owed")] {
        let id = left
            .queue(room.clone(), token(101), body(text), None)
            .unwrap();
        keys.push(
            left.data
                .rows
                .values()
                .find(|row| row.key == id)
                .unwrap()
                .storage_key(),
        );
        send(&mut left, &mut middle, &b, &a, now, Policy::default());
    }
    request_clear(&mut middle, &mut left, &room, &b, &a, 4);
    assert!(keys.iter().all(|key| left.data.rows[key].clearing));
    // The third member gets the first message, but the author has not got its delivery acknowledgement.
    let offered = reserve(&mut left, &c, 5).unwrap();
    assert_eq!(
        left.data.rows[&keys[0]].delivery[&sc],
        Delivery::Unconfirmed
    );
    assert_eq!(
        right.receive(
            &a,
            offered.packet,
            &offered.clear,
            5,
            Policy::default(),
            None
        ),
        Ok(Verdict::Applied)
    );
    let seen = right.data.rows.keys().next().unwrap().clone();
    right.observe_rows(&room, &[seen], true, true).unwrap();
    send(&mut right, &mut left, &a, &c, 6, Policy::default());

    assert!(!left.data.rows.contains_key(&keys[0]));
    assert!(left.data.rows[&keys[1]].body.is_some());
    assert_eq!(left.data.jobs.len(), 1);
}

#[test]
fn deleting_locally_finishes_a_deferred_clear_when_it_cancels_the_last_delivery() {
    let (a, b, c) = (token(1), token(2), token(3));
    let (sa, sb, sc) = (token(11), token(12), token(13));
    let (room, [mut left, mut middle, _]) = group_chat([&a, &b, &c], [&sa, &sb, &sc]);
    let id = left
        .queue(room.clone(), token(101), body("cancel this"), None)
        .unwrap();
    send(&mut left, &mut middle, &b, &a, 2, Policy::default());
    request_clear(&mut middle, &mut left, &room, &b, &a, 3);
    let row = left.data.rows.values().next().unwrap();
    assert!(row.clearing);
    assert_eq!(row.delivery[&sc], Delivery::Queued);

    left.delete(&room, &id, Delete::Local).unwrap();
    assert!(left.data.jobs.is_empty());
    assert!(left.data.rows.is_empty());
}

#[test]
fn a_remote_delete_finishes_a_deferred_clear_when_it_cancels_receipts_and_reactions() {
    let (a, b, c) = (token(1), token(2), token(3));
    let (sa, sb, sc) = (token(11), token(12), token(13));
    let (room, [mut left, mut middle, mut right]) = group_chat([&a, &b, &c], [&sa, &sb, &sc]);
    let id = left
        .queue(room.clone(), token(101), body("delete this"), None)
        .unwrap();
    send(&mut left, &mut middle, &b, &a, 2, Policy::default());
    send(&mut left, &mut right, &c, &a, 2, Policy::default());
    let key = middle.data.rows.keys().next().unwrap().clone();
    middle
        .observe_rows(&room, std::slice::from_ref(&key), true, true)
        .unwrap();
    middle.react(&room, &key, Some("👍".into())).unwrap();
    request_clear(&mut right, &mut middle, &room, &c, &b, 3);
    assert!(middle.data.rows[&key].clearing);
    assert_eq!(middle.data.jobs.len(), 2);
    assert!(middle.data.jobs.values().all(|job| job.to == sa));

    left.delete(&room, &id, Delete::Everyone).unwrap();
    send(
        &mut left,
        &mut middle,
        &b,
        &a,
        4,
        Policy {
            delete: true,
            clear: false,
        },
    );
    assert!(middle.data.jobs.is_empty());
    assert!(!middle.data.rows.contains_key(&key));
}

#[test]
fn a_long_chain_of_replies_stays_in_the_thread_of_its_first_message() {
    let b = token(2);
    let room = RoomKey::Direct(b.clone());
    let mut chat = Engine::default();
    chat.queue(room.clone(), token(3), body("0"), None).unwrap();
    let row = |chat: &Engine, text: &str| {
        chat.data
            .rows
            .values()
            .find(|row| row.body.as_ref().and_then(|b| b.text.as_deref()) == Some(text))
            .unwrap()
            .clone()
    };
    for n in 1..=20 {
        let reply = Body {
            reply: Some(row(&chat, &(n - 1).to_string()).target()),
            ..body(&n.to_string())
        };
        chat.queue(room.clone(), token(3), reply, None).unwrap();
    }
    let last = row(&chat, "20");
    let root = chat.root(&last).unwrap();
    assert_eq!(
        root.body.as_ref().and_then(|b| b.text.as_deref()),
        Some("0")
    );
    assert!(chat.root(&row(&chat, "0")).is_none());
}

#[test]
fn every_older_message_of_a_conversation_too_long_for_one_page_is_reached_and_the_newest_come_back()
{
    use crate::ui::{Context, Features, Page, Thumbs};
    use peersus_api::elements::{Event, Node};
    use std::collections::BTreeMap;

    const COUNT: usize = 100;
    // Messages that fill the text budget first and then the page's byte bound (quotes take two bytes on the wire for
    // one of text), of one size or of several; `same` when every message is as large.
    let shapes: [(&str, fn(usize) -> String, bool); 6] = [
        ("words", |_| "word ".repeat(196), true),
        // Short enough that [`ROWS`] of them fit, too long for twice as many.
        ("short", |_| "x".repeat(200), true),
        ("medium", |_| "x".repeat(450), true),
        ("quotes", |_| "\"".repeat(900), true),
        ("quotes, shorter", |_| "\"".repeat(700), true),
        ("mixed", |n| "\"".repeat([40, 990, 300, 700][n % 4]), false),
    ];
    for (shape, filler, same) in shapes {
        let b = token(2);
        let room = RoomKey::Direct(b.clone());
        let mut chat = Engine::default();
        for n in 0..COUNT {
            let text = format!("m{n} {}", filler(n));
            chat.queue(room.clone(), token(3), body(&text), None)
                .unwrap();
            // Only the page is under test: what waits to be sent stays within its quota.
            chat.data.jobs.clear();
        }
        let (directory, thumbs) = (BTreeMap::new(), Thumbs::default());
        let context = Context {
            engine: &chat,
            directory: &directory,
            locale: Default::default(),
            features: Features::default(),
            thumbs: &thumbs,
            waves: &crate::ui::NO_WAVES,
            listening: None,
        };
        let shown = |page: &mut Page| {
            let tree = Node::parse(&page.render(context, true)).unwrap();
            tree.validate().unwrap();
            let mut numbers = BTreeSet::new();
            let mut buttons = BTreeSet::new();
            tree.visit(&mut |node| match node {
                Node::Text { text, .. } => {
                    if let Some(n) = text
                        .strip_prefix('m')
                        .and_then(|rest| rest.split(' ').next())
                        .and_then(|n| n.parse::<usize>().ok())
                    {
                        numbers.insert(n);
                    }
                }
                Node::Button { id, .. } => {
                    buttons.insert(id.clone());
                }
                _ => {}
            });
            (numbers, buttons)
        };
        let mut page = Page::default();
        page.open(room.clone());
        let (mut numbers, mut buttons) = shown(&mut page);
        assert!(
            numbers.contains(&(COUNT - 1)) && !numbers.contains(&0),
            "{shape}: {numbers:?}"
        );
        let mut seen = numbers.clone();
        let mut presses = 0;
        while buttons.contains("older") {
            let (oldest, count) = (*numbers.first().unwrap(), numbers.len());
            assert!(
                page.event(context, Event::Press { id: "older".into() })
                    .is_none()
            );
            (numbers, buttons) = shown(&mut page);
            // Each press shows older messages, and, where they are all as large, no fewer of them.
            assert!(
                *numbers.first().unwrap() < oldest,
                "{shape}: {oldest} → {numbers:?}"
            );
            assert!(
                !same || numbers.len() >= count.min(oldest),
                "{shape}: {count} → {numbers:?}"
            );
            seen.extend(&numbers);
            presses += 1;
            assert!(presses < COUNT, "{shape}: older messages never end");
        }
        assert_eq!(
            seen,
            (0..COUNT).collect(),
            "{shape}: every message is reached"
        );
        // Away from the newest messages, one press brings them back.
        assert!(buttons.contains("newer"), "{shape}");
        assert!(
            page.event(context, Event::Press { id: "newer".into() })
                .is_none()
        );
        let (numbers, buttons) = shown(&mut page);
        assert!(
            numbers.contains(&(COUNT - 1)) && !buttons.contains("newer"),
            "{shape}"
        );
    }
}

/// Three devices in one group. Its creator reaches the other two itself; those two are not paired with each other, so each
/// reaches the other only through the creator. Every device has its key, and the creator passed the keys on.
pub(crate) struct Bridged {
    pub room: RoomKey,
    pub scope: ScopeId,
    /// The devices, as the others name them: first, creator, third.
    pub devices: [ScopeId; 3],
    pub members: [ScopeId; 3],
    pub first: Engine,
    pub creator: Engine,
    pub third: Engine,
}
pub(crate) fn bridged() -> Bridged {
    let (a, b, c) = (token(1), token(2), token(3));
    let (sa, sb, sc, scope) = (token(11), token(12), token(13), token(50));
    let (mut first, mut creator, mut third) =
        (Engine::default(), Engine::default(), Engine::default());
    first.set_group_routes(scope.clone(), sa.clone(), [(b.clone(), sb.clone())].into());
    creator.set_group_routes(
        scope.clone(),
        sb.clone(),
        [(a.clone(), sa.clone()), (c.clone(), sc.clone())].into(),
    );
    third.set_group_routes(scope.clone(), sc.clone(), [(b.clone(), sb.clone())].into());
    let room = creator
        .create_group(
            Group {
                id: scope.clone(),
                title: "Workshop".into(),
                creator: sb.clone(),
                roster: [(&sa, "First"), (&sb, "Second"), (&sc, "Third")]
                    .into_iter()
                    .map(|(id, label)| Member {
                        id: id.clone(),
                        label: label.into(),
                    })
                    .collect(),
            },
            sb.clone(),
        )
        .unwrap();
    first.set_route(b.clone(), Route::Ready);
    third.set_route(b.clone(), Route::Ready);
    creator.set_route(a.clone(), Route::Ready);
    creator.set_route(c.clone(), Route::Ready);
    send(&mut creator, &mut first, &a, &b, 1, Policy::default());
    send(&mut creator, &mut third, &c, &b, 1, Policy::default());
    first.adopt_key(&scope, token(901)).unwrap();
    creator.adopt_key(&scope, token(902)).unwrap();
    third.adopt_key(&scope, token(903)).unwrap();
    Bridged {
        room,
        scope,
        devices: [a, b, c],
        members: [sa, sb, sc],
        first,
        creator,
        third,
    }
}
impl Bridged {
    /// Each of the two tells the creator its key, and the creator passes on what it then knows.
    pub(crate) fn keyed(mut self) -> Self {
        let [a, b, c] = self.devices.clone();
        send(
            &mut self.first,
            &mut self.creator,
            &b,
            &a,
            2,
            Policy::default(),
        );
        send(
            &mut self.third,
            &mut self.creator,
            &b,
            &c,
            2,
            Policy::default(),
        );
        send(
            &mut self.creator,
            &mut self.first,
            &a,
            &b,
            3,
            Policy::default(),
        );
        send(
            &mut self.creator,
            &mut self.third,
            &c,
            &b,
            3,
            Policy::default(),
        );
        self.first.set_route(self.members[2].clone(), Route::Ready);
        self.third.set_route(self.members[0].clone(), Route::Ready);
        self
    }
}

#[test]
fn a_member_reaches_one_it_is_not_paired_with_through_a_member_paired_with_both() {
    let mut g = bridged().keyed();
    let [a, b, c] = g.devices.clone();
    let [sa, _, sc] = g.members.clone();
    // Only the two that are not paired name each other as reached through someone; the creator names nobody so.
    assert_eq!(g.first.relayed_peers(), vec![(sc.clone(), g.scope.clone())]);
    assert_eq!(g.third.relayed_peers(), vec![(sa.clone(), g.scope.clone())]);
    assert!(g.creator.relayed_peers().is_empty());
    assert_eq!(g.first.relays(&g.scope, &sc), vec![b.clone()]);
    // Each knows the other's key as that device made it, though it never heard it from that device.
    assert_eq!(
        g.first.data.rooms[&g.room].keys[&sc],
        g.third.data.rooms[&g.room].keys[&sc]
    );
    let id = g
        .first
        .queue(g.room.clone(), token(101), body("across"), None)
        .unwrap();
    let offer = reserve(&mut g.first, &sc, 10).unwrap();
    let inner = encode(&offer.packet, &offer.clear).unwrap();
    let sealed = g.first.relay_seal(&g.scope, &sc, &inner).unwrap();
    let relayed = relay_decode(&sealed).unwrap();
    // The creator hands it to the third device, having read nothing of it.
    assert_eq!(g.creator.relay_for(&a, &relayed, 10), Ok(c.clone()));
    assert!(g.creator.data.rows.is_empty());
    g.third.relay_accept(&b, &relayed).unwrap();
    let (packet, payload) = relay_inner(&relayed).unwrap();
    let verdict = g
        .third
        .receive(&sa, packet, payload, 10, Policy::default(), None)
        .unwrap();
    assert_eq!(verdict, Verdict::Applied);
    let row = g.third.data.rows.values().next().unwrap();
    assert_eq!(row.key, id);
    // It is the first member's message there, not the creator's it came through.
    assert_eq!(row.member.as_ref(), Some(&sa));
    // The answer comes back the same way, and only then is the message delivered for its writer.
    assert_eq!(
        g.first.data.rows.values().next().unwrap().delivery[&sc],
        Delivery::Unconfirmed
    );
    let back = encode(
        &Packet::Result {
            key: offer.key.clone(),
            verdict,
        },
        &[],
    )
    .unwrap();
    let sealed = g.third.relay_seal(&g.scope, &sa, &back).unwrap();
    let relayed = relay_decode(&sealed).unwrap();
    assert_eq!(g.creator.relay_for(&c, &relayed, 11), Ok(a.clone()));
    g.first.relay_accept(&b, &relayed).unwrap();
    let (packet, payload) = relay_inner(&relayed).unwrap();
    g.first
        .receive(&sc, packet, payload, 11, Policy::default(), None)
        .unwrap();
    assert_eq!(
        g.first.data.rows.values().next().unwrap().delivery[&sc],
        Delivery::Sent
    );
}

#[test]
fn what_comes_through_another_member_is_taken_only_as_its_writer_signed_it() {
    let mut g = bridged().keyed();
    let [_, b, _] = g.devices.clone();
    let [sa, sb, sc] = g.members.clone();
    g.first
        .queue(g.room.clone(), token(101), body("across"), None)
        .unwrap();
    let offer = reserve(&mut g.first, &sc, 10).unwrap();
    let inner = encode(&offer.packet, &offer.clear).unwrap();
    let sealed = g.first.relay_seal(&g.scope, &sc, &inner).unwrap();
    g.third
        .relay_accept(&b, &relay_decode(&sealed).unwrap())
        .unwrap();
    // One changed byte of the message, of who it is for or of who wrote it, and it is refused.
    for at in [sealed.len() - 1, 4 + 64 + 31, 4 + 32 + 31, 4 + 31, 4 + 96] {
        let mut changed = sealed.clone();
        changed[at] ^= 1;
        let refused = relay_decode(&changed).and_then(|relayed| g.third.relay_accept(&b, &relayed));
        assert!(refused.is_err(), "byte {at}");
    }
    // The member in between writes one of its own and names the first member as its writer.
    let mut forged = g.creator.relay_seal(&g.scope, &sc, &inner).unwrap();
    forged[36..68].copy_from_slice(&raw(&sa));
    assert_eq!(
        g.third.relay_accept(&b, &relay_decode(&forged).unwrap()),
        Err(Fault::Invalid)
    );
    // A member this device reaches itself is not also taken through itself.
    let own = g.creator.relay_seal(&g.scope, &sc, &inner).unwrap();
    assert_eq!(relay_decode(&own).unwrap().from, sb);
    assert_eq!(
        g.third.relay_accept(&b, &relay_decode(&own).unwrap()),
        Err(Fault::Invalid)
    );
    // What was written for the third member is not taken by the creator as its own.
    assert_eq!(
        g.creator
            .relay_accept(&token(1), &relay_decode(&sealed).unwrap()),
        Err(Fault::Invalid)
    );
    // A frame that came through someone is never inside another: the signature is good and it is still refused.
    let nested = g.first.relay_seal(&g.scope, &sc, &sealed).unwrap();
    let nested = relay_decode(&nested).unwrap();
    g.third.relay_accept(&b, &nested).unwrap();
    assert!(relay_inner(&nested).is_err());
    // Nor a frame about another group or a conversation of two, nor one that says who is in the group or whose key is whose.
    let Packet::Mutation { key, change, .. } = offer.packet.clone() else {
        panic!("a message is a change");
    };
    let keys = Op::Keys {
        keys: vec![MemberKey {
            id: sa.clone(),
            key: token(77),
        }],
    };
    // In a conversation of two a message carries no signature: only a group's messages are signed.
    let unsigned = match change.clone() {
        Op::Message {
            id, order, body, ..
        } => Op::Message {
            id,
            order,
            body,
            seal: None,
            writer: None,
        },
        other => other,
    };
    for (scope, change) in [
        (Scope::Group(token(51)), change.clone()),
        (Scope::Direct, unsigned),
        (Scope::Group(g.scope.clone()), keys.clone()),
        (Scope::Group(g.scope.clone()), Op::Key { key: token(77) }),
        (
            Scope::Group(g.scope.clone()),
            Op::Define {
                group: g.third.data.rooms[&g.room].group.clone().unwrap(),
            },
        ),
    ] {
        let packet = Packet::Mutation {
            key: key.clone(),
            scope,
            change,
        };
        let inner = encode(&packet, &[]).unwrap();
        let sealed = g.first.relay_seal(&g.scope, &sc, &inner).unwrap();
        let relayed = relay_decode(&sealed).unwrap();
        g.third.relay_accept(&b, &relayed).unwrap();
        assert!(relay_inner(&relayed).is_err());
    }
    // And were one applied all the same, the device itself refuses a key list that did not come from the creator itself.
    let verdict = g
        .third
        .receive(
            &sa,
            Packet::Mutation {
                key: key.clone(),
                scope: Scope::Group(g.scope.clone()),
                change: keys,
            },
            &[],
            10,
            Policy::default(),
            None,
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Invalid);
    assert_eq!(
        g.third.data.rooms[&g.room].keys[&sa],
        g.first.data.rooms[&g.room].keys[&sa]
    );
}

#[test]
fn nothing_is_taken_through_another_member_before_the_creator_passed_the_writer_s_key_on() {
    let g = bridged();
    let [_, b, _] = g.devices.clone();
    let [_, _, sc] = g.members.clone();
    // The third device has the group and its own key, and has heard nobody else's yet.
    let sealed = g.first.relay_seal(&g.scope, &sc, b"anything").unwrap();
    assert_eq!(
        g.third.relay_accept(&b, &relay_decode(&sealed).unwrap()),
        Err(Fault::Missing)
    );
    // Nor does the first name the third as reached through anyone while it does not know its key.
    assert!(g.first.relayed_peers().is_empty());
}

#[test]
fn a_member_reached_only_through_another_may_not_delete_or_clear_here() {
    let mut g = bridged().keyed();
    let [sa, _, sc] = g.members.clone();
    let id = g
        .first
        .queue(g.room.clone(), token(101), body("across"), None)
        .unwrap();
    let offer = reserve(&mut g.first, &sc, 10).unwrap();
    g.third
        .receive(&sa, offer.packet.clone(), &[], 10, Policy::default(), None)
        .unwrap();
    let Packet::Mutation { key, scope, .. } = offer.packet else {
        panic!("a message is a change");
    };
    // The page gives such a member no settings of a device, so the runner applies what it sends with nothing allowed.
    let verdict = g
        .third
        .receive(
            &sa,
            Packet::Mutation {
                key: Key {
                    seq: key.seq + 1,
                    operation: key.operation + 1,
                    ..key
                },
                scope,
                change: Op::Delete {
                    id,
                    sig: None,
                    writer: None,
                },
            },
            &[],
            11,
            Policy::default(),
            None,
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Declined);
    assert!(g.third.data.rows.values().next().unwrap().body.is_some());
}

#[test]
fn a_member_s_new_key_is_taken_only_from_that_member_and_passed_on_by_the_creator_alone() {
    let mut g = bridged().keyed();
    let [a, b, _] = g.devices.clone();
    let [sa, _, sc] = g.members.clone();
    // A key that is a valid point and is not the one the first member said: the third member's.
    let other = g.creator.data.rooms[&g.room].keys[&sc].clone();
    assert_ne!(other, g.creator.data.rooms[&g.room].keys[&sa]);
    let epoch = g.first.lane_epoch(&b).unwrap().clone();
    let again = |seq, change| Packet::Mutation {
        key: Key {
            epoch: epoch.clone(),
            seq,
            operation: seq,
        },
        scope: Scope::Group(g.scope.clone()),
        change,
    };
    // A member that is not the creator passes a key list on: refused by the creator, and nothing changes.
    let before = g.creator.data.rooms[&g.room].keys.clone();
    let verdict = g
        .creator
        .receive(
            &a,
            again(
                50,
                Op::Keys {
                    keys: vec![MemberKey {
                        id: sa.clone(),
                        key: other.clone(),
                    }],
                },
            ),
            &[],
            20,
            Policy::default(),
            None,
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Invalid);
    assert_eq!(g.creator.data.rooms[&g.room].keys, before);
    // The member itself, over its own link, says the key it signs with now (it lost the one it had): the creator takes
    // it and owes every other member the keys again.
    let owed = |g: &Bridged| {
        g.creator
            .data
            .jobs
            .values()
            .filter(|job| job.to == sc)
            .count()
    };
    let owed_before = owed(&g);
    let verdict = g
        .creator
        .receive(
            &a,
            again(51, Op::Key { key: other.clone() }),
            &[],
            21,
            Policy::default(),
            None,
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Applied);
    assert_eq!(g.creator.data.rooms[&g.room].keys[&sa], other);
    assert!(
        owed(&g) > owed_before,
        "the other members are not told the new key"
    );
}

#[test]
fn a_member_passes_on_only_between_members_of_its_group_that_it_reaches() {
    let mut g = bridged().keyed();
    let [a, _, c] = g.devices.clone();
    let [_, _, sc] = g.members.clone();
    let sealed = g.first.relay_seal(&g.scope, &sc, b"anything").unwrap();
    let relayed = relay_decode(&sealed).unwrap();
    // Handed in by a device that is not the one its writer is reached at.
    assert_eq!(g.creator.relay_for(&c, &relayed, 10), Err(Fault::Invalid));
    // For a member that is not there now: said at once, nothing is held for later.
    g.creator.set_route(c.clone(), Route::Offline);
    assert_eq!(g.creator.relay_for(&a, &relayed, 10), Err(Fault::Missing));
    g.creator.set_route(c.clone(), Route::Ready);
    // And only so much of it: a member that floods is refused, as it is for what it sends this device itself.
    let passed = (0..500)
        .filter(|_| g.creator.relay_for(&a, &relayed, 10).is_ok())
        .count();
    assert!((1..500).contains(&passed), "{passed}");
    // A device that is in no such group passes nothing on.
    assert_eq!(
        Engine::default().relay_for(&a, &relayed, 10),
        Err(Fault::Missing)
    );
}

#[test]
fn leaving_a_group_gives_back_the_lanes_of_the_members_reached_through_another() {
    let mut g = bridged().keyed();
    let [_, _, sc] = g.members.clone();
    g.first
        .queue(
            g.room.clone(),
            token(101),
            Body::text("across".into()),
            None,
        )
        .unwrap();
    g.first.next(&sc, 10, token(750)).unwrap().unwrap();
    assert!(g.first.data.lanes.contains_key(&sc));
    // Everything of the group deleted here: nothing is sent on that lane again, so its slot is free for another.
    g.first.clear(&g.room, false, true).unwrap();
    assert!(!g.first.data.lanes.contains_key(&sc));
}

#[test]
fn a_new_key_the_creator_has_no_room_to_pass_on_is_not_kept_and_is_said_again() {
    let mut g = bridged().keyed();
    let [a, b, _] = g.devices.clone();
    let [sa, _, sc] = g.members.clone();
    let said = g.creator.data.rooms[&g.room].keys[&sa].clone();
    let other = g.creator.data.rooms[&g.room].keys[&sc].clone();
    // The creator owes the third member all it may be owed, what is kept for control work included.
    let room = g.room.clone();
    g.creator.fill_outbox_for(&room, &sc);
    let epoch = g.first.lane_epoch(&b).unwrap().clone();
    let key = Packet::Mutation {
        key: Key {
            epoch,
            seq: 60,
            operation: 60,
        },
        scope: Scope::Group(g.scope.clone()),
        change: Op::Key { key: other.clone() },
    };
    let verdict = g
        .creator
        .receive(&a, key, &[], 30, Policy::default(), None)
        .unwrap();
    // Not taken while the others cannot be told: the old key stands and the member is asked to say it again.
    assert_eq!(verdict, Verdict::Unknown);
    assert!(!verdict.terminal());
    assert_eq!(g.creator.data.rooms[&g.room].keys[&sa], said);
}

/// Three devices in one group, each paired with the other two. Every device has its key and knows the others'.
struct Meshed {
    room: RoomKey,
    scope: ScopeId,
    /// The devices, as the others name them: first, creator, third.
    devices: [ScopeId; 3],
    members: [ScopeId; 3],
    first: Engine,
    creator: Engine,
    third: Engine,
}
fn meshed() -> Meshed {
    let (a, b, c) = (token(1), token(2), token(3));
    let (sa, sb, sc, scope) = (token(11), token(12), token(13), token(50));
    let (mut first, mut creator, mut third) =
        (Engine::default(), Engine::default(), Engine::default());
    first.set_group_routes(
        scope.clone(),
        sa.clone(),
        [(b.clone(), sb.clone()), (c.clone(), sc.clone())].into(),
    );
    creator.set_group_routes(
        scope.clone(),
        sb.clone(),
        [(a.clone(), sa.clone()), (c.clone(), sc.clone())].into(),
    );
    third.set_group_routes(
        scope.clone(),
        sc.clone(),
        [(a.clone(), sa.clone()), (b.clone(), sb.clone())].into(),
    );
    let room = creator
        .create_group(
            Group {
                id: scope.clone(),
                title: "Workshop".into(),
                creator: sb.clone(),
                roster: [(&sa, "First"), (&sb, "Second"), (&sc, "Third")]
                    .into_iter()
                    .map(|(id, label)| Member {
                        id: id.clone(),
                        label: label.into(),
                    })
                    .collect(),
            },
            sb.clone(),
        )
        .unwrap();
    for (engine, others) in [
        (&mut first, [&b, &c]),
        (&mut creator, [&a, &c]),
        (&mut third, [&a, &b]),
    ] {
        for other in others {
            engine.set_route(other.clone(), Route::Ready);
        }
    }
    send(&mut creator, &mut first, &a, &b, 1, Policy::default());
    send(&mut creator, &mut third, &c, &b, 1, Policy::default());
    first.adopt_key(&scope, token(901)).unwrap();
    creator.adopt_key(&scope, token(902)).unwrap();
    third.adopt_key(&scope, token(903)).unwrap();
    send(&mut first, &mut creator, &b, &a, 2, Policy::default());
    send(&mut third, &mut creator, &b, &c, 2, Policy::default());
    send(&mut creator, &mut first, &a, &b, 3, Policy::default());
    send(&mut creator, &mut third, &c, &b, 3, Policy::default());
    for engine in [&mut first, &mut creator, &mut third] {
        engine.offer_turns();
    }
    Meshed {
        room,
        scope,
        devices: [a, b, c],
        members: [sa, sb, sc],
        first,
        creator,
        third,
    }
}
/// `peer` goes from `engine`'s reach or comes back into it, as the runner says it after it looked.
fn turn(engine: &mut Engine, peer: &ScopeId, here: bool) {
    engine.set_route(
        peer.clone(),
        if here { Route::Ready } else { Route::Offline },
    );
    engine.offer_turns();
}
/// As `send`, with the frame put on the wire and read back, as between two devices.
fn send_wired(
    from: &mut Engine,
    to: &mut Engine,
    destination: &ScopeId,
    source: &ScopeId,
    now: u64,
    policy: Policy,
) -> Offer {
    let offer = reserve(from, destination, now).unwrap();
    let frame = encode(&offer.packet, &offer.clear).unwrap();
    let (packet, payload) = decode(&frame).unwrap();
    let answer = to
        .receive(source, packet, payload, now, policy, None)
        .unwrap();
    from.answer(destination, offer.key.clone(), answer, now)
        .unwrap();
    offer
}
/// The frame after `key` on its lane, carrying `change`.
fn following(key: &Key, by: u64, scope: &ScopeId, change: Op) -> Packet {
    Packet::Mutation {
        key: Key {
            seq: key.seq + by,
            operation: key.operation + by,
            ..key.clone()
        },
        scope: Scope::Group(scope.clone()),
        change,
    }
}

#[test]
fn a_member_gives_what_it_holds_to_one_that_was_away_once_the_writer_has_gone() {
    let mut g = meshed();
    let [a, b, c] = g.devices.clone();
    let [sa, _, sc] = g.members.clone();
    // The third device is away when the first writes; the creator gets the message.
    turn(&mut g.first, &c, false);
    turn(&mut g.creator, &c, false);
    turn(&mut g.third, &a, false);
    let id = g
        .first
        .queue(
            g.room.clone(),
            token(101),
            body("while you were away"),
            None,
        )
        .unwrap();
    send_wired(&mut g.first, &mut g.creator, &b, &a, 10, Policy::default());
    assert_eq!(
        g.first.data.rows.values().next().unwrap().delivery[&sc],
        Delivery::Queued
    );
    // The writer goes, then the third device comes: the creator tells it what it holds.
    turn(&mut g.creator, &a, false);
    assert!(reserve(&mut g.creator, &c, 19).is_none());
    turn(&mut g.creator, &c, true);
    let have = send_wired(&mut g.creator, &mut g.third, &c, &b, 20, Policy::default());
    assert!(matches!(
        have.packet,
        Packet::Mutation {
            change: Op::Have { count: 1, gone: 0 },
            ..
        }
    ));
    // The third device asks for it, and is given it as the first member's.
    let want = send_wired(&mut g.third, &mut g.creator, &b, &c, 21, Policy::default());
    assert!(matches!(
        want.packet,
        Packet::Mutation {
            change: Op::Want { count: 1 },
            ..
        }
    ));
    let hand = send_wired(&mut g.creator, &mut g.third, &c, &b, 22, Policy::default());
    assert!(matches!(
        &hand.packet,
        Packet::Mutation {
            change: Op::Message {
                writer: Some(writer),
                seal: Some(_),
                ..
            },
            ..
        } if writer == &sa
    ));
    let row = g.third.data.rows.values().next().unwrap();
    assert_eq!(row.key, id);
    assert_eq!(row.member.as_ref(), Some(&sa));
    assert_eq!(
        row.body.as_ref().and_then(|body| body.text.as_deref()),
        Some("while you were away")
    );
    // Told again what there is, it asks for nothing more, and the creator owes it nothing more.
    let again = send_wired(&mut g.creator, &mut g.third, &c, &b, 23, Policy::default());
    assert!(matches!(
        again.packet,
        Packet::Mutation {
            change: Op::Have { .. },
            ..
        }
    ));
    assert!(reserve(&mut g.third, &b, 24).is_none());
    assert!(reserve(&mut g.creator, &c, 24).is_none());
    // The writer comes back with the message still to send: it is there already, and counts as delivered.
    turn(&mut g.first, &c, true);
    turn(&mut g.third, &a, true);
    send_wired(&mut g.first, &mut g.third, &c, &a, 30, Policy::default());
    assert_eq!(
        g.first.data.rows.values().next().unwrap().delivery[&sc],
        Delivery::Sent
    );
    assert_eq!(g.third.data.rows.len(), 1);
}

#[test]
fn a_group_mapping_found_again_tells_the_members_reached_again_what_this_device_holds() {
    let mut g = meshed();
    let [a, b, c] = g.devices.clone();
    let [sa, sb, sc] = g.members.clone();
    turn(&mut g.first, &c, false);
    g.first
        .queue(g.room.clone(), token(101), body("held"), None)
        .unwrap();
    send_wired(&mut g.first, &mut g.creator, &b, &a, 10, Policy::default());
    assert!(reserve(&mut g.creator, &c, 11).is_none());
    let map: std::collections::BTreeMap<ScopeId, ScopeId> = [(a, sa), (c.clone(), sc)].into();
    // Mapped again as it was: nobody came.
    g.creator
        .set_group_routes(g.scope.clone(), sb.clone(), map.clone());
    assert!(!g.creator.turned());
    // The mapping failed once and was let go while the third device stayed ready: found again, the third device is told
    // what the creator holds, as when it came.
    g.creator.clear_group_routes(&g.scope);
    g.creator.offer_turns();
    g.creator.set_group_routes(g.scope.clone(), sb, map);
    assert!(g.creator.turned());
    g.creator.offer_turns();
    assert!(matches!(
        reserve(&mut g.creator, &c, 12).unwrap().packet,
        Packet::Mutation {
            change: Op::Have { count: 1, gone: 0 },
            ..
        }
    ));
}

#[test]
fn a_message_taken_back_while_it_was_being_given_is_told_under_a_key_of_its_own() {
    let mut g = meshed();
    let [a, b, c] = g.devices.clone();
    turn(&mut g.first, &c, false);
    turn(&mut g.creator, &c, false);
    turn(&mut g.third, &a, false);
    let id = g
        .first
        .queue(g.room.clone(), token(101), body("soon taken back"), None)
        .unwrap();
    send_wired(&mut g.first, &mut g.creator, &b, &a, 10, Policy::default());
    turn(&mut g.creator, &c, true);
    send_wired(&mut g.creator, &mut g.third, &c, &b, 20, Policy::default());
    send_wired(&mut g.third, &mut g.creator, &b, &c, 21, Policy::default());
    // The message is given and taken, and the answer is lost on its way back.
    let hand = reserve(&mut g.creator, &c, 22).unwrap();
    assert!(matches!(
        hand.packet,
        Packet::Mutation {
            change: Op::Message { .. },
            ..
        }
    ));
    let frame = encode(&hand.packet, &hand.clear).unwrap();
    let (packet, payload) = decode(&frame).unwrap();
    let taken = g
        .third
        .receive(&b, packet, payload, 22, Policy::default(), None)
        .unwrap();
    assert_eq!(taken, Verdict::Applied);
    // Its writer takes it back and the creator hears it: what it then gives the third device is the withdrawal, under a
    // key the third device has not answered for the message.
    g.first.delete(&g.room, &id, Delete::Everyone).unwrap();
    let allowed = Policy {
        delete: true,
        clear: false,
    };
    send_wired(&mut g.first, &mut g.creator, &b, &a, 30, allowed);
    let word = reserve(&mut g.creator, &c, 31).unwrap();
    assert!(matches!(
        word.packet,
        Packet::Mutation {
            change: Op::Delete { sig: Some(_), .. },
            ..
        }
    ));
    assert_ne!(word.key, hand.key);
    // The third device takes the withdrawal itself, not the answer it gave the message: it gives the message to no one.
    let frame = encode(&word.packet, &word.clear).unwrap();
    let (packet, payload) = decode(&frame).unwrap();
    let heard = g
        .third
        .receive(&b, packet, payload, 31, Policy::default(), None)
        .unwrap();
    assert_eq!(heard, Verdict::Applied);
    assert!(g.third.data.rows.values().next().unwrap().unsaid.is_some());
}

#[test]
fn what_a_member_holds_of_a_writer_whose_key_has_not_come_is_asked_for_when_it_comes() {
    let mut g = meshed();
    let [a, b, c] = g.devices.clone();
    let [sa, ..] = g.members.clone();
    turn(&mut g.first, &c, false);
    turn(&mut g.creator, &c, false);
    turn(&mut g.third, &a, false);
    g.first
        .queue(g.room.clone(), token(101), body("before the key"), None)
        .unwrap();
    send_wired(&mut g.first, &mut g.creator, &b, &a, 10, Policy::default());
    // The third device does not know the first member's key yet when the creator says what it holds: nothing is asked.
    let key = g
        .third
        .data
        .rooms
        .get_mut(&g.room)
        .unwrap()
        .keys
        .remove(&sa)
        .unwrap();
    turn(&mut g.creator, &c, true);
    let have = send_wired(&mut g.creator, &mut g.third, &c, &b, 20, Policy::default());
    assert!(reserve(&mut g.third, &b, 21).is_none());
    // The key comes from the creator: the message is asked for then, from the member that said it holds it.
    let keys = Op::Keys {
        keys: vec![crate::wire::MemberKey { id: sa, key }],
    };
    let verdict = g
        .third
        .receive(
            &b,
            following(&have.key, 1, &g.scope, keys),
            &[],
            22,
            Policy::default(),
            None,
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Applied);
    assert!(matches!(
        reserve(&mut g.third, &b, 23).unwrap().packet,
        Packet::Mutation {
            change: Op::Want { count: 1 },
            ..
        }
    ));
}

#[test]
fn what_a_member_gives_on_is_taken_only_as_its_writer_signed_it() {
    let mut g = meshed();
    let [a, b, c] = g.devices.clone();
    let [sa, sb, sc] = g.members.clone();
    turn(&mut g.first, &c, false);
    turn(&mut g.creator, &c, false);
    turn(&mut g.third, &a, false);
    g.first
        .queue(g.room.clone(), token(101), body("as written"), None)
        .unwrap();
    send_wired(&mut g.first, &mut g.creator, &b, &a, 10, Policy::default());
    turn(&mut g.creator, &c, true);
    send_wired(&mut g.creator, &mut g.third, &c, &b, 20, Policy::default());
    send_wired(&mut g.third, &mut g.creator, &b, &c, 21, Policy::default());
    let offer = reserve(&mut g.creator, &c, 22).unwrap();
    let Packet::Mutation {
        key,
        change:
            Op::Message {
                id,
                order,
                body: written,
                seal: Some(seal),
                ..
            },
        ..
    } = offer.packet.clone()
    else {
        panic!("a signed message is given");
    };
    let message = |body: Body, order: u64, seal: Seal, writer: &ScopeId| Op::Message {
        id: id.clone(),
        order,
        body,
        seal: Some(seal),
        writer: Some(writer.clone()),
    };
    let mut frames = 0;
    let mut give = |third: &mut Engine, change: Op| {
        frames += 1;
        third
            .receive(
                &b,
                following(&key, frames, &g.scope, change),
                &[],
                22 + frames,
                Policy::default(),
                None,
            )
            .unwrap()
    };
    // Other words under the writer's name, another place in the conversation, another member named as its writer.
    assert_eq!(
        give(
            &mut g.third,
            message(body("not as written"), order, seal.clone(), &sa)
        ),
        Verdict::Invalid
    );
    let moved = Seal {
        order: order + 1,
        ..seal.clone()
    };
    assert_eq!(
        give(
            &mut g.third,
            message(written.clone(), order + 1, moved, &sa)
        ),
        Verdict::Invalid
    );
    assert_eq!(
        give(
            &mut g.third,
            message(written.clone(), order, seal.clone(), &sb)
        ),
        Verdict::Invalid
    );
    // A device is not given its own message.
    assert_eq!(
        give(
            &mut g.third,
            message(written.clone(), order, seal.clone(), &sc)
        ),
        Verdict::Declined
    );
    assert!(g.third.data.rows.is_empty());
    // While the writer's key is not known here, nothing is taken on the word of the member that gives it.
    let known = g
        .third
        .data
        .rooms
        .get_mut(&g.room)
        .unwrap()
        .keys
        .remove(&sa)
        .unwrap();
    assert_eq!(
        give(
            &mut g.third,
            message(written.clone(), order, seal.clone(), &sa)
        ),
        Verdict::Declined
    );
    g.third
        .data
        .rooms
        .get_mut(&g.room)
        .unwrap()
        .keys
        .insert(sa.clone(), known);
    // As the writer signed it, it is taken.
    assert_eq!(
        give(
            &mut g.third,
            message(written.clone(), order, seal.clone(), &sa)
        ),
        Verdict::Applied
    );
    assert_eq!(
        g.third.data.rows.values().next().unwrap().member.as_ref(),
        Some(&sa)
    );
    // Given once more it is the message that is there already, whoever brings it: nothing is refused or doubled.
    assert_eq!(
        give(&mut g.third, message(written, order, seal, &sa)),
        Verdict::Applied
    );
    assert_eq!(g.third.data.rows.len(), 1);
}

#[test]
fn what_a_device_cleared_is_not_asked_for_or_taken_from_a_member_that_holds_it() {
    let mut g = meshed();
    let [a, b, c] = g.devices.clone();
    let [sa, ..] = g.members.clone();
    let id = g
        .first
        .queue(g.room.clone(), token(101), body("cleared there"), None)
        .unwrap();
    send_wired(&mut g.first, &mut g.creator, &b, &a, 10, Policy::default());
    send_wired(&mut g.first, &mut g.third, &c, &a, 10, Policy::default());
    // Cleared on the third device only.
    g.third.clear(&g.room, false, false).unwrap();
    assert!(g.third.data.rows.is_empty());
    // The writer goes; the creator, which still holds the message, says so. Nothing is asked of it.
    turn(&mut g.third, &a, false);
    turn(&mut g.creator, &a, false);
    let have = send_wired(&mut g.creator, &mut g.third, &c, &b, 20, Policy::default());
    assert!(matches!(
        have.packet,
        Packet::Mutation {
            change: Op::Have { count: 1, gone: 0 },
            ..
        }
    ));
    assert!(reserve(&mut g.third, &b, 21).is_none());
    // And given all the same, it is declined.
    let held = g.creator.data.rows.values().next().unwrap();
    let seal = held.seal.clone().unwrap();
    let given = Op::Message {
        id,
        order: seal.order,
        body: held.body.clone().unwrap(),
        seal: Some(seal),
        writer: Some(sa),
    };
    let verdict = g
        .third
        .receive(
            &b,
            following(&have.key, 1, &g.scope, given),
            &[],
            22,
            Policy::default(),
            None,
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Declined);
    assert!(g.third.data.rows.is_empty());
}

#[test]
fn a_member_that_heard_a_message_was_taken_back_tells_one_that_did_not_and_that_one_gives_it_to_no_one()
 {
    let mut g = meshed();
    let [a, b, c] = g.devices.clone();
    let [sa, ..] = g.members.clone();
    let id = g
        .first
        .queue(g.room.clone(), token(101), body("taken back"), None)
        .unwrap();
    send_wired(&mut g.first, &mut g.creator, &b, &a, 10, Policy::default());
    send_wired(&mut g.first, &mut g.third, &c, &a, 10, Policy::default());
    // The writer takes it back from everyone while the creator is away: only the third device hears. Then the writer goes.
    turn(&mut g.first, &b, false);
    g.first.delete(&g.room, &id, Delete::Everyone).unwrap();
    let allowed = Policy {
        delete: true,
        clear: false,
    };
    send_wired(&mut g.first, &mut g.third, &c, &a, 11, allowed);
    assert!(g.third.data.rows.values().next().unwrap().body.is_none());
    // The creator still holds the message and says so; the third device, which heard it was taken back, asks for nothing.
    turn(&mut g.creator, &a, false);
    send_wired(&mut g.creator, &mut g.third, &c, &b, 19, Policy::default());
    assert!(reserve(&mut g.third, &b, 19).is_none());
    // The third device tells the creator, which asks for the writer's word and is given it.
    turn(&mut g.third, &a, false);
    let have = send_wired(&mut g.third, &mut g.creator, &b, &c, 20, Policy::default());
    assert!(matches!(
        have.packet,
        Packet::Mutation {
            change: Op::Have { count: 0, gone: 1 },
            ..
        }
    ));
    let want = send_wired(&mut g.creator, &mut g.third, &c, &b, 21, Policy::default());
    assert!(matches!(
        want.packet,
        Packet::Mutation {
            change: Op::Want { count: 1 },
            ..
        }
    ));
    let word = send_wired(&mut g.third, &mut g.creator, &b, &c, 22, Policy::default());
    assert!(matches!(
        &word.packet,
        Packet::Mutation {
            change: Op::Delete {
                writer: Some(writer),
                sig: Some(_),
                ..
            },
            ..
        } if writer == &sa
    ));
    // The creator's own copy stays: only the writer's own device may remove it here. It gives it to no one any more.
    let kept = g.creator.data.rows.values().next().unwrap();
    assert!(kept.body.is_some() && kept.seal.is_none() && kept.unsaid.is_some());
    turn(&mut g.creator, &c, false);
    turn(&mut g.creator, &c, true);
    let told = reserve(&mut g.creator, &c, 30).unwrap();
    assert!(matches!(
        told.packet,
        Packet::Mutation {
            change: Op::Have { count: 0, gone: 1 },
            ..
        }
    ));
    // A word the writer did not sign changes nothing: no member makes another refuse a message this way.
    let forged = Op::Delete {
        id: Id {
            no: id.no + 1,
            ..id.clone()
        },
        sig: Some(Sig {
            r: token(5),
            s: token(6),
        }),
        writer: Some(sa.clone()),
    };
    let verdict = g
        .creator
        .receive(
            &c,
            following(&word.key, 1, &g.scope, forged),
            &[],
            31,
            Policy::default(),
            None,
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Invalid);
    assert!(g.creator.data.rooms[&g.room].known.is_empty());
}

#[test]
fn a_file_is_given_on_from_where_it_is_kept_and_one_its_writer_did_not_sign_is_refused_before_any_of_it()
 {
    let mut g = meshed();
    let [a, b, c] = g.devices.clone();
    let [sa, ..] = g.members.clone();
    turn(&mut g.first, &c, false);
    turn(&mut g.creator, &c, false);
    turn(&mut g.third, &a, false);
    let photo = Body {
        kind: "photo".into(),
        text: None,
        attachments: vec![Attachment {
            name: "photo.png".into(),
            media_type: "image/png".into(),
            bytes: 4,
            sha256: token(14),
            wave: None,
        }],
        reply: None,
        sent: None,
    };
    let id = g
        .first
        .queue(
            g.room.clone(),
            token(101),
            photo.clone(),
            Some("assets/written".into()),
        )
        .unwrap();
    // The creator takes the file from its writer.
    let begun = send_wired(&mut g.first, &mut g.creator, &b, &a, 10, Policy::default());
    let Packet::Mutation {
        change: Op::Begin { order, seal, .. },
        ..
    } = begun.packet.clone()
    else {
        panic!("a file is begun");
    };
    g.first
        .answer(&b, begun.key.clone(), Verdict::Offset(4), 11)
        .unwrap();
    let held = g
        .creator
        .finish_attachment(
            &a,
            begun.key.clone(),
            Scope::Group(g.scope.clone()),
            crate::core::IncomingMessage {
                id: id.clone(),
                order,
                body: photo.clone(),
                seal: seal.clone(),
                writer: None,
            },
            11,
            "assets/held".into(),
        )
        .unwrap();
    assert_eq!(held, Verdict::Applied);
    g.first.answer(&b, begun.key, held, 11).unwrap();
    // The writer goes, the third device comes and asks for what the creator holds.
    turn(&mut g.creator, &a, false);
    turn(&mut g.creator, &c, true);
    send_wired(&mut g.creator, &mut g.third, &c, &b, 20, Policy::default());
    send_wired(&mut g.third, &mut g.creator, &b, &c, 21, Policy::default());
    // First who wrote it and that it is whole and unchanged, then the file itself from where the creator keeps it.
    let given = send_wired(&mut g.creator, &mut g.third, &c, &b, 22, Policy::default());
    let Packet::Mutation {
        change: Op::Begin {
            writer,
            seal: carried,
            ..
        },
        ..
    } = given.packet.clone()
    else {
        panic!("a file is begun");
    };
    assert_eq!((writer.as_ref(), &carried), (Some(&sa), &seal));
    let piece = reserve(&mut g.creator, &c, 23).unwrap();
    assert!(matches!(
        piece.packet,
        Packet::Mutation {
            change: Op::Chunk { offset: 0, len: 4 },
            ..
        }
    ));
    assert_eq!(piece.asset, Some(("assets/held".into(), 0, 4)));
    g.creator
        .answer(&c, given.key.clone(), Verdict::Offset(4), 23)
        .unwrap();
    assert!(matches!(
        reserve(&mut g.creator, &c, 24).unwrap().packet,
        Packet::Mutation {
            change: Op::Finish,
            ..
        }
    ));
    let kept = g
        .third
        .finish_attachment(
            &b,
            given.key.clone(),
            Scope::Group(g.scope.clone()),
            crate::core::IncomingMessage {
                id: id.clone(),
                order,
                body: photo.clone(),
                seal: carried.clone(),
                writer: writer.clone(),
            },
            24,
            "assets/given".into(),
        )
        .unwrap();
    assert_eq!(kept, Verdict::Applied);
    g.creator.answer(&c, given.key.clone(), kept, 24).unwrap();
    let row = g.third.data.rows.values().next().unwrap();
    assert_eq!(
        (row.member.as_ref(), row.asset.as_deref()),
        (Some(&sa), Some("assets/given"))
    );
    assert!(row.body.as_ref() == Some(&photo));
    // The same message carrying another file under the writer's signature is refused before any of it is taken, by a
    // device that does not hold it yet; the file the writer signed is taken.
    g.third.data.rows.clear();
    let mut other = photo.clone();
    other.attachments[0].sha256 = token(15);
    for (by, body, expected) in [(1, other, Verdict::Invalid), (2, photo, Verdict::Offset(0))] {
        let begin = Op::Begin {
            id: id.clone(),
            order,
            body,
            seal: carried.clone(),
            writer: writer.clone(),
        };
        let answer = g
            .third
            .receive(
                &b,
                following(&given.key, by, &g.scope, begin),
                &[],
                25,
                Policy::default(),
                None,
            )
            .unwrap();
        assert_eq!(answer, expected);
    }
}

#[test]
fn giving_on_is_only_between_two_members_that_reach_each_other_themselves() {
    let mut g = bridged().keyed();
    let [_, b, _] = g.devices.clone();
    let [sa, sb, sc] = g.members.clone();
    g.first
        .queue(g.room.clone(), token(101), body("across"), None)
        .unwrap();
    let offer = reserve(&mut g.first, &sc, 10).unwrap();
    let Packet::Mutation {
        key,
        change:
            Op::Message {
                id,
                order,
                body: written,
                seal,
                ..
            },
        ..
    } = offer.packet.clone()
    else {
        panic!("a message is a change");
    };
    assert!(seal.is_some());
    let list = clear_ids(
        &[Target {
            actor: Actor::Member(sb.clone()),
            id: id.clone(),
        }],
        g.first.data.rooms[&g.room].group.as_ref(),
    )
    .unwrap();
    let changes = [
        (
            Op::Message {
                id: id.clone(),
                order,
                body: written,
                seal,
                writer: Some(sb.clone()),
            },
            Vec::new(),
        ),
        (
            Op::Delete {
                id,
                sig: Some(Sig {
                    r: token(5),
                    s: token(6),
                }),
                writer: Some(sb),
            },
            Vec::new(),
        ),
        (Op::Have { count: 1, gone: 0 }, list.clone()),
        (Op::Want { count: 1 }, list),
    ];
    for (at, (change, payload)) in changes.into_iter().enumerate() {
        let packet = following(&key, at as u64, &g.scope, change);
        // Through a member in between it is refused, whoever signed what carries it.
        let inner = encode(&packet, &payload).unwrap();
        let sealed = g.first.relay_seal(&g.scope, &sc, &inner).unwrap();
        let relayed = relay_decode(&sealed).unwrap();
        g.third.relay_accept(&b, &relayed).unwrap();
        assert!(relay_inner(&relayed).is_err(), "frame {at}");
        // And were it applied all the same, the device refuses it from a member it does not reach itself.
        assert_eq!(
            g.third
                .receive(&sa, packet, &payload, 10, Policy::default(), None)
                .unwrap(),
            Verdict::Invalid,
            "frame {at}"
        );
    }
}

#[test]
fn a_signature_is_a_groups_and_what_is_given_on_always_carries_one() {
    let key = Key {
        epoch: token(7),
        seq: 1,
        operation: 1,
    };
    let id = Id {
        epoch: token(8),
        no: 1,
    };
    let sig = Sig {
        r: token(5),
        s: token(6),
    };
    let seal = |order| {
        Some(Seal {
            order,
            sig: sig.clone(),
        })
    };
    let message = |seal, writer| Op::Message {
        id: id.clone(),
        order: 3,
        body: body("hello"),
        seal,
        writer,
    };
    let fits = |scope: Scope, change: Op, payload: &[u8]| {
        Packet::Mutation {
            key: key.clone(),
            scope,
            change,
        }
        .valid(payload)
    };
    let group = || Scope::Group(token(50));
    assert!(fits(group(), message(seal(3), None), &[]));
    assert!(fits(group(), message(seal(3), Some(token(11))), &[]));
    // Not in a conversation of two, not over another order than the one beside it, and never given on without one.
    assert!(!fits(Scope::Direct, message(seal(3), None), &[]));
    assert!(!fits(group(), message(seal(4), None), &[]));
    assert!(!fits(group(), message(None, Some(token(11))), &[]));
    let delete = |sig, writer| Op::Delete {
        id: id.clone(),
        sig,
        writer,
    };
    assert!(fits(Scope::Direct, delete(None, None), &[]));
    assert!(fits(
        group(),
        delete(Some(sig.clone()), Some(token(11))),
        &[]
    ));
    assert!(!fits(Scope::Direct, delete(Some(sig.clone()), None), &[]));
    assert!(!fits(group(), delete(None, Some(token(11))), &[]));
    // What is held and what is asked for are lists of whole ids, in a group only; nothing is not asked for.
    let ids = [0u8; 82];
    assert!(fits(group(), Op::Have { count: 1, gone: 1 }, &ids));
    assert!(fits(group(), Op::Have { count: 0, gone: 0 }, &[]));
    assert!(!fits(group(), Op::Have { count: 1, gone: 0 }, &ids));
    assert!(!fits(Scope::Direct, Op::Have { count: 1, gone: 1 }, &ids));
    assert!(fits(group(), Op::Want { count: 2 }, &ids));
    assert!(!fits(group(), Op::Want { count: 0 }, &[]));
    assert!(!fits(Scope::Direct, Op::Want { count: 2 }, &ids));
}

#[test]
fn a_file_given_on_counts_against_its_writer_not_the_member_that_gives_it() {
    let mut g = meshed();
    let [a, b, _] = g.devices.clone();
    let [sa, ..] = g.members.clone();
    let file = |n: u64, bytes: u32| Body {
        kind: "file".into(),
        text: None,
        attachments: vec![Attachment {
            name: format!("file-{n}.bin"),
            media_type: "application/octet-stream".into(),
            bytes,
            sha256: token(200 + n),
            wave: None,
        }],
        reply: None,
        sent: None,
    };
    let scope = Scope::Group(g.scope.clone());
    // One of the largest files, kept on the third device as sent by the device `from` itself.
    let kept = |third: &mut Engine, from: &ScopeId, n: u64| {
        third
            .finish_attachment(
                from,
                Key {
                    epoch: token(750),
                    seq: n,
                    operation: n,
                },
                scope.clone(),
                crate::core::IncomingMessage {
                    id: Id {
                        epoch: token(300 + n),
                        no: 1,
                    },
                    order: n,
                    body: file(n, MAX_ATTACHMENT),
                    seal: None,
                    writer: None,
                },
                n,
                format!("assets/kept-{n}"),
            )
            .unwrap()
    };
    // Two from the creator itself: its own, counted against it.
    assert_eq!(kept(&mut g.third, &b, 102), Verdict::Applied);
    assert_eq!(kept(&mut g.third, &b, 103), Verdict::Applied);
    // A file the first member wrote, given by the creator, is the first member's: there is room for it.
    let id = g
        .first
        .queue(
            g.room.clone(),
            token(101),
            file(1, 1),
            Some("assets/written".into()),
        )
        .unwrap();
    let written = g.first.data.rows.values().next().unwrap();
    let seal = written.seal.clone().unwrap();
    let given = |by: u64| {
        following(
            &Key {
                epoch: token(750),
                seq: 110,
                operation: 110,
            },
            by,
            &g.scope,
            Op::Begin {
                id: id.clone(),
                order: seal.order,
                body: written.body.clone().unwrap(),
                seal: Some(seal.clone()),
                writer: Some(sa.clone()),
            },
        )
    };
    assert_eq!(
        g.third
            .receive(&b, given(0), &[], 200, Policy::default(), None)
            .unwrap(),
        Verdict::Offset(0)
    );
    // Once the first member's own files fill what one member may fill here, it is refused, whoever gives it.
    assert_eq!(kept(&mut g.third, &a, 100), Verdict::Applied);
    assert_eq!(kept(&mut g.third, &a, 101), Verdict::Applied);
    assert_eq!(
        g.third
            .receive(&b, given(1), &[], 201, Policy::default(), None)
            .unwrap(),
        Verdict::Quota
    );
}

/// What a rendered page shows, for the tests of the list and of pins: the conversations' rows in the order they are drawn,
/// every text with the id of the box it is in, every button by its label, the pictures drawn, and whether the list rests on
/// the page's lower edge.
#[derive(Default)]
struct Drawn {
    rows: Vec<String>,
    texts: Vec<(String, String)>,
    buttons: std::collections::BTreeMap<String, String>,
    icons: Vec<(String, String)>,
    rests_low: bool,
    /// The boxes dragged into another order.
    reordered: std::collections::BTreeSet<String>,
}
impl Drawn {
    fn of(page: &mut crate::ui::Page, context: crate::ui::Context<'_>) -> Self {
        use peersus_api::elements::Node;
        fn walk(node: &Node, owner: &str, drawn: &mut Drawn) {
            match node {
                Node::Box {
                    id,
                    style,
                    children,
                    observe,
                    ..
                } => {
                    let owner = id.as_deref().unwrap_or(owner);
                    if observe.contains(&peersus_api::elements::Observe::Reorder) {
                        drawn.reordered.extend(id.clone());
                    }
                    if owner.starts_with("row-") && id.is_some() {
                        drawn.rows.push(owner.to_owned());
                    }
                    if style.scroll && children.iter().any(
                        |child| matches!(child, Node::Box { id: Some(id), .. } if id.starts_with("row-")),
                    ) {
                        drawn.rests_low = style.bottom;
                    }
                    for child in children {
                        walk(child, owner, drawn);
                    }
                }
                Node::Column { children } | Node::Row { children } => {
                    for child in children {
                        walk(child, owner, drawn);
                    }
                }
                Node::Interval { child, .. } => walk(child, owner, drawn),
                Node::Text { text, .. } => drawn.texts.push((owner.to_owned(), text.clone())),
                Node::Icon { name, .. } => drawn.icons.push((owner.to_owned(), name.clone())),
                Node::Button { id, label, .. } => {
                    drawn.buttons.insert(label.clone(), id.clone());
                }
                _ => {}
            }
        }
        let tree = Node::parse(&page.render(context, true)).unwrap();
        tree.validate().unwrap();
        let mut drawn = Self::default();
        walk(&tree, "", &mut drawn);
        drawn
    }
    /// The box a text is in, by the text.
    fn owner(&self, text: &str) -> String {
        self.texts
            .iter()
            .find(|(_, shown)| shown == text)
            .unwrap_or_else(|| panic!("{text:?} is not shown"))
            .0
            .clone()
    }
    /// The messages shown in the conversation, by their text, in the order they are drawn.
    fn messages(&self) -> Vec<&str> {
        self.texts
            .iter()
            .filter(|(owner, _)| owner.starts_with("md") || owner.starts_with("mg"))
            .map(|(_, text)| text.as_str())
            .collect()
    }
    fn press(&self, label: &str) -> peersus_api::elements::Event {
        peersus_api::elements::Event::Press {
            id: self
                .buttons
                .get(label)
                .unwrap_or_else(|| panic!("no button {label:?} among {:?}", self.buttons.keys()))
                .clone(),
        }
    }
}
/// The page's context over `engine`, where the application tells taps and long presses.
fn pressing<'a>(
    engine: &'a Engine,
    directory: &'a std::collections::BTreeMap<ScopeId, crate::ui::Peer>,
    thumbs: &'a crate::ui::Thumbs,
    bottom: bool,
) -> crate::ui::Context<'a> {
    crate::ui::Context {
        engine,
        directory,
        locale: Default::default(),
        features: crate::ui::Features {
            press: true,
            reorder: true,
            bottom,
            ..Default::default()
        },
        thumbs,
        waves: &crate::ui::NO_WAVES,
        listening: None,
    }
}
/// What the runner does with a pin the page asked for.
fn pin(engine: &mut Engine, effect: Option<crate::ui::Effect>) {
    use crate::ui::Effect;
    match effect {
        Some(Effect::PinChat(room, pin)) => engine.pin_room(&room, pin).unwrap(),
        Some(Effect::PlaceChat(room, before)) => engine.place_pin(&room, before.as_ref()).unwrap(),
        Some(Effect::Pin(room, row, pin)) => engine.pin_row(&room, &row, pin).unwrap(),
        other => panic!("not a pin: {other:?}"),
    }
}

#[test]
fn pinned_conversations_stay_first_in_their_order_and_a_new_chat_comes_before_the_older_ones() {
    use crate::ui::Page;
    let me = token(1);
    let [a, b, c] = [2, 3, 4].map(|n| RoomKey::Direct(token(n)));
    let (directory, thumbs) = (Default::default(), crate::ui::Thumbs::default());
    let mut engine = Engine::default();
    let order = |engine: &Engine, bottom: bool| {
        let drawn = Drawn::of(
            &mut Page::default(),
            pressing(engine, &directory, &thumbs, bottom),
        );
        assert_eq!(drawn.rests_low, bottom);
        drawn.rows
    };
    let rows = |rooms: &[&RoomKey]| -> Vec<String> {
        rooms
            .iter()
            .map(|room| format!("row-{}", room.namespace()))
            .collect()
    };
    engine.open_room(a.clone()).unwrap();
    engine
        .queue(a.clone(), token(9), body("one"), None)
        .unwrap();
    engine.open_room(b.clone()).unwrap();
    // The most said is in this one, which no longer decides where a conversation stands.
    for n in 0..5 {
        engine
            .queue(b.clone(), token(9), body(&format!("b{n}")), None)
            .unwrap();
    }
    // A chat just made, with nothing said in it yet, is first.
    engine.open_room(c.clone()).unwrap();
    assert_eq!(order(&engine, false), rows(&[&c, &b, &a]));
    // The one written in last comes first.
    engine
        .queue(a.clone(), token(9), body("two"), None)
        .unwrap();
    assert_eq!(order(&engine, false), rows(&[&a, &c, &b]));
    // A pinned one is first, and a message arriving in another does not come before it.
    engine.pin_room(&b, true).unwrap();
    assert_eq!(order(&engine, false), rows(&[&b, &a, &c]));
    let mut far = Engine::default();
    far.set_route(me.clone(), Route::Ready);
    far.queue(RoomKey::Direct(me.clone()), token(8), body("hello"), None)
        .unwrap();
    send(&mut far, &mut engine, &me, &token(4), 1, Policy::default());
    assert_eq!(order(&engine, false), rows(&[&b, &c, &a]));
    // The next one pinned comes after those pinned before it, and is put anywhere among them.
    engine.pin_room(&a, true).unwrap();
    assert_eq!(order(&engine, false), rows(&[&b, &a, &c]));
    engine.place_pin(&a, Some(&b)).unwrap();
    assert_eq!(order(&engine, false), rows(&[&a, &b, &c]));
    engine.place_pin(&a, Some(&b)).unwrap();
    assert_eq!(order(&engine, false), rows(&[&a, &b, &c]));
    engine.place_pin(&a, None).unwrap();
    assert_eq!(order(&engine, false), rows(&[&b, &a, &c]));
    // Only a pinned conversation is put anywhere, and only among the pinned ones; pinning one twice keeps its place.
    assert_eq!(engine.place_pin(&c, Some(&b)), Err(Fault::Missing));
    assert_eq!(engine.place_pin(&a, Some(&c)), Err(Fault::Missing));
    engine.pin_room(&b, true).unwrap();
    assert_eq!(order(&engine, false), rows(&[&b, &a, &c]));
    // Kept at the lower edge, the same list is turned over and rests there.
    assert_eq!(order(&engine, true), rows(&[&c, &a, &b]));
    // All of it is kept: the same after the extension starts again.
    let kept = serde_json::to_vec(&engine.data).unwrap();
    let mut engine = Engine::new(serde_json::from_slice(&kept).unwrap());
    assert_eq!(order(&engine, false), rows(&[&b, &a, &c]));
    // Unpinned, a conversation stands where its last message puts it.
    engine.pin_room(&b, false).unwrap();
    assert_eq!(order(&engine, false), rows(&[&a, &c, &b]));
}

#[test]
fn a_long_press_on_a_conversation_pins_it_and_a_drag_puts_it_in_place_the_way_the_list_is_drawn() {
    use crate::ui::{Effect, Page};
    use peersus_api::elements::Event;
    let [a, b, c] = [2, 3, 4].map(|n| RoomKey::Direct(token(n)));
    let (directory, thumbs) = (Default::default(), crate::ui::Thumbs::default());
    let mut engine = Engine::default();
    for room in [&a, &b, &c] {
        engine.open_room(room.clone()).unwrap();
    }
    let row = |room: &RoomKey| format!("row-{}", room.namespace());
    let hold = |room: &RoomKey| Event::Hold { id: row(room) };
    let dragged = |room: &RoomKey, above: Option<&RoomKey>| Event::Reorder {
        id: row(room),
        before: above.map(row),
    };
    let mut page = Page::default();
    for bottom in [false, true] {
        let context = pressing(&engine, &directory, &thumbs, bottom);
        let drawn = Drawn::of(&mut page, context);
        assert!(!drawn.icons.iter().any(|(_, name)| name == "pin"));
        // A long press opens what can be done with the conversation; pinning it closes that.
        assert!(page.event(context, hold(&a)).is_none());
        let menu = Drawn::of(&mut page, context);
        assert!(!menu.buttons.contains_key("Unpin conversation"));
        let effect = page.event(context, menu.press("Pin conversation"));
        assert!(matches!(&effect, Some(Effect::PinChat(room, true)) if room == &a));
        pin(&mut engine, effect);
        engine.pin_room(&b, true).unwrap();
        let context = pressing(&engine, &directory, &thumbs, bottom);
        let drawn = Drawn::of(&mut page, context);
        assert!(!drawn.buttons.contains_key("Close"));
        assert!(drawn.icons.contains(&(row(&a), "pin".into())));
        // The pinned ones are dragged into their order, and only they: the menu moves nothing.
        assert_eq!(
            drawn.reordered,
            vec![row(&a), row(&b)].into_iter().collect()
        );
        assert!(page.event(context, hold(&a)).is_none());
        let menu = Drawn::of(&mut page, context);
        assert!(!menu.buttons.contains_key("Move up") && !menu.buttons.contains_key("Move down"));
        assert!(page.event(context, menu.press("Close")).is_none());
        // Kept as a, b: drawn a above b, or turned over b above a. Let go above the other one, each time it is put the
        // other side of it, where the person let it go.
        let (lower, upper) = if bottom { (&a, &b) } else { (&b, &a) };
        let effect = page.event(context, dragged(lower, Some(upper)));
        pin(&mut engine, effect);
        assert_eq!(engine.pinned_rooms(), vec![&b, &a]);
        let context = pressing(&engine, &directory, &thumbs, bottom);
        Drawn::of(&mut page, context);
        // Let go below all of them, the one drawn highest now is drawn lowest again.
        let effect = page.event(context, dragged(lower, None));
        pin(&mut engine, effect);
        assert_eq!(engine.pinned_rooms(), vec![&a, &b]);
        let context = pressing(&engine, &directory, &thumbs, bottom);
        Drawn::of(&mut page, context);
        // A conversation that is not pinned is put nowhere, and is let go above nothing it can be put before.
        assert!(page.event(context, dragged(&c, Some(&a))).is_none());
        assert!(page.event(context, dragged(&a, Some(&c))).is_none());
        for room in [&a, &b] {
            engine.pin_room(room, false).unwrap();
        }
        assert!(engine.pinned_rooms().is_empty());
    }
    // The conversation's own options pin it too, for where a long press is not told.
    page.open(a.clone());
    let context = pressing(&engine, &directory, &thumbs, false);
    let drawn = Drawn::of(&mut page, context);
    assert!(page.event(context, drawn.press("Options")).is_none());
    let options = Drawn::of(&mut page, context);
    let effect = page.event(context, options.press("Pin conversation"));
    pin(&mut engine, effect);
    assert_eq!(engine.pinned_rooms(), vec![&a]);
    let context = pressing(&engine, &directory, &thumbs, false);
    let drawn = Drawn::of(&mut page, context);
    assert!(page.event(context, drawn.press("Options")).is_none());
    assert!(
        Drawn::of(&mut page, context)
            .buttons
            .contains_key("Unpin conversation")
    );
}

#[test]
fn the_message_pinned_last_is_shown_over_the_conversation_and_all_of_them_open_from_it() {
    use crate::ui::{Effect, Page};
    use peersus_api::elements::Event;
    let room = RoomKey::Direct(token(2));
    let (directory, thumbs) = (Default::default(), crate::ui::Thumbs::default());
    let mut engine = Engine::default();
    for text in ["first", "second", "third"] {
        engine
            .queue(room.clone(), token(9), body(text), None)
            .unwrap();
    }
    let mut page = Page::default();
    page.open(room.clone());
    let hold = |drawn: &Drawn, text: &str| Event::Hold {
        id: drawn.owner(text),
    };
    let context = pressing(&engine, &directory, &thumbs, false);
    let drawn = Drawn::of(&mut page, context);
    assert!(!drawn.texts.iter().any(|(owner, _)| owner == "pins"));
    // A message is pinned from its menu.
    assert!(page.event(context, hold(&drawn, "first")).is_none());
    let menu = Drawn::of(&mut page, context);
    let effect = page.event(context, menu.press("Pin"));
    assert!(matches!(&effect, Some(Effect::Pin(at, _, true)) if at == &room));
    pin(&mut engine, effect);
    let context = pressing(&engine, &directory, &thumbs, false);
    let drawn = Drawn::of(&mut page, context);
    let bar = |drawn: &Drawn| -> Vec<String> {
        drawn
            .texts
            .iter()
            .filter(|(owner, _)| owner == "pins")
            .map(|(_, text)| text.clone())
            .collect()
    };
    assert_eq!(bar(&drawn), ["Pinned message", "You: first"]);
    // The bar shows the one pinned last, and how many there are.
    assert!(page.event(context, hold(&drawn, "third")).is_none());
    let menu = Drawn::of(&mut page, context);
    let effect = page.event(context, menu.press("Pin"));
    pin(&mut engine, effect);
    let context = pressing(&engine, &directory, &thumbs, false);
    let drawn = Drawn::of(&mut page, context);
    assert_eq!(bar(&drawn), ["Pinned messages · 2", "You: third"]);
    // Pressed, it opens all of them, the one pinned last first.
    assert!(
        page.event(context, Event::Press { id: "pins".into() })
            .is_none()
    );
    let all = Drawn::of(&mut page, context);
    let listed: Vec<&str> = all
        .texts
        .iter()
        .filter(|(owner, text)| owner.starts_with("item-") && text != "You")
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(listed, ["third", "first"]);
    // One of them, pressed, is shown in its place in the conversation: the page ends with it until newer ones are asked for.
    assert!(
        page.event(
            context,
            Event::Press {
                id: all
                    .texts
                    .iter()
                    .find(|(owner, text)| owner.starts_with("item-") && text == "first")
                    .unwrap()
                    .0
                    .clone()
            }
        )
        .is_none()
    );
    let found = Drawn::of(&mut page, context);
    assert_eq!(found.messages(), ["first"]);
    assert!(!found.buttons.contains_key("Close"));
    assert!(
        page.event(context, found.press("Show newer messages"))
            .is_none()
    );
    let drawn = Drawn::of(&mut page, context);
    assert_eq!(drawn.messages(), ["first", "second", "third"]);
    // A pinned message offers to be unpinned, and the bar goes back to the one pinned before it.
    assert!(page.event(context, hold(&drawn, "third")).is_none());
    let menu = Drawn::of(&mut page, context);
    assert!(!menu.buttons.contains_key("Pin"));
    let effect = page.event(context, menu.press("Unpin"));
    assert!(matches!(&effect, Some(Effect::Pin(_, _, false))));
    pin(&mut engine, effect);
    let context = pressing(&engine, &directory, &thumbs, false);
    assert_eq!(
        bar(&Drawn::of(&mut page, context)),
        ["Pinned message", "You: first"]
    );
    // Pins are kept, and a message that is deleted is no longer pinned.
    let kept = serde_json::to_vec(&engine.data).unwrap();
    let mut engine = Engine::new(serde_json::from_slice(&kept).unwrap());
    let first = engine
        .data
        .rows
        .values()
        .find(|row| row.pinned.is_some())
        .unwrap()
        .key
        .clone();
    let choice = engine.options(&room, &first)[0];
    engine.delete(&room, &first, choice).unwrap();
    let context = pressing(&engine, &directory, &thumbs, false);
    assert!(bar(&Drawn::of(&mut page, context)).is_empty());
}

#[test]
fn a_pinned_reply_opens_among_a_few_of_its_thread_and_stays_shown_when_its_thread_moves() {
    use crate::ui::Page;
    use peersus_api::elements::Event;
    let room = RoomKey::Direct(token(2));
    let (directory, thumbs) = (Default::default(), crate::ui::Thumbs::default());
    let mut engine = Engine::default();
    let row = |engine: &Engine, start: &str| {
        engine
            .data
            .rows
            .values()
            .find(|row| {
                row.body
                    .as_ref()
                    .and_then(|b| b.text.as_deref())
                    .is_some_and(|text| text.starts_with(start))
            })
            .unwrap()
            .clone()
    };
    let reply = |engine: &mut Engine, n: usize| {
        let to = row(engine, "A").target();
        let text = format!("{n:03} {}", "x".repeat(900));
        engine
            .queue(
                room.clone(),
                token(9),
                Body {
                    reply: Some(to),
                    ..body(&text)
                },
                None,
            )
            .unwrap();
    };
    engine
        .queue(room.clone(), token(9), body("A"), None)
        .unwrap();
    // A thread far longer than a page holds, then a message after it.
    for n in 0..60 {
        reply(&mut engine, n);
    }
    engine
        .queue(room.clone(), token(9), body("B"), None)
        .unwrap();
    let pinned = row(&engine, "010 ").storage_key();
    engine.pin_row(&room, &pinned, true).unwrap();
    let mut page = Page::default();
    page.open(room.clone());
    let shown = |page: &mut Page, engine: &Engine| {
        let drawn = Drawn::of(page, pressing(engine, &directory, &thumbs, false));
        let texts: Vec<String> = drawn.texts.iter().map(|(_, text)| text.clone()).collect();
        assert!(
            !texts.iter().any(|text| text.contains("too large")),
            "{texts:?}"
        );
        drawn
    };
    let context = pressing(&engine, &directory, &thumbs, false);
    Drawn::of(&mut page, context);
    assert!(
        page.event(context, Event::Press { id: "pins".into() })
            .is_none()
    );
    let list = Drawn::of(&mut page, context);
    let item = list
        .texts
        .iter()
        .find(|(owner, text)| owner.starts_with("item-") && text.starts_with("010 "))
        .unwrap()
        .0
        .clone();
    assert!(page.event(context, Event::Press { id: item }).is_none());
    // The page ends with the thread, the reply opened among a few of its replies, not all of them.
    let replies = |drawn: &Drawn| -> Vec<String> {
        drawn
            .texts
            .iter()
            .filter(|(_, text)| text.len() > 800)
            .map(|(_, text)| text[..3].to_owned())
            .collect()
    };
    let found = shown(&mut page, &engine);
    let opened = replies(&found);
    // With the ones before and after it, in order.
    assert!(
        opened
            .windows(3)
            .any(|three| three == ["009", "010", "011"]),
        "{opened:?}"
    );
    assert!(opened.len() <= 6, "{opened:?}");
    // The later replies are reached from there, a page at a time.
    assert!(found.buttons.contains_key("Show newer messages"));
    assert!(!found.texts.iter().any(|(_, text)| text == "B"));
    // A new reply moves the thread after the message that followed it: the reply opened is still shown.
    reply(&mut engine, 60);
    let moved = replies(&shown(&mut page, &engine));
    assert!(
        moved.windows(3).any(|three| three == ["009", "010", "011"]),
        "{moved:?}"
    );
}

#[test]
fn a_conversation_keeps_a_bounded_number_of_pinned_messages_and_says_so() {
    use crate::ui::Page;
    use peersus_api::elements::Event;
    let room = RoomKey::Direct(token(2));
    let (directory, thumbs) = (Default::default(), crate::ui::Thumbs::default());
    let mut engine = Engine::default();
    for n in 0..=MAX_PINNED {
        engine
            .queue(room.clone(), token(9), body(&format!("message {n}")), None)
            .unwrap();
    }
    let keys: Vec<String> = engine.data.rows.keys().cloned().collect();
    for key in &keys[..MAX_PINNED] {
        engine.pin_row(&room, key, true).unwrap();
    }
    assert_eq!(
        engine.pin_row(&room, &keys[MAX_PINNED], true),
        Err(Fault::Quota)
    );
    // Pinning one again changes nothing, and a message of another conversation is not found in this one.
    engine.pin_row(&room, &keys[0], true).unwrap();
    assert_eq!(
        engine.pin_row(&RoomKey::Direct(token(3)), &keys[0], true),
        Err(Fault::Missing)
    );
    // The page does not offer what would be refused, and the sheet of all of them is within what the application draws.
    let unpinned = engine.data.rows[&keys[MAX_PINNED]]
        .body
        .as_ref()
        .unwrap()
        .text
        .clone()
        .unwrap();
    let context = pressing(&engine, &directory, &thumbs, false);
    let mut page = Page::default();
    page.open(room.clone());
    let drawn = Drawn::of(&mut page, context);
    assert!(
        page.event(
            context,
            Event::Hold {
                id: drawn.owner(&unpinned)
            }
        )
        .is_none()
    );
    let menu = Drawn::of(&mut page, context);
    assert!(!menu.buttons.contains_key("Pin") && !menu.buttons.contains_key("Unpin"));
    assert!(
        page.event(context, Event::Press { id: "pins".into() })
            .is_none()
    );
    let all = Drawn::of(&mut page, context);
    assert_eq!(
        all.texts
            .iter()
            .filter(|(owner, text)| owner.starts_with("item-") && text.starts_with("message "))
            .count(),
        MAX_PINNED
    );
    // With room again, the next one is pinned.
    engine.pin_row(&room, &keys[0], false).unwrap();
    engine.pin_row(&room, &keys[MAX_PINNED], true).unwrap();
}
