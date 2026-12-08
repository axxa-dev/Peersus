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
    for (scope, change) in [
        (Scope::Group(token(51)), change.clone()),
        (Scope::Direct, change.clone()),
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
                change: Op::Delete { id },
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
