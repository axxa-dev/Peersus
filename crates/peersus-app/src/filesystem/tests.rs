use super::*;

fn caller(id: &str, instance: u64) -> Caller {
    Caller {
        plugin: PluginId::new(id).unwrap(),
        instance,
    }
}
fn lane(caller: Caller, peer: &str, inbound: bool) -> Lane {
    Lane {
        caller,
        peer: PeerId(peer.into()),
        #[cfg(target_os = "linux")]
        connection: 1,
        inbound,
        lease: Lease::new(),
        guard: None,
        #[cfg(target_os = "linux")]
        directory: None,
    }
}

#[test]
fn a_claim_is_exactly_instance_bound_and_one_use() {
    let mut state = State::default();
    let owner = caller("reader", 15);
    let (id, _reader) = state.claim(&owner, &Lease::new()).unwrap();
    assert!(state.take_claim(&owner.plugin, 16, id).is_none());
    assert!(
        state
            .take_claim(&caller("other", 15).plugin, 15, id)
            .is_none()
    );
    assert!(state.take_claim(&owner.plugin, 15, id).is_some());
    assert!(state.take_claim(&owner.plugin, 15, id).is_none());
}

#[test]
fn exhausted_claims_cannot_fill_the_other_extensions_budget() {
    let mut state = State::default();
    let owner = caller("reader", 15);
    let lease = Lease::new();
    let _kept: Vec<_> = (0..CLAIMS_PER_EXTENSION)
        .map(|_| state.claim(&owner, &lease).unwrap())
        .collect();
    assert!(state.claim(&owner, &lease).is_none());
    assert!(state.claim(&caller("other", 20), &lease).is_some());
}

#[test]
fn permission_withdrawal_stops_the_exact_lane_not_the_peers_other_work() {
    let authority = Authority::default();
    let owner = caller("reader", 15);
    let guard = Permission::new("reader", "read").unwrap();
    let first = Lane {
        guard: Some(guard.clone()),
        ..lane(owner.clone(), "peer1", true)
    };
    let second = Lane {
        guard: Some(guard.clone()),
        ..lane(owner.clone(), "peer2", true)
    };
    let unrelated = lane(caller("other", 16), "peer1", true);
    let (_id, _first) = authority.lane(first.clone()).unwrap();
    let (_id, _second) = authority.lane(second.clone()).unwrap();
    let (_id, _third) = authority.lane(unrelated.clone()).unwrap();
    authority.withdraw(&owner.plugin, Some(&first.peer), &guard);
    assert_eq!(first.lease.reason(), Some(End::Revoked));
    assert!(second.lease.active() && unrelated.lease.active());
    authority.reap(|plugin| {
        if *plugin == owner.plugin {
            Some(18)
        } else {
            Some(16)
        }
    });
    assert_eq!(second.lease.reason(), Some(End::Revoked));
    assert!(unrelated.lease.active());
}

#[test]
fn a_flood_of_lanes_from_one_peer_does_not_consume_the_pool() {
    let authority = Authority::default();
    let owner = caller("reader", 15);
    let _kept: Vec<_> = (0..LANES_PER_PEER)
        .map(|_| authority.lane(lane(owner.clone(), "one", true)).unwrap())
        .collect();
    assert!(authority.lane(lane(owner.clone(), "one", true)).is_none());
    assert!(authority.lane(lane(owner, "two", true)).is_some());
}

#[cfg(target_os = "linux")]
#[test]
fn withdrawing_write_preserves_the_bound_lane_instead_of_disconnecting_it() {
    use crate::selected_directory::DirectoryAccess;
    use peersus_api::{HOST, filesystem::Access};
    use peersus_core::{model::Peer, plugins::Grants};
    let authority = Authority::default();
    let owner = caller("reader", 15);
    let bound = |peer, access| {
        let held = Lane {
            directory: Some(DirectoryBinding {
                directory: 1,
                access: DirectoryAccess::new(fs::ShareLevel::ReadWrite, Some(access), access),
            }),
            ..lane(owner.clone(), peer, true)
        };
        let (_id, claim) = authority.lane(held.clone()).unwrap();
        (held, claim)
    };
    let (writer, _writer) = bound("one", fs::Access::ReadWrite);
    let (reader, _reader) = bound("one", fs::Access::ReadOnly);
    let (unrelated, _unrelated) = bound("two", fs::Access::ReadWrite);
    let device = |name: &str, rights: &[&str]| Peer {
        id: PeerId(name.into()),
        name: name.into(),
        paired_at: 0,
        last_seen: None,
        online: true,
        sleeping: false,
        statuses: Vec::new(),
        grants: [(
            owner.plugin.clone(),
            Grants::new(
                rights
                    .iter()
                    .map(|name| Permission::new(HOST, *name).unwrap()),
            )
            .unwrap(),
        )]
        .into(),
        plugin_values: Default::default(),
    };
    let allowed = device("two", &[fs::DIRECTORY_READ, fs::DIRECTORY_WRITE]);
    authority.refresh_directory_grants(&[device("one", &[fs::DIRECTORY_READ]), allowed.clone()]);
    assert!(writer.lease.active() && reader.lease.active() && unrelated.lease.active());
    let access = |lane: &Lane| lane.directory.as_ref().unwrap().access.status().access;
    assert_eq!(access(&writer), Some(Access::ReadOnly));
    assert_eq!(access(&reader), Some(Access::ReadOnly));
    assert_eq!(access(&unrelated), Some(Access::ReadWrite));
    authority.refresh_directory_grants(&[allowed]);
    assert_eq!(access(&writer), None);
    assert_eq!(access(&reader), None);
    assert_eq!(access(&unrelated), Some(Access::ReadWrite));
}
