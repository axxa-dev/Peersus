//! Broker routing for the three facilities. Only the authenticated endpoint and the
//! paired connection can name the owners of an admitted lease.
use super::*;
use crate::filesystem::{Caller, Lane};
use peersus_api::{
    filesystem as fs,
    message::{Operation, Outcome},
};
use peersus_plugin::lease::{CLAIM_WAIT, End, Fence, Lease};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use crate::platform_services::FILESYSTEM_UNAVAILABLE as UNAVAILABLE;
const MAX_INBOUND_ANNOUNCEMENTS: usize = 32;
const REFUSED: &str = "The requested resource or lease is not available";
#[cfg(target_os = "linux")]
const CONSENT_UNCHANGED: &str = "Folder access was not changed";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LaneArg {
    lane: u64,
}

fn parse<T: serde::de::DeserializeOwned>(args: &Value) -> Result<T, &'static str> {
    T::deserialize(args).map_err(|_| REFUSED)
}

fn failed(reason: &'static str) -> Outcome {
    let code = if reason == UNAVAILABLE {
        "unsupported"
    } else {
        "refused"
    };
    #[cfg(target_os = "linux")]
    let code = if reason == crate::mounts::BAD_LOCATION {
        fs::MOUNT_LOCATION_CHANGED
    } else if reason == CONSENT_UNCHANGED {
        fs::SHARE_ACCESS_UNCHANGED
    } else {
        code
    };
    Outcome::error(code, reason)
}

impl Runtime {
    pub(super) fn filesystem_call(
        &mut self,
        ticket: u64,
        caller: &str,
        service: &str,
        method: &str,
        args: &Value,
    ) -> bool {
        let facility = matches!(service, fs::DIRECTORIES | fs::MOUNTS);
        let lane = service == PEERS_SERVICE && matches!(method, fs::OPEN_DUPLEX | fs::CLOSE_DUPLEX);
        if !(facility || lane) {
            return false;
        }
        let (Ok(plugin), Some(instance)) = (
            PluginId::new(caller),
            self.host.pending_caller_instance(ticket),
        ) else {
            return true;
        };
        let caller = Caller { plugin, instance };
        self.filesystems.lock().prune();
        let result = if facility {
            #[cfg(target_os = "linux")]
            match self.platform_filesystem_call(ticket, caller, service, method, args) {
                Ok(Some(value)) => Outcome::ok(value),
                Ok(None) => return true,
                Err(outcome) => outcome,
            }
            #[cfg(not(target_os = "linux"))]
            if method == "available" && empty(args) {
                Outcome::ok(json!({"supported": false}))
            } else {
                failed(UNAVAILABLE)
            }
        } else if method == fs::OPEN_DUPLEX {
            let plugin = caller.plugin.clone();
            match self.open_duplex(caller, args) {
                Ok(id) => Outcome::ok(json!({"lane": id, "claim": id})),
                Err(SendRefusal::MissingPermission { permission, peer }) => {
                    self.warn_missing_permission(&plugin, permission.clone(), Some(peer));
                    Outcome::MissingPermission { permission }
                }
                Err(SendRefusal::Refused(reason)) => failed(reason),
                Err(SendRefusal::NotAccepted) => Outcome::NotAccepted {},
            }
        } else {
            let closed = parse::<LaneArg>(args).ok().is_some_and(|request| {
                let state = self.filesystems.lock();
                let Some(lane) = state
                    .lanes
                    .get(&request.lane)
                    .filter(|lane| lane.caller == caller)
                else {
                    return false;
                };
                lane.lease.end(End::Closed);
                true
            });
            if closed {
                Outcome::ok(json!({}))
            } else {
                failed(REFUSED)
            }
        };
        let _ = self.host.submit(Operation::Reply { ticket, result });
        true
    }

    fn open_duplex(&mut self, caller: Caller, args: &Value) -> Result<u64, SendRefusal> {
        let request: SendRequest = parse(args)?;
        let peers = self.network.peers();
        let peer = authorize_send(&self.aliases, &caller.plugin, &request.device, &peers)?;
        let spec = self
            .plugins
            .find(&caller.plugin)
            .and_then(|index| self.plugins.get(index))
            .ok_or(SEND_REFUSED)?;
        // If this extension also accepts this service, the same exact local device guard
        // that would admit an incoming lane is required to send on it.
        let guard = authorize_service_method(
            spec,
            peer,
            &request.service,
            request.version,
            fs::RECEIVE_DUPLEX,
        )?;
        if !self.may_send_now(&peer.id) {
            return Err(super::privacy::PRIVATE_REFUSED.into());
        }
        let connection = self.network.connection(&peer.id).ok_or(SEND_REFUSED)?;
        let request = peersus_net::streams::Request::PluginDuplex {
            service: request.service,
            version: request.version,
        };
        request.validate().map_err(|_| SEND_REFUSED)?;
        let lease = Lease::new();
        let (id, claim) = self
            .filesystems
            .lane(Lane {
                caller,
                peer: peer.id.clone(),
                #[cfg(target_os = "linux")]
                connection: connection.stable_id(),
                inbound: false,
                guard,
                lease: lease.clone(),
                #[cfg(target_os = "linux")]
                directory: None,
            })
            .ok_or(REFUSED)?;
        self.filesystem_jobs.spawn(async move {
            let _fence = Fence::new(lease.clone());
            let setup = async {
                let mut local = claim.await.ok()?;
                let (mut send, mut receive) = connection.open_bi().await.ok()?;
                peersus_net::streams::send(&mut send, &request).await.ok()?;
                let mut ready = [0; fs::LANE_READY.len()];
                receive.read_exact(&mut ready).await.ok()?;
                if &ready != fs::LANE_READY {
                    return None;
                }
                local.write_all(fs::LANE_READY).await.ok()?;
                Some((local, send, receive))
            };
            let opened = tokio::select! {
                biased;
                _ = lease.ended() => return,
                opened = tokio::time::timeout(CLAIM_WAIT, setup) => opened,
            };
            if let Ok(Some((local, send, receive))) = opened {
                carry_lane(lease, local, send, receive).await;
            }
        });
        Ok(id)
    }

    pub(super) fn receive_duplex(
        &mut self,
        peer: &PeerId,
        service: &str,
        version: u32,
        #[cfg(target_os = "linux")] connection: usize,
        stream: Stream,
    ) {
        if self.duplex_admissions.len() >= MAX_INBOUND_ANNOUNCEMENTS {
            return;
        }
        let admitted = match admission::admit_method(
            &self.plugins,
            &self.network.peers(),
            peer,
            service,
            version,
            fs::RECEIVE_DUPLEX,
        ) {
            Ok(admitted) => admitted,
            Err(admission::Refusal::MissingPermission { plugin, permission }) => {
                self.warn_missing_permission(&plugin, permission, Some(peer.clone()));
                return;
            }
            Err(_) => return,
        };
        let Some(instance) = self.hub.instance(admitted.plugin.as_str()) else {
            return;
        };
        let Some(id) = self.next_call.checked_add(1) else {
            return;
        };
        let Some(mut args) = peer_argument(&self.aliases, &admitted.plugin, peer)
            .as_object()
            .cloned()
        else {
            return;
        };
        let lease = Lease::new();
        let Some((claim, local)) = self.filesystems.lane(Lane {
            caller: Caller {
                plugin: admitted.plugin.clone(),
                instance,
            },
            peer: peer.clone(),
            #[cfg(target_os = "linux")]
            connection,
            inbound: true,
            guard: admitted.guard,
            lease: lease.clone(),
            #[cfg(target_os = "linux")]
            directory: None,
        }) else {
            return;
        };
        args.insert("lane".into(), json!(claim));
        args.insert("claim".into(), json!(claim));
        self.next_call = id;
        if self
            .host
            .submit(Operation::Call {
                id,
                provider: admitted.plugin.as_str().to_owned(),
                service: admitted.service,
                version: admitted.version,
                method: fs::RECEIVE_DUPLEX.into(),
                args: Value::Object(args),
                timeout_ms: CLAIM_WAIT.as_millis() as u32,
            })
            .is_err()
        {
            lease.end(End::Unavailable);
            return;
        }
        let (admit, admitted) = oneshot::channel();
        self.duplex_admissions.insert(id, admit);
        self.filesystem_jobs.spawn(async move {
            let _fence = Fence::new(lease.clone());
            let Stream { mut send, receive } = stream;
            let setup = admit_stream(&mut send, local, admitted);
            let opened = tokio::select! {
                biased;
                _ = lease.ended() => return,
                opened = tokio::time::timeout(CLAIM_WAIT, setup) => opened,
            };
            if let Ok(Some(local)) = opened {
                carry_lane(lease, local, send, receive).await;
            }
        });
    }

    pub(super) fn finish_duplex_admission(&mut self, id: u64, outcome: &Outcome) -> bool {
        let Some(admit) = self.duplex_admissions.remove(&id) else {
            return false;
        };
        if matches!(outcome, Outcome::Ok { .. }) {
            let _ = admit.send(());
        }
        true
    }
}

fn empty(args: &Value) -> bool {
    args.as_object().is_some_and(serde_json::Map::is_empty)
}

async fn admit_stream<T>(
    peer: &mut (impl tokio::io::AsyncWrite + Unpin),
    local: oneshot::Receiver<T>,
    approved: oneshot::Receiver<()>,
) -> Option<T> {
    // Collecting a socket is not consent. The successful broker outcome and
    // the one-use claim are both required before any byte passes either way.
    let (local, ()) = tokio::try_join!(local, approved).ok()?;
    peer.write_all(fs::LANE_READY).await.ok()?;
    Some(local)
}

async fn carry_lane(
    lease: Lease,
    local: peersus_plugin::transport::Stream,
    mut send: iroh::endpoint::SendStream,
    mut receive: iroh::endpoint::RecvStream,
) {
    let end = peersus_plugin::lease::bridge(&lease, local, &mut receive, &mut send).await;
    let end = if end == End::Disconnected
        && matches!(
            within(Duration::ZERO, receive.received_reset()).await,
            Some(Ok(Some(code))) if code == crate::receive::PERMISSION_REVOKED.into()
        ) {
        End::Revoked
    } else {
        end
    };
    lease.end(end);
    // Dropping a QUIC writer can send a FIN. Use a reset on both halves so even
    // a partial protocol message can never look like a delivered reply or clean EOF.
    let code = if end == End::Revoked {
        crate::receive::PERMISSION_REVOKED
    } else {
        0
    };
    let _ = send.reset(code.into());
    let _ = receive.stop(code.into());
}

#[cfg(target_os = "linux")]
mod linux;

#[cfg(test)]
mod tests;
