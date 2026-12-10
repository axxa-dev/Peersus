//! Deterministic guest-owned state. The runner publishes mutations only after committing them.
use crate::{
    sdk::extension_data::{ScopeId, WallTime},
    serde::{self, Deserialize, Serialize},
    wire::*,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ROOMS: usize = 64;
const MAX_GROUPS: usize = 32;
const MAX_ROWS: usize = 4096;
const MAX_PENDING: usize = 128;
const MAX_JOBS: usize = 384;
const MAX_PER_DEST: usize = 64;
const CONTROL_RESERVE: usize = 16;
const MAX_PEERS: usize = 128;
const MAX_ASSETS: u64 = 64 * 1024 * 1024;
const MAX_PEER_ASSETS: u64 = 16 * 1024 * 1024;
/// Most runs of numbers kept for one epoch of one writer's messages this device is not given again.
const MAX_KNOWN: usize = 64;
/// Most epochs of one writer such runs are kept for.
const MAX_KNOWN_EPOCHS: usize = 4;
/// How long a message asked of one member is not asked of another, while the first is still reached.
const ASKED_MS: u64 = 120_000;
/// Most messages remembered as asked.
const MAX_ASKED: usize = 1024;
/// Most messages pinned in one conversation.
pub(crate) const MAX_PINNED: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(crate = "serde", try_from = "String", into = "String")]
pub(crate) enum RoomKey {
    Direct(ScopeId),
    Group(ScopeId),
}
impl RoomKey {
    pub fn namespace(&self) -> String {
        match self {
            Self::Direct(p) => format!("d{}", p.as_str()),
            Self::Group(g) => format!("g{}", g.as_str()),
        }
    }
    fn scope(&self) -> Scope {
        match self {
            Self::Direct(_) => Scope::Direct,
            Self::Group(g) => Scope::Group(g.clone()),
        }
    }
}
impl From<RoomKey> for String {
    fn from(key: RoomKey) -> Self {
        key.namespace()
    }
}
impl TryFrom<String> for RoomKey {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        let id = ScopeId::try_from(s.get(1..).ok_or("Invalid room key")?.to_owned())?;
        match s.as_bytes().first() {
            Some(b'd') => Ok(Self::Direct(id)),
            Some(b'g') => Ok(Self::Group(id)),
            _ => Err("Invalid room key"),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", deny_unknown_fields)]
pub(crate) struct Room {
    pub group: Option<Group>,
    pub member: Option<ScopeId>,
    pub origin: Option<ScopeId>,
    pub sequence: u64,
    pub order: u64,
    pub cleared: BTreeMap<ScopeId, Removal>,
    /// Members that acknowledged this exact immutable descriptor.
    pub introduced: BTreeSet<ScopeId>,
    /// The seed of the key this device signs with in this group, for what it sends a member through another. Made on
    /// this device, kept only here, never sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signing: Option<ScopeId>,
    /// The public keys the members said, by member: this device's own, and the others' as the group's creator, which
    /// every member reaches itself, heard them and passed them on. A key once known is never replaced.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<ScopeId, ScopeId>,
    /// The other members' messages this device is not given again by a member that holds them: those cleared here, and
    /// those their writer deleted before they got here. By writer, then by the epoch of the writer's ids, as runs of
    /// numbers (first and last).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub known: BTreeMap<ScopeId, BTreeMap<ScopeId, Vec<(u64, u64)>>>,
    /// Where this conversation stands among this device's own: a count across all of them that goes up each time one is
    /// made here or gets a message. Kept only here, never sent; a conversation's `order` counts its own messages only.
    #[serde(default, skip_serializing_if = "zero")]
    pub recent: u64,
    /// Kept before the others in this device's list, by its place among those kept there (lowest first). Kept only here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<u64>,
}
fn zero(count: &u64) -> bool {
    *count == 0
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", rename_all = "kebab-case")]
pub(crate) enum Delivery {
    Queued,
    Unconfirmed,
    Rejected,
    Sent,
    Seen,
}
impl Delivery {
    fn delivered(self) -> bool {
        matches!(self, Self::Sent | Self::Seen)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", rename_all = "kebab-case")]
pub(crate) enum Removal {
    Pending,
    Applied,
    Absent,
    LocalOnly,
    Unconfirmed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delete {
    Unsent,
    Local,
    Everyone,
}
#[derive(Clone, Default)]
pub(crate) struct Policy {
    pub delete: bool,
    pub clear: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Ready,
    Offline,
    Unavailable,
    Denied,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", deny_unknown_fields)]
pub(crate) struct Reaction {
    pub revision: u64,
    pub emoji: Option<String>,
}

pub(crate) struct IncomingMessage {
    pub id: Id,
    pub order: u64,
    pub body: Body,
    pub seal: Option<Seal>,
    /// The member that wrote it, when another member that holds it gives it.
    pub writer: Option<ScopeId>,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", deny_unknown_fields)]
pub(crate) struct Row {
    pub room: RoomKey,
    pub key: Id,
    pub order: u64,
    pub mine: bool,
    pub member: Option<ScopeId>,
    pub from: Option<ScopeId>,
    pub body: Option<Body>,
    pub asset: Option<String>,
    pub delivery: BTreeMap<ScopeId, Delivery>,
    pub removed: BTreeMap<ScopeId, Removal>,
    pub reactions: BTreeMap<String, Reaction>,
    pub seen: bool,
    /// When this device wrote it or received it, by this device's clock, when the person let Chat read the date and time
    /// (`clock.wall`). Another device's clock is never trusted for it, so nothing about time goes on the wire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<WallTime>,
    /// A peer asked to clear it while this device still owed another device work that names it: it is removed as soon as
    /// that work is done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clearing: bool,
    /// In a group: the writer's signature over this message, as the writer sent it. While it is here, this device can
    /// give the message to a member that lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<Seal>,
    /// In a group: the writer's signature over taking this message back. A device that has it gives the message to no
    /// one and tells the members that have not heard, whether or not it removed its own copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsaid: Option<Sig>,
    /// Pinned in its conversation on this device, by when among those pinned there (highest last). Kept only here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<u64>,
}
impl Row {
    /// This message as another device names it, in a reaction or a reply this device sends.
    pub(crate) fn target(&self) -> Target {
        Target {
            actor: self
                .member
                .clone()
                .map(Actor::Member)
                .unwrap_or(if self.mine {
                    Actor::Sender
                } else {
                    Actor::Receiver
                }),
            id: self.key.clone(),
        }
    }
    pub fn storage_key(&self) -> String {
        row_key(&self.room, self.member.as_ref(), self.mine, &self.key)
    }
}
/// Whether `work` names a row: its delivery or deletion when this device wrote it (`mine`, by its `id`), or a receipt or
/// reaction for it (by its `target`).
fn names(work: &Work, mine: bool, id: &Id, target: &Target) -> bool {
    match work {
        Work::Message(named) | Work::Delete(named) => mine && named == id,
        Work::Seen(named) | Work::React { target: named, .. } => named == target,
        _ => false,
    }
}
fn row_key(room: &RoomKey, member: Option<&ScopeId>, mine: bool, id: &Id) -> String {
    let author = member
        .map(ScopeId::as_str)
        .unwrap_or(if mine { "self" } else { "other" });
    format!(
        "{}/{}/{}/{:016x}",
        room.namespace(),
        author,
        id.epoch.as_str(),
        id.no
    )
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", rename_all = "kebab-case")]
enum Work {
    Define,
    /// Tell the creator the key this device signs with in the group.
    Key,
    /// Tell a member the keys the creator knows.
    Keys,
    Message(Id),
    React {
        target: Target,
        revision: u64,
        emoji: Option<String>,
    },
    Seen(Target),
    Delete(Id),
    Clear(Vec<Target>),
    /// Tell a member which messages of the other members this device holds and can give it.
    Have,
    /// Ask a member for messages it holds and this device lacks.
    Want(Vec<Target>),
    /// Give a member a message another member wrote, as this device holds it.
    Hand(Target),
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", deny_unknown_fields)]
pub(crate) struct Job {
    pub room: RoomKey,
    pub to: ScopeId,
    work: Work,
    pub peer: Option<ScopeId>,
    key: Option<Key>,
    pub held: bool,
    offset: Option<u32>,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", deny_unknown_fields)]
pub(crate) struct Lane {
    epoch: ScopeId,
    sequence: u64,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "serde", deny_unknown_fields)]
pub(crate) struct Cursor {
    key: Key,
    verdict: Verdict,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(crate = "serde", deny_unknown_fields)]
pub(crate) struct Data {
    pub rooms: BTreeMap<RoomKey, Room>,
    pub rows: BTreeMap<String, Row>,
    pub jobs: BTreeMap<u64, Job>,
    pub lanes: BTreeMap<ScopeId, Lane>,
    pub cursors: BTreeMap<ScopeId, Cursor>,
    pub next_job: u64,
}
#[derive(Default)]
pub(crate) struct Engine {
    pub data: Data,
    /// The date and time on this device, as last read by the runner; `None` until it is read or while it may not be.
    pub wall: Option<WallTime>,
    routes: BTreeMap<ScopeId, Route>,
    group_routes: BTreeMap<ScopeId, BTreeMap<ScopeId, ScopeId>>,
    group_self: BTreeMap<ScopeId, ScopeId>,
    limits: BTreeMap<(ScopeId, u8), Bucket>,
    aggregate: [Bucket; 3],
    schedule: BTreeMap<u64, Retry>,
    /// Devices whose route came to ready (`true`) or left it since the members were last told what this device holds.
    turned: Vec<(ScopeId, bool)>,
    /// Messages asked of a member that holds them, by row key and whether it is the writer's word that it took it back
    /// (`true`) or the message: of which device, and until when no other is asked too. The two are asked apart, so asking
    /// one member for the message never holds back asking another for its withdrawal.
    asked: BTreeMap<(String, bool), (ScopeId, u64)>,
    /// The members given some message since they were last told what this device holds.
    given: BTreeSet<(RoomKey, ScopeId)>,
    /// What members said they hold of writers whose key this device does not have yet: asked for once the key comes.
    /// Bounded by [`MAX_ASKED`].
    unkeyed: Vec<Unkeyed>,
    /// Members that asked for messages this device could not take on then, owing them too much already: told again
    /// what it holds once it owes them less.
    stalled: BTreeSet<(RoomKey, ScopeId)>,
}
/// One message a member holds whose writer's key this device lacks: of which room, which member holds it and through which
/// device, and whether it is the writer's word that it took it back.
struct Unkeyed {
    room: RoomKey,
    holder: ScopeId,
    peer: ScopeId,
    target: Target,
    gone: bool,
}
/// The writer's signature over a message of its own in a group, when this device has its key there.
fn sign_message(room: &RoomKey, info: &Room, id: &Id, order: u64, body: &Body) -> Option<Seal> {
    use ed25519_dalek::Signer;
    let RoomKey::Group(group) = room else {
        return None;
    };
    let writer = info.member.as_ref()?;
    let key = ed25519_dalek::SigningKey::from_bytes(&raw(info.signing.as_ref()?));
    let signature = key
        .sign(&message_signed(group, writer, id, order, body).ok()?)
        .to_bytes();
    Some(Seal {
        order,
        sig: Sig::of(&signature).ok()?,
    })
}
/// Whether `sig` is `writer`'s, by the key `room` holds for it, over `signed`: declined while that key is not known.
fn signed_by(room: &Room, writer: &ScopeId, signed: &[u8], sig: &Sig) -> Result<(), Verdict> {
    let key = room.keys.get(writer).ok_or(Verdict::Declined)?;
    ed25519_dalek::VerifyingKey::from_bytes(&raw(key))
        .map_err(|_| Verdict::Invalid)?
        .verify_strict(signed, &ed25519_dalek::Signature::from_bytes(&sig.bytes()))
        .map_err(|_| Verdict::Invalid)
}
/// Whether `id`, a message of `writer`, is one this device is not given again (see [`Room::known`]).
fn known(room: &Room, writer: &ScopeId, id: &Id) -> bool {
    room.known
        .get(writer)
        .and_then(|epochs| epochs.get(&id.epoch))
        .is_some_and(|runs| {
            runs.iter()
                .any(|(first, last)| (*first..=*last).contains(&id.no))
        })
}
/// The public half of the key made from `seed`.
fn public_key(seed: &ScopeId) -> Result<ScopeId, Fault> {
    scope_of(
        ed25519_dalek::SigningKey::from_bytes(&raw(seed))
            .verifying_key()
            .as_bytes(),
    )
}
/// Whether `key` is a public key a signature can be checked with.
fn public_valid(key: &ScopeId) -> bool {
    ed25519_dalek::VerifyingKey::from_bytes(&raw(key)).is_ok_and(|key| !key.is_weak())
}
#[derive(Default)]
struct Bucket {
    credit: u64,
    at: Option<u64>,
}
impl Bucket {
    fn charge(&mut self, now: u64, rate: u64, burst: u64) -> bool {
        let capacity = burst * 1000;
        self.credit = self.at.map_or(capacity, |at| {
            self.credit
                .saturating_add(now.saturating_sub(at).saturating_mul(rate))
                .min(capacity)
        });
        self.at = Some(now);
        if self.credit < 1000 {
            return false;
        }
        self.credit -= 1000;
        true
    }
}
#[derive(Default)]
struct Retry {
    due: u64,
    failed: u8,
}
pub(crate) struct Offer {
    pub key: Key,
    pub packet: Packet,
    pub clear: Vec<u8>,
    pub asset: Option<(String, u32, u32)>,
}

impl Engine {
    pub fn new(data: Data) -> Self {
        Self {
            data,
            ..Self::default()
        }
    }
    pub fn set_route(&mut self, peer: ScopeId, route: Route) {
        if self.routes.len() >= MAX_PEERS && !self.routes.contains_key(&peer) {
            return;
        }
        let was = self.routes.insert(peer.clone(), route) == Some(Route::Ready);
        let is = route == Route::Ready;
        if !was && is {
            for (number, job) in &self.data.jobs {
                if job.peer.as_ref() == Some(&peer) || job.to == peer {
                    self.schedule.remove(number);
                }
            }
        }
        if was != is && self.turned.len() < 2 * MAX_PEERS {
            self.turned.push((peer, is));
        }
    }
    /// Whether a device came or went since the members were last told what this device holds.
    pub fn turned(&self) -> bool {
        !self.turned.is_empty()
    }
    /// After devices came or went, tell the members of their groups what this device holds and can give: a member that
    /// came is told, and when one went the members still here are, since what it was giving them may now only come from
    /// this device. Only members this device reaches itself.
    pub fn offer_turns(&mut self) {
        let turned = std::mem::take(&mut self.turned);
        let mut owed = BTreeSet::new();
        for (group, routes) in &self.group_routes {
            for (peer, came) in &turned {
                if !routes.contains_key(peer) {
                    continue;
                }
                for (other, member) in routes {
                    if self.routes.get(other) == Some(&Route::Ready) && (other == peer) == *came {
                        owed.insert((RoomKey::Group(group.clone()), member.clone()));
                    }
                }
            }
        }
        for (room, member) in owed {
            self.owe_offer(&room, &member);
        }
    }
    /// Owe `to`, a member of `room`'s group, the list of what this device can give it, unless it already owes it one
    /// or has nothing for it. Whether it is owed it now, or there is nothing to tell.
    fn owe_offer(&mut self, room: &RoomKey, to: &ScopeId) -> bool {
        if self.offer(room, to).iter().all(Vec::is_empty)
            || self.data.jobs.values().any(|job| {
                &job.room == room
                    && &job.to == to
                    && job.key.is_none()
                    && matches!(job.work, Work::Have)
            })
        {
            return true;
        }
        // No room for it now: the member is told at the next change.
        self.add(room, vec![(to.clone(), Work::Have)], true).is_ok()
    }
    /// The message `target` names, when this device holds something of it from another member that it can give on:
    /// the message with its writer's signature, or the writer's word that it took it back.
    fn servable(&self, room: &RoomKey, target: &Target) -> Option<&Row> {
        let Actor::Member(writer) = &target.actor else {
            return None;
        };
        self.data
            .rows
            .get(&row_key(room, Some(writer), false, &target.id))
            .filter(|row| !row.mine && !row.clearing && Self::gives(row).is_some())
    }
    /// What a row lets this device give on: `false` the message itself, `true` that its writer took it back.
    fn gives(row: &Row) -> Option<bool> {
        if row.unsaid.is_some() {
            Some(true)
        } else {
            (row.body.is_some() && row.seal.is_some()).then_some(false)
        }
    }
    /// What this device can give `to` of a group: the other members' messages it holds, then those it knows their
    /// writers took back. Never anything of `to`'s own.
    fn offer(&self, room: &RoomKey, to: &ScopeId) -> [Vec<Target>; 2] {
        let mut lists = [Vec::new(), Vec::new()];
        for row in self.data.rows.values().filter(|row| {
            &row.room == room
                && !row.mine
                && !row.clearing
                && row.member.as_ref().is_some_and(|writer| writer != to)
        }) {
            if let Some(gone) = Self::gives(row) {
                lists[usize::from(gone)].push(row.target());
            }
        }
        lists
    }
    /// Whether this device asks a member for what it said of the message `target` names: the message itself, which
    /// this device neither holds nor let go of, or (`gone`) its writer's word that it took it back, which this device
    /// has not heard. Only another member's, whose key this device knows, whose writer is not here to say it itself,
    /// and that it has not just asked another member for.
    fn lacks(&self, room: &RoomKey, target: &Target, gone: bool, from: &ScopeId, now: u64) -> bool {
        self.writer_keyed(room, target) && self.would_lack(room, target, gone, from, now)
    }
    /// Whether this device knows the key of the writer of the message `target` names.
    fn writer_keyed(&self, room: &RoomKey, target: &Target) -> bool {
        let Actor::Member(writer) = &target.actor else {
            return false;
        };
        self.data
            .rooms
            .get(room)
            .is_some_and(|info| info.keys.contains_key(writer))
    }
    /// [`Engine::lacks`], but for the writer's key. A message asked of another device a moment ago is not asked again; the
    /// device it was asked of, `from` itself, saying again what it holds has given what it took on, and is asked again.
    fn would_lack(
        &self,
        room: &RoomKey,
        target: &Target,
        gone: bool,
        from: &ScopeId,
        now: u64,
    ) -> bool {
        let (RoomKey::Group(group), Actor::Member(writer)) = (room, &target.actor) else {
            return false;
        };
        let Some(info) = self.data.rooms.get(room) else {
            return false;
        };
        let key = row_key(room, Some(writer), false, &target.id);
        info.member.as_ref() != Some(writer)
            && info.group.as_ref().is_some_and(|roster| roster.has(writer))
            && match self.data.rows.get(&key) {
                // Held and not yet known as taken back: only that word is asked for.
                Some(row) => gone && row.body.is_some() && row.unsaid.is_none(),
                None => !known(info, writer, &target.id),
            }
            && self
                .group_peer(group, writer)
                .is_none_or(|peer| self.routes.get(peer) != Some(&Route::Ready))
            && self.asked.get(&(key, gone)).is_none_or(|(holder, until)| {
                holder == from || *until <= now || self.routes.get(holder) != Some(&Route::Ready)
            })
    }
    /// Ask `holder`, a member reached through `peer`, for what this device lacks of what it said it holds: the targets with
    /// whether each is the writer's word that it took the message back. Bounded, and one request to a member at a time.
    /// Whether it was asked.
    fn want(
        &mut self,
        room: &RoomKey,
        holder: &ScopeId,
        peer: &ScopeId,
        mut wanted: Vec<(Target, bool)>,
        now: u64,
    ) -> bool {
        wanted.truncate(MAX_WANT);
        if wanted.is_empty()
            || self.data.jobs.values().any(|job| {
                &job.room == room && &job.to == holder && matches!(job.work, Work::Want(_))
            })
            || self
                .add(
                    room,
                    vec![(
                        holder.clone(),
                        Work::Want(wanted.iter().map(|(target, _)| target.clone()).collect()),
                    )],
                    true,
                )
                .is_err()
        {
            return false;
        }
        self.asked.retain(|_, (_, until)| *until > now);
        if self.asked.len() + wanted.len() <= MAX_ASKED {
            for (target, gone) in &wanted {
                if let Actor::Member(writer) = &target.actor {
                    self.asked.insert(
                        (row_key(room, Some(writer), false, &target.id), *gone),
                        (peer.clone(), now.saturating_add(ASKED_MS)),
                    );
                }
            }
        }
        true
    }
    /// What members said they hold of writers whose key this device has now: asked for of one of them, one this device
    /// reaches now before others, as far as this device still lacks it. What cannot be asked now is kept for later: when the
    /// request already made of that member is answered, or the key of another writer comes.
    fn ask_unkeyed(&mut self, room: &RoomKey, now: u64) {
        let (mut keyed, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.unkeyed)
            .into_iter()
            .partition(|entry| &entry.room == room && self.writer_keyed(room, &entry.target));
        self.unkeyed = waiting;
        keyed.sort_by_key(|entry| self.routes.get(&entry.peer) != Some(&Route::Ready));
        let mut chosen: Vec<(Target, bool)> = Vec::new();
        let mut by_holder: BTreeMap<(ScopeId, ScopeId), Vec<Unkeyed>> = BTreeMap::new();
        for entry in keyed {
            let message = (entry.target.clone(), entry.gone);
            if chosen.contains(&message)
                || !self.lacks(room, &entry.target, entry.gone, &entry.peer, now)
            {
                continue;
            }
            chosen.push(message);
            by_holder
                .entry((entry.holder.clone(), entry.peer.clone()))
                .or_default()
                .push(entry);
        }
        for ((holder, peer), mut entries) in by_holder {
            // What was taken back first, then the newest messages, as a list a member sends is read.
            entries.sort_by_key(|entry| {
                (
                    std::cmp::Reverse(entry.gone),
                    std::cmp::Reverse(entry.target.id.no),
                )
            });
            let later = entries.split_off(entries.len().min(MAX_WANT));
            let wanted = entries
                .iter()
                .map(|entry| (entry.target.clone(), entry.gone))
                .collect();
            let kept = if self.want(room, &holder, &peer, wanted, now) {
                later
            } else {
                entries.into_iter().chain(later).collect()
            };
            for entry in kept {
                if self.unkeyed.len() < MAX_ASKED {
                    self.unkeyed.push(entry);
                }
            }
        }
    }
    /// A member that asked for more than this device could take on, owing too much then, is told again what this device
    /// holds once it owes that member less and has room for more at all. The member stays owed that until it is told.
    fn resume_stalled(&mut self) {
        let stalled: Vec<(RoomKey, ScopeId)> = self.stalled.iter().cloned().collect();
        for (room, member) in stalled {
            let owed = self
                .data
                .jobs
                .values()
                .filter(|job| job.to == member)
                .count();
            if owed >= MAX_PER_DEST + 4 || self.data.jobs.len() >= MAX_JOBS + CONTROL_RESERVE {
                continue;
            }
            if self.owe_offer(&room, &member) {
                self.stalled.remove(&(room, member));
            }
        }
    }
    /// Never be given `id`, a message of `writer` in a group, by a member that holds it. The runs kept for one writer
    /// are bounded: past the bound the two nearest are joined, which also names the few numbers between them.
    fn remember(&mut self, room: &RoomKey, writer: &ScopeId, id: &Id) {
        let Some(info) = self.data.rooms.get_mut(room).filter(|info| {
            info.member.as_ref() != Some(writer)
                && info.group.as_ref().is_some_and(|roster| roster.has(writer))
        }) else {
            return;
        };
        let epochs = info.known.entry(writer.clone()).or_default();
        if !epochs.contains_key(&id.epoch) && epochs.len() >= MAX_KNOWN_EPOCHS {
            return;
        }
        let runs = epochs.entry(id.epoch.clone()).or_default();
        runs.push((id.no, id.no));
        runs.sort_unstable();
        let mut joined: Vec<(u64, u64)> = Vec::with_capacity(runs.len());
        for (first, last) in runs.drain(..) {
            match joined.last_mut() {
                Some(end) if first <= end.1.saturating_add(1) => end.1 = end.1.max(last),
                _ => joined.push((first, last)),
            }
        }
        while joined.len() > MAX_KNOWN {
            let at = (1..joined.len())
                .min_by_key(|at| joined[*at].0 - joined[*at - 1].1)
                .unwrap_or(1);
            let (_, last) = joined.remove(at);
            joined[at - 1].1 = last;
        }
        *runs = joined;
    }
    /// Remove a row. A group message of another member that was here is not given to this device again.
    fn drop_row(&mut self, key: &str) {
        if let Some(row) = self.data.rows.remove(key)
            && !row.mine
            && let Some(writer) = &row.member
        {
            self.remember(&row.room, writer, &row.key);
        }
    }
    /// The writer of a message this device owes members took it back: what was begun under a key is told under a new one,
    /// so that a member that already answered for the message does not answer the withdrawal with that answer.
    fn rekey_hands(&mut self, room: &RoomKey, writer: &ScopeId, id: &Id) {
        for (number, job) in self.data.jobs.iter_mut().filter(|(_, job)| {
            &job.room == room
                && job.key.is_some()
                && matches!(&job.work, Work::Hand(target)
                    if target.actor == Actor::Member(writer.clone()) && &target.id == id)
        }) {
            job.key = None;
            job.offset = None;
            self.schedule.remove(number);
        }
    }
    /// Let go of what this device owed a member of a message it can no longer give: removed here, deleted, or taken
    /// back by its writer.
    fn settle_hands(&mut self) {
        let dead: Vec<u64> = self
            .data
            .jobs
            .iter()
            .filter(|(_, job)| {
                matches!(&job.work, Work::Hand(target) if self.servable(&job.room, target).is_none())
            })
            .map(|(number, _)| *number)
            .collect();
        for number in dead {
            self.data.jobs.remove(&number);
            self.schedule.remove(&number);
        }
    }
    /// Whose message this is and which device it is counted against. From its writer: the writer's. From a member that
    /// holds it and names its writer: that writer's, only when the writer's signature, by the key the creator passed
    /// on, is over all of it. This device's own message, one it let go of, and one whose writer's key it does not know
    /// are declined, whatever the member that gives it says.
    fn author(
        &self,
        room: &RoomKey,
        peer: &ScopeId,
        actor: Option<&ScopeId>,
        message: &IncomingMessage,
    ) -> Result<(Option<ScopeId>, ScopeId), Verdict> {
        let Some(writer) = &message.writer else {
            return Ok((actor.cloned(), peer.clone()));
        };
        let (RoomKey::Group(group), Some(info), Some(seal)) =
            (room, self.data.rooms.get(room), &message.seal)
        else {
            return Err(Verdict::Invalid);
        };
        if actor == Some(writer) || !info.group.as_ref().is_some_and(|roster| roster.has(writer)) {
            return Err(Verdict::Invalid);
        }
        if info.member.as_ref() == Some(writer) || known(info, writer, &message.id) {
            return Err(Verdict::Declined);
        }
        let signed = message_signed(group, writer, &message.id, message.order, &message.body)
            .map_err(|_| Verdict::Invalid)?;
        signed_by(info, writer, &signed, &seal.sig)?;
        Ok((
            Some(writer.clone()),
            self.group_peer(group, writer).unwrap_or(writer).clone(),
        ))
    }
    /// The answer for a message this device already has a row for, whoever brings it; none when it has no row.
    fn already(
        &self,
        room: &RoomKey,
        author: Option<&ScopeId>,
        peer: &ScopeId,
        message: &IncomingMessage,
    ) -> Option<Verdict> {
        let row = self
            .data
            .rows
            .get(&row_key(room, author, false, &message.id))?;
        let group = matches!(room, RoomKey::Group(_));
        Some(match &row.body {
            // A message placed at the bound keeps a lower order here than the one it was sent with. In a group a
            // message is its writer's whoever brings it: the writer itself, or a member that held it.
            Some(body)
                if body == &message.body
                    && row.order <= message.order
                    && (group || row.from.as_ref() == Some(peer)) =>
            {
                Verdict::Applied
            }
            // Deleted here: not taken again from a member that still holds it.
            None if message.writer.is_some() => Verdict::Applied,
            _ => Verdict::Invalid,
        })
    }
    /// A withdrawn grant holds previously attempted work, not a never-started offline message.
    pub fn hold_revoked(&mut self, admitted: impl Fn(&ScopeId) -> bool) {
        for job in self.data.jobs.values_mut() {
            if job.peer.as_ref().is_some_and(|peer| !admitted(peer)) {
                job.held = true;
            }
        }
    }
    pub fn set_group_routes(
        &mut self,
        group: ScopeId,
        own: ScopeId,
        known: BTreeMap<ScopeId, ScopeId>,
    ) {
        if self.group_routes.len() > MAX_GROUPS && !self.group_routes.contains_key(&group) {
            return;
        }
        self.group_self.insert(group.clone(), own);
        // A member newly reached in this group, its route ready, came for this group even when its route did not change:
        // after a mapping that failed, say.
        let before = self.group_routes.get(&group);
        let came: Vec<ScopeId> = known
            .keys()
            .filter(|peer| {
                before.is_none_or(|routes| !routes.contains_key(*peer))
                    && self.routes.get(*peer) == Some(&Route::Ready)
            })
            .cloned()
            .collect();
        for peer in came {
            if self.turned.len() < 2 * MAX_PEERS {
                self.turned.push((peer, true));
            }
        }
        self.group_routes.insert(group, known);
    }
    pub fn clear_group_routes(&mut self, group: &ScopeId) {
        self.group_routes.remove(group);
        self.group_self.remove(group);
    }
    pub fn collect_groups(&mut self) {
        self.group_routes
            .retain(|g, _| self.data.rooms.contains_key(&RoomKey::Group(g.clone())));
        self.group_self
            .retain(|g, _| self.group_routes.contains_key(g));
    }
    fn auth_group(&self, group: &ScopeId, peer: &ScopeId) -> Option<&ScopeId> {
        self.direct_member(group, peer)
            .or_else(|| self.relayed_member(group, peer))
    }
    /// The member a device this one reaches itself is in `group`.
    fn direct_member(&self, group: &ScopeId, peer: &ScopeId) -> Option<&ScopeId> {
        self.group_routes.get(group).and_then(|map| map.get(peer))
    }
    /// A member this device reaches only through another member has no device of its own here: wherever a device is
    /// named (a lane, a cursor, a route), such a member is named by its member id. Only what its signature was checked
    /// on is ever applied under that name (see [`Self::relay_accept`]).
    fn relayed_member(&self, group: &ScopeId, peer: &ScopeId) -> Option<&ScopeId> {
        let room = self.data.rooms.get(&RoomKey::Group(group.clone()))?;
        let found = room.group.as_ref()?.roster.iter().find(|m| &m.id == peer)?;
        (room.member.as_ref() != Some(peer)).then_some(&found.id)
    }
    pub fn group_member(&self, group: &ScopeId, peer: &ScopeId) -> Option<&ScopeId> {
        self.auth_group(group, peer)
    }
    pub fn group_peer(&self, group: &ScopeId, member: &ScopeId) -> Option<&ScopeId> {
        self.group_routes
            .get(group)?
            .iter()
            .find_map(|(peer, id)| (id == member).then_some(peer))
    }
    pub fn open_room(&mut self, room: RoomKey) -> Result<(), Fault> {
        if self.data.rooms.contains_key(&room) {
            return Ok(());
        }
        if !matches!(room, RoomKey::Direct(_)) {
            return Err(Fault::Missing);
        }
        if !self.rooms_cap(&room) {
            return Err(Fault::Quota);
        }
        let recent = self.next_recent();
        self.data.rooms.insert(
            room,
            Room {
                recent,
                ..Room::default()
            },
        );
        Ok(())
    }
    fn destinations(&self, room: &RoomKey) -> Result<Vec<ScopeId>, Fault> {
        match room {
            RoomKey::Direct(peer) => Ok(vec![peer.clone()]),
            RoomKey::Group(_) => {
                let state = self.data.rooms.get(room).ok_or(Fault::Missing)?;
                let group = state.group.as_ref().ok_or(Fault::Missing)?;
                Ok(group
                    .roster
                    .iter()
                    .filter(|m| Some(&m.id) != state.member.as_ref())
                    .map(|m| m.id.clone())
                    .collect())
            }
        }
    }
    fn local_row(&self, room: &RoomKey, id: &Id) -> Option<&Row> {
        let member = self.data.rooms.get(room)?.member.as_ref();
        self.data
            .rows
            .get(&row_key(room, member, true, id))
            .filter(|row| row.mine)
    }
    /// The place of the conversation made or written in now: after every other on this device.
    fn next_recent(&self) -> u64 {
        self.data
            .rooms
            .values()
            .map(|room| room.recent)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }
    /// The conversations kept first in this device's list, in the order they are kept in.
    pub fn pinned_rooms(&self) -> Vec<&RoomKey> {
        let mut pinned: Vec<_> = self
            .data
            .rooms
            .iter()
            .filter_map(|(key, room)| Some((room.pinned?, key)))
            .collect();
        pinned.sort();
        pinned.into_iter().map(|(_, key)| key).collect()
    }
    /// Keep `room` first in this device's list, after those already kept there, or stop keeping it there. No more than
    /// [`MAX_PINNED`] are kept first, so that the list always has room for the conversations written in last.
    pub fn pin_room(&mut self, room: &RoomKey, pin: bool) -> Result<(), Fault> {
        let pinned = self.pinned_rooms().len();
        let last = self
            .data
            .rooms
            .values()
            .filter_map(|room| room.pinned)
            .max();
        let info = self.data.rooms.get_mut(room).ok_or(Fault::Missing)?;
        info.pinned = match (pin, info.pinned) {
            (false, _) => None,
            (true, None) if pinned >= MAX_PINNED => return Err(Fault::Quota),
            (true, None) => Some(last.map_or(1, |place| place.saturating_add(1))),
            (true, kept) => kept,
        };
        Ok(())
    }
    /// Put a pinned `room` before the pinned `before`, or after the last of the pinned ones when there is none: the others
    /// keep their order. Only pinned conversations are put anywhere.
    pub fn place_pin(&mut self, room: &RoomKey, before: Option<&RoomKey>) -> Result<(), Fault> {
        let mut order: Vec<RoomKey> = self.pinned_rooms().into_iter().cloned().collect();
        let at = order
            .iter()
            .position(|key| key == room)
            .ok_or(Fault::Missing)?;
        let moved = order.remove(at);
        let to = match before {
            Some(before) => order
                .iter()
                .position(|key| key == before)
                .ok_or(Fault::Missing)?,
            None => order.len(),
        };
        order.insert(to, moved);
        for (place, key) in (1_u64..).zip(&order) {
            if let Some(info) = self.data.rooms.get_mut(key) {
                info.pinned = Some(place);
            }
        }
        Ok(())
    }
    /// Pin the message at `key` in its conversation on this device, as the newest pinned there, or unpin it. Only a
    /// message that still says something is pinned, and no more than [`MAX_PINNED`] in a conversation.
    pub fn pin_row(&mut self, room: &RoomKey, key: &str, pin: bool) -> Result<(), Fault> {
        let pinned: Vec<u64> = self
            .data
            .rows
            .values()
            .filter(|row| &row.room == room && row.body.is_some())
            .filter_map(|row| row.pinned)
            .collect();
        let row = self
            .data
            .rows
            .get_mut(key)
            .filter(|row| &row.room == room)
            .ok_or(Fault::Missing)?;
        row.pinned = match (pin, row.pinned) {
            (false, _) => None,
            (true, Some(kept)) => Some(kept),
            (true, None) if row.body.is_none() => return Err(Fault::Missing),
            (true, None) if pinned.len() >= MAX_PINNED => return Err(Fault::Quota),
            (true, None) => Some(
                pinned
                    .into_iter()
                    .max()
                    .map_or(1, |last| last.saturating_add(1)),
            ),
        };
        Ok(())
    }
    fn rooms_cap(&self, key: &RoomKey) -> bool {
        self.data.rooms.contains_key(key)
            || self.data.rooms.len() < MAX_ROOMS
                && (!matches!(key, RoomKey::Group(_))
                    || self
                        .data
                        .rooms
                        .keys()
                        .filter(|r| matches!(r, RoomKey::Group(_)))
                        .count()
                        < MAX_GROUPS)
    }
    fn rows_cap(&self, room: &RoomKey) -> bool {
        self.data.rows.len() < MAX_ROWS
            && self.data.rows.values().filter(|r| &r.room == room).count() < MAX_ROOM_ROWS
    }
    fn asset_fits(&self, body: &Body, peer: Option<&ScopeId>) -> bool {
        let bytes = |b: &Body| {
            b.attachments
                .iter()
                .map(|a| u64::from(a.bytes))
                .sum::<u64>()
        };
        if body.attachments.is_empty() {
            return true;
        }
        let mut total = bytes(body);
        let mut received = bytes(body);
        for r in self.data.rows.values() {
            let n = r.body.as_ref().map_or(0, bytes);
            total += n;
            if peer.is_some_and(|p| r.from.as_ref() == Some(p)) {
                received += n;
            }
        }
        total <= MAX_ASSETS && received <= MAX_PEER_ASSETS
    }
    fn add(
        &mut self,
        room: &RoomKey,
        batch: Vec<(ScopeId, Work)>,
        control: bool,
    ) -> Result<(), Fault> {
        let limit = MAX_JOBS + if control { CONTROL_RESERVE } else { 0 };
        if self.data.jobs.len() + batch.len() > limit
            || self.data.next_job.checked_add(batch.len() as u64).is_none()
        {
            return Err(Fault::Quota);
        }
        let mut counts = BTreeMap::new();
        for job in self.data.jobs.values() {
            *counts.entry(&job.to).or_insert(0usize) += 1;
        }
        for (to, _) in &batch {
            let count = counts.entry(to).or_default();
            *count += 1;
            if *count > MAX_PER_DEST + if control { 4 } else { 0 } {
                return Err(Fault::Quota);
            }
        }
        for (to, work) in batch {
            self.data.next_job += 1;
            self.data.jobs.insert(
                self.data.next_job,
                Job {
                    room: room.clone(),
                    to,
                    work,
                    peer: None,
                    key: None,
                    held: false,
                    offset: None,
                },
            );
        }
        Ok(())
    }
    /// For a test: owe `to` as much as it may be owed, control work included, whatever the work.
    #[cfg(test)]
    pub(crate) fn fill_outbox_for(&mut self, room: &RoomKey, to: &ScopeId) {
        while self
            .add(room, vec![(to.clone(), Work::Define)], true)
            .is_ok()
        {}
    }
    pub fn create_group(&mut self, group: Group, own: ScopeId) -> Result<RoomKey, Fault> {
        let room = RoomKey::Group(group.id.clone());
        if !group.valid() || group.creator != own || self.data.rooms.contains_key(&room) {
            return Err(Fault::Invalid);
        }
        if !self.rooms_cap(&room) {
            return Err(Fault::Quota);
        }
        self.add(
            &room,
            group
                .roster
                .iter()
                .filter(|m| m.id != own)
                .map(|m| (m.id.clone(), Work::Define))
                .collect(),
            false,
        )?;
        self.data.rooms.insert(
            room.clone(),
            Room {
                group: Some(group),
                member: Some(own),
                recent: self.next_recent(),
                ..Room::default()
            },
        );
        Ok(room)
    }
    /// The group in which `peer` names a member other than this device: what a member reached only through another is
    /// named by wherever a device is named.
    pub fn relayed_group(&self, peer: &ScopeId) -> Option<&ScopeId> {
        self.data.rooms.iter().find_map(|(key, room)| match key {
            RoomKey::Group(group)
                if room.member.as_ref() != Some(peer)
                    && room.group.as_ref().is_some_and(|info| info.has(peer)) =>
            {
                Some(group)
            }
            _ => None,
        })
    }
    /// This device's own member id in `group`.
    pub fn own_member(&self, group: &ScopeId) -> Option<&ScopeId> {
        self.data
            .rooms
            .get(&RoomKey::Group(group.clone()))?
            .member
            .as_ref()
    }
    /// Whether `member` is reached through another member now.
    pub fn reached_through(&self, member: &ScopeId) -> bool {
        self.relayed_group(member).is_some() && self.routes.get(member) == Some(&Route::Ready)
    }
    /// The groups this device is in and has no signing key for yet.
    pub fn unkeyed_groups(&self) -> Vec<ScopeId> {
        self.data
            .rooms
            .iter()
            .filter_map(|(key, room)| match key {
                RoomKey::Group(group)
                    if room.group.is_some() && room.member.is_some() && room.signing.is_none() =>
                {
                    Some(group.clone())
                }
                _ => None,
            })
            .collect()
    }
    /// Take `seed` as this device's signing key in `group`, and owe the creator its public half.
    pub fn adopt_key(&mut self, group: &ScopeId, seed: ScopeId) -> Result<(), Fault> {
        let key = RoomKey::Group(group.clone());
        let room = self.data.rooms.get(&key).ok_or(Fault::Missing)?;
        let (Some(info), Some(own)) = (room.group.as_ref(), room.member.clone()) else {
            return Err(Fault::Invalid);
        };
        if room.signing.is_some() {
            return Ok(());
        }
        let creator = info.creator.clone();
        let public = public_key(&seed)?;
        if own != creator {
            self.add(&key, vec![(creator, Work::Key)], true)?;
        }
        let room = self.data.rooms.get_mut(&key).ok_or(Fault::Missing)?;
        room.signing = Some(seed);
        room.keys.insert(own, public);
        Ok(())
    }
    /// The creator owes every other member the keys it knows, in place of what it owed them of an older list and had
    /// not begun to send.
    fn announce_keys(&mut self, room: &RoomKey) -> Result<(), Fault> {
        let Some(info) = self.data.rooms.get(room) else {
            return Ok(());
        };
        let (Some(group), Some(own)) = (info.group.as_ref(), info.member.as_ref()) else {
            return Ok(());
        };
        if own != &group.creator {
            return Ok(());
        }
        let batch: Vec<_> = group
            .roster
            .iter()
            .filter(|m| &m.id != own)
            .map(|m| (m.id.clone(), Work::Keys))
            .collect();
        self.data.jobs.retain(|_, job| {
            &job.room != room || job.key.is_some() || !matches!(job.work, Work::Keys)
        });
        self.add(room, batch, true)
    }
    /// The members of its groups this device reaches only through another member and whose key it knows, each with its
    /// group: those it reaches itself are never among them, except while it still owes one work it began this way.
    pub fn relayed_peers(&self) -> Vec<(ScopeId, ScopeId)> {
        let mut found = Vec::new();
        for (key, room) in &self.data.rooms {
            let (RoomKey::Group(id), Some(group), Some(own)) = (key, &room.group, &room.member)
            else {
                continue;
            };
            if room.signing.is_none() {
                continue;
            }
            for member in &group.roster {
                if &member.id != own
                    && room.keys.contains_key(&member.id)
                    && (self.group_peer(id, &member.id).is_none()
                        || self
                            .data
                            .jobs
                            .values()
                            .any(|job| job.peer.as_ref() == Some(&member.id)))
                {
                    found.push((member.id.clone(), id.clone()));
                }
            }
        }
        found
    }
    /// The devices this one reaches itself that are other members of `group` and ready, except `to`: each can be asked
    /// to pass something on.
    pub fn relays(&self, group: &ScopeId, to: &ScopeId) -> Vec<ScopeId> {
        self.group_routes
            .get(group)
            .into_iter()
            .flatten()
            .filter(|(peer, member)| *member != to && self.routes.get(*peer) == Some(&Route::Ready))
            .map(|(peer, _)| peer.clone())
            .collect()
    }
    /// What this device sends `to`, a member of `group` it reaches only through another: `inner` with who wrote it and
    /// who it is for beside it, signed. `None` when this device has no key in that group.
    pub fn relay_seal(&self, group: &ScopeId, to: &ScopeId, inner: &[u8]) -> Option<Vec<u8>> {
        use ed25519_dalek::Signer;
        let room = self.data.rooms.get(&RoomKey::Group(group.clone()))?;
        let from = room.member.as_ref()?;
        let key = ed25519_dalek::SigningKey::from_bytes(&raw(room.signing.as_ref()?));
        let signature = key.sign(&relay_signed(group, from, to, inner)).to_bytes();
        relay_encode(&Relayed {
            group: group.clone(),
            from: from.clone(),
            to: to.clone(),
            signature,
            inner,
        })
        .ok()
    }
    /// Whether what arrived through `sender`, a member this device reaches itself, is for this device and was written
    /// by the member it names: that member's signature, by the key the creator passed on, is over all of it.
    /// `Missing` while that key is not known here yet: nothing is taken on the word of the member in between.
    pub fn relay_accept(&self, sender: &ScopeId, relayed: &Relayed<'_>) -> Result<(), Fault> {
        let room = self
            .data
            .rooms
            .get(&RoomKey::Group(relayed.group.clone()))
            .ok_or(Fault::Missing)?;
        let group = room.group.as_ref().ok_or(Fault::Missing)?;
        let through = self
            .direct_member(&relayed.group, sender)
            .ok_or(Fault::Invalid)?;
        if room.member.as_ref() != Some(&relayed.to)
            || through == &relayed.from
            || !group.has(through)
            || !group.has(&relayed.from)
        {
            return Err(Fault::Invalid);
        }
        let key = room.keys.get(&relayed.from).ok_or(Fault::Missing)?;
        let key = ed25519_dalek::VerifyingKey::from_bytes(&raw(key)).map_err(|_| Fault::Invalid)?;
        key.verify_strict(
            &relay_signed(&relayed.group, &relayed.from, &relayed.to, relayed.inner),
            &ed25519_dalek::Signature::from_bytes(&relayed.signature),
        )
        .map_err(|_| Fault::Invalid)
    }
    /// Whether this device passes on what `sender` wrote for another member of a group all three are in: `sender` must
    /// be the device this one reaches itself for the member named as the writer, and the member it is for must be
    /// reached and ready here. The device to hand it to. Nothing is read of it and nothing is kept.
    pub fn relay_for(
        &mut self,
        sender: &ScopeId,
        relayed: &Relayed<'_>,
        now: u64,
    ) -> Result<ScopeId, Fault> {
        let room = self
            .data
            .rooms
            .get(&RoomKey::Group(relayed.group.clone()))
            .ok_or(Fault::Missing)?;
        let group = room.group.as_ref().ok_or(Fault::Missing)?;
        if self.direct_member(&relayed.group, sender) != Some(&relayed.from)
            || !group.has(&relayed.from)
            || !group.has(&relayed.to)
            || room.member.as_ref() == Some(&relayed.to)
        {
            return Err(Fault::Invalid);
        }
        let peer = self
            .group_peer(&relayed.group, &relayed.to)
            .filter(|peer| self.routes.get(*peer) == Some(&Route::Ready))
            .cloned()
            .ok_or(Fault::Missing)?;
        // What is passed on counts as the heaviest thing its writer may send here: a piece of a file.
        if !self.rate(sender, 1, now) {
            return Err(Fault::Rate);
        }
        Ok(peer)
    }
    pub fn offer_group(&mut self, room: &RoomKey, to: ScopeId) -> Result<(), Fault> {
        let info = self.data.rooms.get(room).ok_or(Fault::Missing)?;
        let group = info.group.as_ref().ok_or(Fault::Invalid)?;
        if info.member.as_ref() != Some(&group.creator) || to == group.creator || !group.has(&to) {
            return Err(Fault::Invalid);
        }
        if self
            .data
            .jobs
            .values()
            .any(|j| &j.room == room && j.to == to && matches!(j.work, Work::Define))
        {
            return Ok(());
        }
        self.add(room, vec![(to, Work::Define)], true)
    }
    pub fn queue(
        &mut self,
        room: RoomKey,
        origin: ScopeId,
        mut body: Body,
        asset: Option<String>,
    ) -> Result<Id, Fault> {
        // The minute it is sent, so the other device shows when it was written, not when it got there.
        body.sent = self.wall.map(|wall| wall.unix_minute);
        if !body.valid() || body.attachments.is_empty() == asset.is_some() {
            return Err(Fault::Invalid);
        }
        if !self.rooms_cap(&room) || !self.rows_cap(&room) || !self.asset_fits(&body, None) {
            return Err(Fault::Quota);
        }
        if self
            .data
            .jobs
            .values()
            .filter_map(|j| match &j.work {
                Work::Message(id) => Some((&j.room, id)),
                _ => None,
            })
            .collect::<BTreeSet<_>>()
            .len()
            >= MAX_PENDING
        {
            return Err(Fault::Quota);
        }
        let destinations = self.destinations(&room)?;
        let mut info = self.data.rooms.get(&room).cloned().unwrap_or_default();
        info.recent = self.next_recent();
        info.sequence = info.sequence.checked_add(1).ok_or(Fault::Quota)?;
        info.order = info
            .order
            .checked_add(1)
            .filter(|&v| v <= MAX_ORDER)
            .ok_or(Fault::Quota)?;
        let key = Id {
            epoch: info.origin.get_or_insert(origin).clone(),
            no: info.sequence,
        };
        let mut jobs = Vec::new();
        for to in &destinations {
            if info
                .group
                .as_ref()
                .is_some_and(|group| info.member.as_ref() == Some(&group.creator))
                && !info.introduced.contains(to)
                && !self
                    .data
                    .jobs
                    .values()
                    .any(|j| j.room == room && &j.to == to && matches!(j.work, Work::Define))
            {
                jobs.push((to.clone(), Work::Define));
            }
            jobs.push((to.clone(), Work::Message(key.clone())));
        }
        self.add(&room, jobs, false)?;
        let seal = sign_message(&room, &info, &key, info.order, &body);
        let row = Row {
            room: room.clone(),
            key: key.clone(),
            order: info.order,
            mine: true,
            member: info.member.clone(),
            from: None,
            body: Some(body),
            asset,
            delivery: destinations
                .into_iter()
                .map(|to| (to, Delivery::Queued))
                .collect(),
            removed: BTreeMap::new(),
            reactions: BTreeMap::new(),
            seen: false,
            at: self.wall,
            clearing: false,
            seal,
            unsaid: None,
            pinned: None,
        };
        self.data.rows.insert(row.storage_key(), row);
        self.data.rooms.insert(room, info);
        Ok(key)
    }
    pub fn options(&self, room: &RoomKey, id: &Id) -> &'static [Delete] {
        let Some(row) = self.local_row(room, id).filter(|row| row.body.is_some()) else {
            return &[];
        };
        if row.delivery.values().any(|d| d.delivered()) {
            &[Delete::Local, Delete::Everyone]
        } else if row.delivery.values().any(|d| *d == Delivery::Unconfirmed) {
            &[]
        } else {
            &[Delete::Unsent]
        }
    }
    pub fn delete(&mut self, room: &RoomKey, id: &Id, choice: Delete) -> Result<(), Fault> {
        if !self.options(room, id).contains(&choice) {
            return Err(Fault::NotDelivered);
        }
        let row = self.local_row(room, id).ok_or(Fault::Missing)?;
        let key = row.storage_key();
        let former = row.target();
        // In a group a member may have been given the message by another member that held it, so every member is asked
        // to remove it, not only those this device delivered it to.
        let everyone = choice == Delete::Everyone && matches!(room, RoomKey::Group(_));
        let recipients: Vec<_> = row
            .delivery
            .iter()
            .filter(|(_, d)| everyone || d.delivered() || **d == Delivery::Unconfirmed)
            .map(|(p, _)| p.clone())
            .collect();
        if choice == Delete::Everyone {
            self.add(
                room,
                recipients
                    .iter()
                    .map(|to| (to.clone(), Work::Delete(id.clone())))
                    .collect(),
                true,
            )?;
        }
        self.data.jobs.retain(|_, job| {
            &job.room != room
                || !matches!(&job.work, Work::Message(message) if message == id)
                    && !matches!(&job.work, Work::React {target,..} if target == &former)
        });
        // In a group, taking a message back from everyone is signed, so a member that hears of it can tell the others.
        let unsaid = (choice == Delete::Everyone)
            .then(|| match (room, self.data.rooms.get(room)) {
                (RoomKey::Group(group), Some(info)) => {
                    use ed25519_dalek::Signer;
                    let writer = info.member.as_ref()?;
                    let key = ed25519_dalek::SigningKey::from_bytes(&raw(info.signing.as_ref()?));
                    Sig::of(&key.sign(&delete_signed(group, writer, id)).to_bytes()).ok()
                }
                _ => None,
            })
            .flatten();
        if choice == Delete::Unsent {
            self.data.rows.remove(&key);
        } else if let Some(row) = self.data.rows.get_mut(&key) {
            row.body = None;
            row.pinned = None;
            row.asset = None;
            row.seal = None;
            row.unsaid = unsaid;
            row.reactions.clear();
            row.removed = recipients
                .into_iter()
                .map(|to| {
                    (
                        to,
                        if choice == Delete::Everyone {
                            Removal::Pending
                        } else {
                            Removal::LocalOnly
                        },
                    )
                })
                .collect();
        }
        self.settle_clears(room);
        Ok(())
    }
    pub fn clear(&mut self, room: &RoomKey, remote: bool, purge: bool) -> Result<(), Fault> {
        if !self.data.rooms.contains_key(room) {
            return Err(Fault::Missing);
        }
        let mut batch = Vec::new();
        if remote && !purge {
            for to in self.destinations(room)? {
                let targets: Vec<_> = self
                    .data
                    .rows
                    .values()
                    .filter(|row| {
                        &row.room == room
                            && if row.mine {
                                row.delivery.get(&to).is_some_and(|d| d.delivered())
                            } else {
                                matches!(room, RoomKey::Group(_)) || row.from.as_ref() == Some(&to)
                            }
                    })
                    .map(Row::target)
                    .collect();
                if !targets.is_empty() {
                    batch.push((to, Work::Clear(targets)));
                }
            }
        }
        let mut old = std::mem::take(&mut self.data.jobs);
        // What the members owe each other of their keys is no part of the conversation that is cleared.
        self.data.jobs = old
            .extract_if(.., |_, job| {
                &job.room != room || !purge && matches!(job.work, Work::Key | Work::Keys)
            })
            .collect();
        let pending = batch
            .iter()
            .map(|(to, _)| (to.clone(), Removal::Pending))
            .collect();
        if let Err(error) = self.add(room, batch, true) {
            self.data.jobs.append(&mut old);
            return Err(error);
        }
        let gone: Vec<_> = self
            .data
            .rows
            .iter()
            .filter(|(_, row)| &row.room == room)
            .map(|(key, _)| key.clone())
            .collect();
        for key in gone {
            if purge {
                self.data.rows.remove(&key);
            } else {
                self.drop_row(&key);
            }
        }
        if purge {
            if let Some(Room {
                group: Some(group), ..
            }) = self.data.rooms.remove(room)
            {
                // Each member reached through another had a lane of its own, named by its id in this group: with the
                // group gone nothing is sent on it again, so its slot is given back. What arrives is still checked against
                // what was received before (the cursors stay), so nothing old can be played in again.
                let owed: BTreeSet<_> = self
                    .data
                    .jobs
                    .values()
                    .filter_map(|job| job.peer.clone())
                    .collect();
                for member in &group.roster {
                    if !owed.contains(&member.id) {
                        self.data.lanes.remove(&member.id);
                    }
                }
            }
            self.collect_groups();
        } else if let Some(info) = self.data.rooms.get_mut(room) {
            info.cleared = pending;
        }
        Ok(())
    }
    pub fn observe_rows(
        &mut self,
        room: &RoomKey,
        keys: &[String],
        visible: bool,
        foreground: bool,
    ) -> Result<(), Fault> {
        if !visible || !foreground {
            return Ok(());
        }
        if keys.len() > 8 {
            return Err(Fault::Invalid);
        }
        let mut selected = BTreeSet::new();
        let mut batch = Vec::new();
        for key in keys {
            let Some(row) =
                self.data.rows.get(key).filter(|row| {
                    &row.room == room && !row.mine && !row.seen && row.body.is_some()
                })
            else {
                continue;
            };
            if !selected.insert(key) {
                continue;
            }
            let to = row
                .member
                .as_ref()
                .or(row.from.as_ref())
                .ok_or(Fault::Invalid)?;
            batch.push((to.clone(), Work::Seen(row.target())));
            // Callers report the exact row, including its author, not just an origin counter.
        }
        self.add(room, batch, true)?;
        for key in selected {
            if let Some(row) = self.data.rows.get_mut(key) {
                row.seen = true;
            }
        }
        Ok(())
    }
    pub fn react(
        &mut self,
        room: &RoomKey,
        row_key: &str,
        emoji: Option<String>,
    ) -> Result<(), Fault> {
        if emoji
            .as_deref()
            .is_some_and(|emoji| !EMOJI.contains(&emoji))
        {
            return Err(Fault::Invalid);
        }
        let row = self
            .data
            .rows
            .get(row_key)
            .filter(|r| &r.room == room && r.body.is_some() && !r.clearing)
            .ok_or(Fault::Missing)?;
        let target = row.target();
        let actor = self
            .data
            .rooms
            .get(room)
            .and_then(|state| state.member.as_ref())
            .map(ScopeId::as_str)
            .unwrap_or("self")
            .to_owned();
        let revision = row
            .reactions
            .get(&actor)
            .map_or(Some(1), |old| old.revision.checked_add(1))
            .ok_or(Fault::Quota)?;
        let targets = self.destinations(room)?;
        self.add(
            room,
            targets
                .into_iter()
                .map(|to| {
                    (
                        to,
                        Work::React {
                            target: target.clone(),
                            revision,
                            emoji: emoji.clone(),
                        },
                    )
                })
                .collect(),
            true,
        )?;
        self.data
            .rows
            .get_mut(row_key)
            .ok_or(Fault::Missing)?
            .reactions
            .insert(actor, Reaction { revision, emoji });
        Ok(())
    }

    fn matches_destination(&self, job: &Job, peer: &ScopeId) -> bool {
        if let Some(p) = &job.peer {
            return p == peer;
        }
        match &job.room {
            RoomKey::Direct(local) => local == peer,
            RoomKey::Group(g) => self.auth_group(g, peer) == Some(&job.to),
        }
    }
    fn next_job(&self, peer: &ScopeId) -> Option<(&u64, &Job)> {
        self.data
            .jobs
            .iter()
            .filter(|(_, job)| {
                self.matches_destination(job, peer)
                    && (!job.held || job.key.is_some())
                    // A message this device can no longer give is not sent.
                    && !matches!(&job.work, Work::Hand(target) if self.servable(&job.room, target).is_none())
            })
            .min_by_key(|(n, job)| (job.key.is_none(), **n))
    }
    pub fn lane_epoch(&self, peer: &ScopeId) -> Option<&ScopeId> {
        self.data.lanes.get(peer).map(|lane| &lane.epoch)
    }
    /// Earliest retry for this lane; new work is due immediately, and unusable lanes have no timer.
    pub fn dispatch_at(&self, peer: &ScopeId) -> Option<u64> {
        if self.routes.get(peer) != Some(&Route::Ready) {
            return None;
        }
        let (number, job) = self.next_job(peer)?;
        (!job.held).then(|| self.schedule.get(number).map_or(0, |retry| retry.due))
    }
    pub fn next(
        &mut self,
        peer: &ScopeId,
        now: u64,
        fresh: ScopeId,
    ) -> Result<Option<Offer>, Fault> {
        if self.routes.get(peer) != Some(&Route::Ready) {
            return Ok(None);
        }
        self.schedule.retain(|n, _| self.data.jobs.contains_key(n));
        let Some((&number, job)) = self.next_job(peer) else {
            return Ok(None);
        };
        if job.held || self.schedule.get(&number).is_some_and(|r| r.due > now) {
            return Ok(None);
        }
        let (room, to, work, offset) = (
            job.room.clone(),
            job.to.clone(),
            job.work.clone(),
            job.offset,
        );
        let key = if let Some(key) = &job.key {
            key.clone()
        } else {
            if self.data.lanes.len() >= MAX_PEERS && !self.data.lanes.contains_key(peer) {
                return Err(Fault::Quota);
            }
            let lane = self.data.lanes.entry(peer.clone()).or_insert(Lane {
                epoch: fresh,
                sequence: 0,
            });
            lane.sequence = lane.sequence.checked_add(1).ok_or(Fault::Quota)?;
            let key = Key {
                epoch: lane.epoch.clone(),
                seq: lane.sequence,
                operation: number,
            };
            let job = self.data.jobs.get_mut(&number).ok_or(Fault::Missing)?;
            job.peer = Some(peer.clone());
            job.key = Some(key.clone());
            key
        };
        let mut payload = Vec::new();
        let mut asset = None;
        let change = match work {
            Work::Define => Op::Define {
                group: self
                    .data
                    .rooms
                    .get(&room)
                    .and_then(|r| r.group.clone())
                    .ok_or(Fault::Missing)?,
            },
            Work::Key => {
                let info = self.data.rooms.get(&room).ok_or(Fault::Missing)?;
                Op::Key {
                    key: info
                        .member
                        .as_ref()
                        .and_then(|own| info.keys.get(own))
                        .cloned()
                        .ok_or(Fault::Missing)?,
                }
            }
            Work::Keys => Op::Keys {
                keys: self
                    .data
                    .rooms
                    .get(&room)
                    .ok_or(Fault::Missing)?
                    .keys
                    .iter()
                    .map(|(id, key)| MemberKey {
                        id: id.clone(),
                        key: key.clone(),
                    })
                    .collect(),
            },
            Work::Message(id) => {
                let row = self.local_row(&room, &id).ok_or(Fault::Missing)?;
                let body = row.body.clone().ok_or(Fault::Missing)?;
                let seal = row.seal.clone();
                let change = match (body.attachments.first(), offset) {
                    (None, _) => Op::Message {
                        id,
                        order: row.order,
                        body,
                        seal,
                        writer: None,
                    },
                    (Some(_), None) => Op::Begin {
                        id,
                        order: row.order,
                        body,
                        seal,
                        writer: None,
                    },
                    (Some(file), Some(offset)) if offset < file.bytes => {
                        let len = (file.bytes - offset).min(CHUNK as u32);
                        asset = Some((row.asset.clone().ok_or(Fault::Storage)?, offset, len));
                        Op::Chunk { offset, len }
                    }
                    (Some(file), Some(offset)) if offset == file.bytes => Op::Finish,
                    _ => return Err(Fault::Invalid),
                };
                let row_key = row.storage_key();
                let row = self.data.rows.get_mut(&row_key).ok_or(Fault::Missing)?;
                if matches!(
                    row.delivery.get(&to),
                    Some(Delivery::Queued | Delivery::Rejected)
                ) {
                    row.delivery.insert(to, Delivery::Unconfirmed);
                }
                change
            }
            Work::React {
                target,
                revision,
                emoji,
            } => Op::React {
                target,
                revision,
                emoji,
            },
            Work::Seen(target) => Op::Seen { target },
            Work::Delete(id) => Op::Delete {
                sig: self
                    .local_row(&room, &id)
                    .and_then(|row| row.unsaid.clone()),
                id,
                writer: None,
            },
            Work::Clear(ids) => {
                payload = clear_ids(
                    &ids,
                    self.data.rooms.get(&room).and_then(|r| r.group.as_ref()),
                )?;
                Op::Clear {
                    count: (payload.len() / 41) as u16,
                }
            }
            Work::Have => {
                let group = self.data.rooms.get(&room).and_then(|r| r.group.as_ref());
                let [held, gone] = self.offer(&room, &to);
                payload = clear_ids(&held, group)?;
                let count = (payload.len() / 41) as u16;
                payload.extend(clear_ids(&gone, group)?);
                Op::Have {
                    count,
                    gone: (payload.len() / 41) as u16 - count,
                }
            }
            Work::Want(ids) => {
                payload = clear_ids(
                    &ids,
                    self.data.rooms.get(&room).and_then(|r| r.group.as_ref()),
                )?;
                Op::Want {
                    count: (payload.len() / 41) as u16,
                }
            }
            Work::Hand(target) => {
                let row = self.servable(&room, &target).ok_or(Fault::Missing)?;
                let Actor::Member(writer) = target.actor else {
                    return Err(Fault::Missing);
                };
                let id = target.id;
                if let Some(sig) = row.unsaid.clone() {
                    // Its writer took it back: that is what the member is told, whatever was begun before.
                    return Ok(Some(Offer {
                        key: key.clone(),
                        packet: Packet::Mutation {
                            key,
                            scope: room.scope(),
                            change: Op::Delete {
                                id,
                                sig: Some(sig),
                                writer: Some(writer),
                            },
                        },
                        clear: Vec::new(),
                        asset: None,
                    }));
                }
                let (Some(body), Some(seal)) = (row.body.clone(), row.seal.clone()) else {
                    return Err(Fault::Missing);
                };
                // As its writer sent it: the order the signature is over, not the one it was placed at here.
                let order = seal.order;
                match (body.attachments.first(), offset) {
                    (None, _) => Op::Message {
                        id,
                        order,
                        body,
                        seal: Some(seal),
                        writer: Some(writer),
                    },
                    (Some(_), None) => Op::Begin {
                        id,
                        order,
                        body,
                        seal: Some(seal),
                        writer: Some(writer),
                    },
                    (Some(file), Some(offset)) if offset < file.bytes => {
                        let len = (file.bytes - offset).min(CHUNK as u32);
                        asset = Some((row.asset.clone().ok_or(Fault::Storage)?, offset, len));
                        Op::Chunk { offset, len }
                    }
                    (Some(file), Some(offset)) if offset == file.bytes => Op::Finish,
                    _ => return Err(Fault::Invalid),
                }
            }
        };
        Ok(Some(Offer {
            key: key.clone(),
            packet: Packet::Mutation {
                key,
                scope: room.scope(),
                change,
            },
            clear: payload,
            asset,
        }))
    }
    pub fn after_transport(&mut self, key: &Key, now: u64, blocked: bool) {
        let Some(job) = self
            .data
            .jobs
            .get_mut(&key.operation)
            .filter(|j| j.key.as_ref() == Some(key))
        else {
            return;
        };
        if blocked {
            job.held = true;
            if let Work::Delete(id) = &job.work {
                if let Some(row) = self
                    .data
                    .rows
                    .values_mut()
                    .find(|row| row.mine && row.room == job.room && &row.key == id)
                {
                    row.removed.insert(job.to.clone(), Removal::Unconfirmed);
                }
            } else if matches!(job.work, Work::Clear(_))
                && let Some(room) = self.data.rooms.get_mut(&job.room)
            {
                room.cleared.insert(job.to.clone(), Removal::Unconfirmed);
            }
        }
        let retry = self.schedule.entry(key.operation).or_default();
        retry.due = now.saturating_add(1000u64 << retry.failed.min(4));
        retry.failed = retry.failed.saturating_add(1);
    }
    pub fn retry(&mut self, peer: &ScopeId) {
        let numbers: Vec<_> = self
            .data
            .jobs
            .iter()
            .filter(|(_, j)| self.matches_destination(j, peer))
            .map(|(n, _)| *n)
            .collect();
        for n in numbers {
            if let Some(job) = self.data.jobs.get_mut(&n) {
                job.held = false;
            }
            self.schedule.remove(&n);
        }
    }
    pub fn answer(
        &mut self,
        peer: &ScopeId,
        key: Key,
        answer: Verdict,
        now: u64,
    ) -> Result<(), Fault> {
        let Some(job) = self
            .data
            .jobs
            .get(&key.operation)
            .filter(|j| j.peer.as_ref() == Some(peer) && j.key.as_ref() == Some(&key))
            .cloned()
        else {
            return Ok(());
        };
        if let Verdict::Offset(offset) = answer {
            let row = match &job.work {
                Work::Message(id) => self.local_row(&job.room, id),
                Work::Hand(target) => self.servable(&job.room, target),
                _ => return Err(Fault::Invalid),
            };
            let len = row
                .and_then(|r| r.body.as_ref())
                .and_then(|b| b.attachments.first())
                .ok_or(Fault::Invalid)?
                .bytes;
            let previous = job.offset.unwrap_or(0);
            if offset > len
                || offset > previous.saturating_add(CHUNK as u32)
                || job.offset.is_none() && offset != 0
            {
                return Err(Fault::Invalid);
            }
            if let Some(active) = self.data.jobs.get_mut(&key.operation) {
                active.offset = Some(previous.max(offset));
            }
            self.schedule.remove(&key.operation);
            return Ok(());
        }
        if answer == Verdict::Unknown {
            if job.offset.is_some()
                && let Some(active) = self.data.jobs.get_mut(&key.operation)
            {
                active.offset = None;
            }
            self.schedule.remove(&key.operation);
            return Ok(());
        }
        if matches!(job.work, Work::Have | Work::Want(_) | Work::Hand(_)) {
            // Telling, asking and giving between members is done once, whatever the answer: the next list a member
            // sends starts it again for what is still lacking.
            self.data.jobs.remove(&key.operation);
            self.schedule.remove(&key.operation);
            if matches!(job.work, Work::Want(_)) {
                self.ask_unkeyed(&job.room, now);
            }
            if matches!(job.work, Work::Hand(_)) {
                let pair = (job.room, job.to);
                if answer == Verdict::Applied {
                    self.given.insert(pair.clone());
                }
                // The last of what the member asked for is given: it is told what else there is, since it asks for a
                // bounded number at once.
                if !self.data.jobs.values().any(|other| {
                    other.room == pair.0
                        && other.to == pair.1
                        && matches!(other.work, Work::Hand(_))
                }) && self.given.remove(&pair)
                {
                    self.owe_offer(&pair.0, &pair.1);
                }
            }
            self.resume_stalled();
            return Ok(());
        }
        if matches!(answer, Verdict::NeedGroup | Verdict::NeedTarget) {
            // Yield the pair's lane. Retry is explicit if this dependency isn't known to be ready.
            let n = self.data.next_job.checked_add(1).ok_or(Fault::Quota)?;
            if answer == Verdict::NeedGroup
                && let Some(room) = self.data.rooms.get_mut(&job.room)
            {
                room.introduced.remove(&job.to);
            }
            if let Some(mut old) = self.data.jobs.remove(&key.operation) {
                old.key = None;
                old.offset = None;
                old.held = true;
                self.data.next_job = n;
                self.data.jobs.insert(n, old);
            }
            if let Work::Message(id) = &job.work
                && let Some(storage_key) = self.local_row(&job.room, id).map(Row::storage_key)
                && let Some(row) = self.data.rows.get_mut(&storage_key)
            {
                row.delivery.insert(job.to, Delivery::Rejected);
            }
            self.schedule.remove(&key.operation);
            return Ok(());
        }
        self.data.jobs.remove(&key.operation);
        self.schedule.remove(&key.operation);
        let state = match answer {
            Verdict::Applied => Removal::Applied,
            Verdict::Absent => Removal::Absent,
            Verdict::Declined => Removal::LocalOnly,
            _ => Removal::Unconfirmed,
        };
        match job.work {
            Work::Define if answer == Verdict::Applied => {
                if let Some(room) = self.data.rooms.get_mut(&job.room) {
                    room.introduced.insert(job.to.clone());
                }
                for pending in self.data.jobs.values_mut().filter(|pending| {
                    pending.room == job.room
                        && pending.to == job.to
                        && pending.key.is_none()
                        && matches!(pending.work, Work::Message(_) | Work::Keys)
                }) {
                    pending.held = false;
                }
            }
            Work::Message(id) => {
                if let Some(row) = self.local_row(&job.room, &id) {
                    let storage_key = row.storage_key();
                    if let Some(row) = self.data.rows.get_mut(&storage_key) {
                        let disposition = match answer {
                            Verdict::Applied => Delivery::Sent,
                            Verdict::Stale => Delivery::Unconfirmed,
                            _ => Delivery::Rejected,
                        };
                        if row.delivery.get(&job.to) != Some(&Delivery::Seen) {
                            row.delivery.insert(job.to, disposition);
                        }
                    }
                }
            }
            Work::Delete(id) => {
                if let Some(row) = self.local_row(&job.room, &id) {
                    let key = row.storage_key();
                    if let Some(row) = self.data.rows.get_mut(&key) {
                        row.removed.insert(job.to, state);
                    }
                }
            }
            Work::Clear(_) => {
                if let Some(room) = self.data.rooms.get_mut(&job.room) {
                    room.cleared.insert(job.to, state);
                }
            }
            _ => {}
        }
        self.settle_clears(&job.room);
        self.resume_stalled();
        let _ = now;
        Ok(())
    }

    /// Whether this device still owes a device other than `except` work that names `row`.
    fn owed(&self, row: &Row, except: Option<&ScopeId>) -> bool {
        let target = row.target();
        self.data.jobs.values().any(|job| {
            job.room == row.room
                && Some(&job.to) != except
                && names(&job.work, row.mine, &row.key, &target)
        })
    }
    /// Remove the rows of `room` a peer asked to clear whose owed work is now done.
    fn settle_clears(&mut self, room: &RoomKey) {
        let done: Vec<_> = self
            .data
            .rows
            .iter()
            .filter(|(_, row)| row.clearing && &row.room == room && !self.owed(row, None))
            .map(|(key, _)| key.clone())
            .collect();
        for key in done {
            self.drop_row(&key);
        }
    }

    fn rate(&mut self, peer: &ScopeId, category: u8, now: u64) -> bool {
        let (rate, burst) = match category {
            0 => (6, 12),
            1 => (32, 64),
            _ => (10, 20),
        };
        if !self.aggregate[usize::from(category)].charge(now, rate * 2, burst * 2) {
            return false;
        }
        let key = (peer.clone(), category);
        if self.limits.len() >= 3 * MAX_PEERS && !self.limits.contains_key(&key) {
            return false;
        }
        self.limits.entry(key).or_default().charge(now, rate, burst)
    }
    pub fn cursor(&self, peer: &ScopeId, key: &Key) -> Option<Verdict> {
        let found = self.data.cursors.get(peer)?;
        if found.key.epoch != key.epoch {
            return Some(Verdict::Invalid);
        }
        if key.seq < found.key.seq {
            return Some(Verdict::Stale);
        }
        if key.seq == found.key.seq {
            return Some(if &found.key == key {
                found.verdict
            } else {
                Verdict::Invalid
            });
        }
        None
    }
    pub fn admit(
        &mut self,
        peer: &ScopeId,
        packet: &Packet,
        payload: &[u8],
        now: u64,
    ) -> Result<(), Fault> {
        if !packet.valid(payload) {
            return Err(Fault::Invalid);
        }
        let category = match packet {
            Packet::Mutation {
                change: Op::Chunk { .. },
                ..
            } => 1,
            Packet::Mutation { .. } => 0,
            _ => 2,
        };
        self.rate(peer, category, now)
            .then_some(())
            .ok_or(Fault::Rate)
    }
    #[cfg(test)]
    pub fn receive(
        &mut self,
        peer: &ScopeId,
        packet: Packet,
        payload: &[u8],
        now: u64,
        policy: Policy,
        attachment: Option<String>,
    ) -> Result<Verdict, Fault> {
        self.admit(peer, &packet, payload, now)?;
        self.apply(peer, packet, payload, now, policy, attachment)
    }
    pub fn finish_attachment(
        &mut self,
        peer: &ScopeId,
        key: Key,
        scope: Scope,
        message: IncomingMessage,
        now: u64,
        asset: String,
    ) -> Result<Verdict, Fault> {
        let IncomingMessage {
            id,
            order,
            body,
            seal,
            writer,
        } = message;
        self.apply(
            peer,
            Packet::Mutation {
                key,
                scope,
                change: Op::Begin {
                    id,
                    order,
                    body,
                    seal,
                    writer,
                },
            },
            &[],
            now,
            Policy::default(),
            Some(asset),
        )
    }
    pub fn apply(
        &mut self,
        peer: &ScopeId,
        packet: Packet,
        payload: &[u8],
        now: u64,
        policy: Policy,
        attachment: Option<String>,
    ) -> Result<Verdict, Fault> {
        let (key, scope, change) = match packet {
            Packet::Status { key } => {
                return Ok(self.cursor(peer, &key).unwrap_or(Verdict::Unknown));
            }
            Packet::Result { key, verdict } => {
                self.answer(peer, key, verdict, now)?;
                return Ok(Verdict::Unknown);
            }
            Packet::Mutation { key, scope, change } => (key, scope, change),
        };
        if let Some(previous) = self.cursor(peer, &key) {
            return Ok(previous);
        }
        if self.data.cursors.len() >= MAX_PEERS && !self.data.cursors.contains_key(peer) {
            return Err(Fault::Quota);
        }
        let room = match &scope {
            Scope::Direct => RoomKey::Direct(peer.clone()),
            Scope::Group(g) => RoomKey::Group(g.clone()),
        };
        let actor = if let Scope::Group(group) = &scope {
            self.auth_group(group, peer).cloned()
        } else {
            None
        };
        // What says who is in a group and which key is whose is taken only from the device itself, never through another.
        let direct = match &scope {
            Scope::Direct => true,
            Scope::Group(group) => self.direct_member(group, peer).is_some(),
        };
        let membership = match (&scope, &change) {
            (Scope::Direct, Op::Define { .. } | Op::Key { .. } | Op::Keys { .. }) => {
                Err(Verdict::Invalid)
            }
            (Scope::Direct, _) => Ok(()),
            (Scope::Group(_), Op::Define { .. } | Op::Key { .. } | Op::Keys { .. }) if !direct => {
                Err(Verdict::Invalid)
            }
            (Scope::Group(_), Op::Key { .. } | Op::Keys { .. }) => {
                match self
                    .data
                    .rooms
                    .get(&room)
                    .and_then(|r| Some((r.group.as_ref()?, r.member.as_ref()?)))
                {
                    None => Err(Verdict::NeedGroup),
                    Some((group, own)) => {
                        let from_creator = actor.as_ref() == Some(&group.creator);
                        let to_creator = own == &group.creator;
                        let fits = match &change {
                            Op::Key { .. } => {
                                to_creator && actor.as_ref().is_some_and(|a| group.has(a))
                            }
                            _ => from_creator && !to_creator,
                        };
                        if fits { Ok(()) } else { Err(Verdict::Invalid) }
                    }
                }
            }
            (Scope::Group(g), Op::Define { group }) => {
                let ours = self.group_self.get(g);
                if actor.as_ref() != Some(&group.creator)
                    || !ours.is_some_and(|me| me != &group.creator && group.has(me))
                {
                    Err(Verdict::Invalid)
                } else {
                    Ok(())
                }
            }
            // One member gives another what a third wrote only when the two reach each other themselves.
            (Scope::Group(_), change) if !direct && change.hands_on() => Err(Verdict::Invalid),
            (Scope::Group(_), _) => match self.data.rooms.get(&room).and_then(|r| r.group.as_ref())
            {
                Some(group) if actor.as_ref().is_some_and(|a| group.has(a)) => Ok(()),
                Some(_) => Err(Verdict::Invalid),
                None => Err(Verdict::NeedGroup),
            },
        };
        let verdict = if let Err(no) = membership {
            no
        } else {
            match change {
                Op::Define { group } => {
                    if let Some(existing) = self.data.rooms.get(&room) {
                        if existing.group.as_ref() == Some(&group) {
                            Verdict::Applied
                        } else {
                            Verdict::Invalid
                        }
                    } else if !self.rooms_cap(&room)
                        || self
                            .data
                            .rooms
                            .values()
                            .filter(|r| {
                                r.group
                                    .as_ref()
                                    .is_some_and(|g| Some(&g.creator) == actor.as_ref())
                            })
                            .count()
                            >= 4
                    {
                        Verdict::Quota
                    } else {
                        self.data.rooms.insert(
                            room.clone(),
                            Room {
                                member: self.group_self.get(&group.id).cloned(),
                                recent: self.next_recent(),
                                group: Some(group),
                                ..Room::default()
                            },
                        );
                        Verdict::Applied
                    }
                }
                Op::Key { key } => {
                    let Some(member) = actor.clone() else {
                        return Ok(Verdict::Invalid);
                    };
                    let known = self
                        .data
                        .rooms
                        .get(&room)
                        .and_then(|r| r.keys.get(&member))
                        .cloned();
                    match known {
                        Some(known) if known == key => Verdict::Applied,
                        // Said by the member itself, over its own link (`direct` above): the key it signs with now, after
                        // it lost the one it had (everything of the group deleted on that device, then offered it again).
                        _ if public_valid(&key) => {
                            let jobs = self.data.jobs.clone();
                            if let Some(info) = self.data.rooms.get_mut(&room) {
                                info.keys.insert(member.clone(), key);
                            }
                            match self.announce_keys(&room) {
                                Ok(()) => Verdict::Applied,
                                // No room to tell the others now: nothing of it is kept, and the member says it again.
                                Err(_) => {
                                    self.data.jobs = jobs;
                                    if let Some(info) = self.data.rooms.get_mut(&room) {
                                        match known {
                                            Some(known) => info.keys.insert(member, known),
                                            None => info.keys.remove(&member),
                                        };
                                    }
                                    Verdict::Unknown
                                }
                            }
                        }
                        _ => Verdict::Invalid,
                    }
                }
                Op::Keys { keys } => {
                    let Some(info) = self.data.rooms.get_mut(&room) else {
                        return Ok(Verdict::NeedGroup);
                    };
                    let own = info.member.clone();
                    let roster = info.group.as_ref();
                    // The creator passes each member's key on and is trusted for it: a key it says again in place of an
                    // older one is a member that made a new one (see `Op::Key`). Only ever taken from the creator itself.
                    let fits = keys.iter().all(|entry| {
                        roster.is_some_and(|group| group.has(&entry.id)) && public_valid(&entry.key)
                    });
                    if fits {
                        for entry in keys {
                            // This device's own key is the one it made, whatever anyone says of it.
                            if Some(&entry.id) != own.as_ref() {
                                info.keys.insert(entry.id, entry.key);
                            }
                        }
                        self.ask_unkeyed(&room, now);
                        Verdict::Applied
                    } else {
                        Verdict::Invalid
                    }
                }
                Op::Message {
                    id,
                    order,
                    body,
                    seal,
                    writer,
                } => self.take(
                    &room,
                    peer,
                    actor.as_ref(),
                    IncomingMessage {
                        id,
                        order,
                        body,
                        seal,
                        writer,
                    },
                    None,
                ),
                Op::Begin {
                    id,
                    order,
                    body,
                    seal,
                    writer,
                } => {
                    let message = IncomingMessage {
                        id,
                        order,
                        body,
                        seal,
                        writer,
                    };
                    if attachment.is_some() {
                        self.take(&room, peer, actor.as_ref(), message, attachment)
                    } else {
                        // Before any of the file is taken: whose the message is, and whether it is here already.
                        match self.author(&room, peer, actor.as_ref(), &message) {
                            Err(refused) => refused,
                            Ok((author, source)) => {
                                if let Some(known) =
                                    self.already(&room, author.as_ref(), peer, &message)
                                {
                                    known
                                } else if !self.rooms_cap(&room)
                                    || !self.rows_cap(&room)
                                    || !self.asset_fits(&message.body, Some(&source))
                                {
                                    Verdict::Quota
                                } else {
                                    Verdict::Offset(0)
                                }
                            }
                        }
                    }
                }
                Op::Chunk { .. } | Op::Finish => Verdict::Unknown,
                Op::Delete {
                    id,
                    sig,
                    writer: Some(writer),
                } => {
                    // A member says a third took its message back. Taken only on that writer's signature, and then
                    // this device gives the message to no one and is not given it; its own copy stays until the
                    // writer itself asks, which only the writer's device is allowed here.
                    let heard = match (&scope, self.data.rooms.get(&room), &sig) {
                        (Scope::Group(group), Some(info), Some(sig))
                            if actor.as_ref() != Some(&writer)
                                && info
                                    .group
                                    .as_ref()
                                    .is_some_and(|roster| roster.has(&writer)) =>
                        {
                            if info.member.as_ref() == Some(&writer) {
                                Err(Verdict::Declined)
                            } else {
                                signed_by(info, &writer, &delete_signed(group, &writer, &id), sig)
                            }
                        }
                        _ => Err(Verdict::Invalid),
                    };
                    match heard {
                        Err(refused) => refused,
                        Ok(()) => {
                            let key = row_key(&room, Some(&writer), false, &id);
                            match self.data.rows.get_mut(&key) {
                                Some(row) => {
                                    row.seal = None;
                                    row.unsaid = sig;
                                    self.rekey_hands(&room, &writer, &id);
                                }
                                None => self.remember(&room, &writer, &id),
                            }
                            self.asked.remove(&(key.clone(), false));
                            self.asked.remove(&(key, true));
                            self.settle_hands();
                            Verdict::Applied
                        }
                    }
                }
                Op::Delete { id, sig, .. } => {
                    let key = row_key(&room, actor.as_ref(), false, &id);
                    // In a group, whatever this device allows of deleting: it gives no member a message its writer took
                    // back, tells the members that have not heard, and is not given one that had not got here.
                    if let Some(writer) = actor.as_ref() {
                        match self.data.rows.get_mut(&key) {
                            Some(row) => {
                                row.seal = None;
                                row.unsaid = sig;
                                self.rekey_hands(&room, writer, &id);
                            }
                            None => self.remember(&room, writer, &id),
                        }
                        self.settle_hands();
                    }
                    if !policy.delete {
                        Verdict::Declined
                    } else {
                        match self
                            .data
                            .rows
                            .get_mut(&key)
                            // In a group the row was found by its writer already, whichever way it came.
                            .filter(|row| actor.is_some() || row.from.as_ref() == Some(peer))
                        {
                            Some(row) => {
                                let former = row.target();
                                row.body = None;
                                row.pinned = None;
                                row.asset = None;
                                row.reactions.clear();
                                self.data.jobs.retain(|_,job| job.room != room
                                    || !matches!(&job.work, Work::Seen(target) | Work::React {target,..} if target == &former));
                                self.settle_clears(&room);
                                Verdict::Applied
                            }
                            None => Verdict::Absent,
                        }
                    }
                }
                Op::Clear { .. } => {
                    if !policy.clear {
                        Verdict::Declined
                    } else {
                        let group = self.data.rooms.get(&room).and_then(|r| r.group.as_ref());
                        let ids = read_clear(payload, group)?;
                        let actor = actor.as_ref().unwrap_or(peer);
                        // A row this device still owes another device work for (a group message not yet delivered to
                        // another member, a deletion or receipt it waits for) is removed once that work is done: one
                        // recipient's clear never takes a message away from another.
                        let named: Vec<_> = ids
                            .iter()
                            .filter_map(|target| {
                                self.target(&room, target).filter(|row| {
                                    !row.mine
                                        || row.delivery.get(actor).is_some_and(|d| d.delivered())
                                })
                            })
                            .map(|row| {
                                let owed = self.owed(row, Some(actor));
                                (
                                    row.storage_key(),
                                    row.mine,
                                    row.key.clone(),
                                    row.target(),
                                    owed,
                                )
                            })
                            .collect();
                        // Nothing more is sent to the requester about any of them, nor to anyone about a removed one.
                        self.data.jobs.retain(|_, job| {
                            job.room != room
                                || !named.iter().any(|(_, mine, id, target, owed)| {
                                    names(&job.work, *mine, id, target)
                                        && (!owed || &job.to == actor)
                                })
                        });
                        for (key, _, _, _, owed) in named {
                            if owed {
                                if let Some(row) = self.data.rows.get_mut(&key) {
                                    row.clearing = true;
                                }
                            } else {
                                self.drop_row(&key);
                            }
                        }
                        self.settle_hands();
                        Verdict::Applied
                    }
                }
                Op::Have { count, .. } => {
                    let Some(holder) = actor.clone() else {
                        return Ok(Verdict::Invalid);
                    };
                    let group = self.data.rooms.get(&room).and_then(|r| r.group.as_ref());
                    let (held, gone) = payload
                        .split_at_checked(usize::from(count) * 41)
                        .ok_or(Fault::Invalid)?;
                    // What was taken back first, then the newest messages: what is asked for at once is bounded. What
                    // is of a writer whose key has not come yet is asked for when it comes.
                    let mut wanted = Vec::new();
                    for (ids, gone) in [(gone, true), (held, false)] {
                        let mut lacking = Vec::new();
                        for target in read_clear(ids, group)? {
                            if !self.would_lack(&room, &target, gone, peer, now) {
                                continue;
                            }
                            if self.writer_keyed(&room, &target) {
                                lacking.push((target, gone));
                            } else if self.unkeyed.len() < MAX_ASKED
                                && !self.unkeyed.iter().any(|entry| {
                                    entry.room == room
                                        && &entry.peer == peer
                                        && entry.target == target
                                        && entry.gone == gone
                                })
                            {
                                self.unkeyed.push(Unkeyed {
                                    room: room.clone(),
                                    holder: holder.clone(),
                                    peer: peer.clone(),
                                    target,
                                    gone,
                                });
                            }
                        }
                        lacking.sort_by_key(|(target, _)| std::cmp::Reverse(target.id.no));
                        wanted.extend(lacking);
                    }
                    self.want(&room, &holder, peer, wanted, now);
                    Verdict::Applied
                }
                Op::Want { .. } => {
                    let Some(asker) = actor.clone() else {
                        return Ok(Verdict::Invalid);
                    };
                    let group = self.data.rooms.get(&room).and_then(|r| r.group.as_ref());
                    let mut batch: Vec<_> = read_clear(payload, group)?
                        .into_iter()
                        .filter(|target| {
                            target.actor != Actor::Member(asker.clone())
                                && self.servable(&room, target).is_some()
                                && !self.data.jobs.values().any(|job| {
                                    job.room == room
                                        && job.to == asker
                                        && matches!(&job.work, Work::Hand(owed) if owed == target)
                                })
                        })
                        .map(|target| (asker.clone(), Work::Hand(target)))
                        .collect();
                    // As many as this device may owe one member at once: the rest it asks for again. When none could be
                    // taken on, the member is told again what this device holds once it owes it less.
                    let owed = self
                        .data
                        .jobs
                        .values()
                        .filter(|job| job.to == asker)
                        .count();
                    let eligible = batch.len();
                    batch.truncate(
                        (MAX_PER_DEST + 4)
                            .saturating_sub(owed)
                            .min((MAX_JOBS + CONTROL_RESERVE).saturating_sub(self.data.jobs.len())),
                    );
                    if eligible > 0
                        && batch.is_empty()
                        && self.stalled.len() < MAX_PEERS * MAX_GROUPS
                    {
                        self.stalled.insert((room.clone(), asker.clone()));
                    }
                    match self.add(&room, batch, true) {
                        Ok(()) => Verdict::Applied,
                        Err(_) => Verdict::Quota,
                    }
                }
                Op::Seen { target } => {
                    let actor = actor.as_ref().unwrap_or(peer);
                    let found = self
                        .target(&room, &target)
                        .filter(|r| r.mine)
                        .map(Row::storage_key);
                    // In a group the member may have been given it by another member that held it, while this
                    // device still had it to send.
                    let handed = matches!(room, RoomKey::Group(_));
                    if let Some(row) = found.and_then(|key| self.data.rows.get_mut(&key)) {
                        if let Some(status) = row.delivery.get_mut(actor).filter(|d| {
                            handed
                                || matches!(
                                    **d,
                                    Delivery::Sent | Delivery::Seen | Delivery::Unconfirmed
                                )
                        }) {
                            *status = Delivery::Seen;
                            let queued = self.data.jobs.len();
                            self.data.jobs.retain(|_, job| {
                                job.room != room
                                    || &job.to != actor
                                    || !matches!(&job.work,Work::Message(id) if id == &target.id)
                            });
                            if self.data.jobs.len() != queued {
                                self.settle_clears(&room);
                            }
                        }
                        Verdict::Applied
                    } else {
                        Verdict::Absent
                    }
                }
                Op::React {
                    target,
                    revision,
                    emoji,
                } => {
                    let actor = actor
                        .as_ref()
                        .map(ScopeId::as_str)
                        .unwrap_or("other")
                        .to_owned();
                    let found = self.target(&room, &target).map(Row::storage_key);
                    match found.and_then(|key| self.data.rows.get_mut(&key)) {
                        Some(row) if row.body.is_none() => Verdict::Absent,
                        Some(row) => {
                            if row
                                .reactions
                                .get(&actor)
                                .is_none_or(|item| item.revision < revision)
                            {
                                row.reactions.insert(actor, Reaction { revision, emoji });
                            }
                            Verdict::Applied
                        }
                        None => Verdict::NeedTarget,
                    }
                }
            }
        };
        if verdict.terminal() {
            self.data
                .cursors
                .insert(peer.clone(), Cursor { key, verdict });
        }
        Ok(verdict)
    }
    fn target(&self, room: &RoomKey, target: &Target) -> Option<&Row> {
        let (member, mine) = match &target.actor {
            Actor::Sender => (None, false),
            Actor::Receiver => (None, true),
            Actor::Member(member) => (Some(member), false),
        };
        self.data.rows.get(&row_key(room, member, mine, &target.id))
    }
    /// The message `row` answers, as this device holds it. A reply names its target the way the device that wrote it saw
    /// it, so on this device's own message in a direct room the sender and the receiver trade places.
    pub fn replied(&self, row: &Row) -> Option<&Row> {
        let target = row.body.as_ref()?.reply.as_ref()?;
        let (member, mine) = match &target.actor {
            Actor::Sender => (None, row.mine),
            Actor::Receiver => (None, !row.mine),
            Actor::Member(member) => (Some(member), false),
        };
        self.data
            .rows
            .get(&row_key(&row.room, member, mine, &target.id))
    }
    /// The first message of the thread `row` is in, when it answers a message this device holds: a reply to a reply belongs
    /// to the same thread. A chain is at most a conversation's rows long, and replies that name each other end where they
    /// come back round; never `row` itself.
    pub fn root(&self, row: &Row) -> Option<&Row> {
        let mut root = self.replied(row)?;
        let mut seen = BTreeSet::from([row.storage_key(), root.storage_key()]);
        while seen.len() <= MAX_ROOM_ROWS {
            match self.replied(root) {
                Some(up) if seen.insert(up.storage_key()) => root = up,
                _ => break,
            }
        }
        (root.storage_key() != row.storage_key()).then_some(root)
    }
    /// A message as it arrives: from its writer, or, in a group, from a member that holds it and names its writer.
    fn take(
        &mut self,
        room: &RoomKey,
        peer: &ScopeId,
        actor: Option<&ScopeId>,
        message: IncomingMessage,
        asset: Option<String>,
    ) -> Verdict {
        match self.author(room, peer, actor, &message) {
            Ok((author, source)) => self.insert(room, peer, author, &source, message, asset),
            Err(refused) => refused,
        }
    }
    /// Keep a message of `actor`. `source` is the device it is counted against: the one that sent it, or, for a
    /// message a member gave on, its writer's.
    fn insert(
        &mut self,
        room: &RoomKey,
        peer: &ScopeId,
        actor: Option<ScopeId>,
        source: &ScopeId,
        message: IncomingMessage,
        asset: Option<String>,
    ) -> Verdict {
        if let Some(known) = self.already(room, actor.as_ref(), peer, &message) {
            return known;
        }
        let IncomingMessage {
            id,
            order,
            body,
            seal,
            ..
        } = message;
        let key = row_key(room, actor.as_ref(), false, &id);
        if !self.rooms_cap(room) || !self.rows_cap(room) || !self.asset_fits(&body, Some(source)) {
            return Verdict::Quota;
        }
        if body.attachments.is_empty() == asset.is_some() {
            return Verdict::Invalid;
        }
        let known = self.data.rooms.get(room);
        if matches!(room, RoomKey::Direct(_))
            && known.and_then(|info| info.origin.as_ref()) == Some(&id.epoch)
        {
            return Verdict::Invalid;
        }
        // How far a peer moves a conversation's order is bounded, so no one pushes it to its end. A message past the
        // bound is still taken, placed at it: refusing it would refuse a member whose order moved with a message this
        // device has not seen yet.
        let current = known.map_or(0, |info| info.order);
        let order = order.min(if current == 0 {
            (1 << 48) - 1
        } else {
            current.saturating_add(1 << 24)
        });
        let recent = self.next_recent();
        let info = self.data.rooms.entry(room.clone()).or_default();
        info.recent = recent;
        info.order = info.order.max(order);
        let sent = body.sent;
        self.asked.remove(&(key.clone(), false));
        self.data.rows.insert(
            key,
            Row {
                room: room.clone(),
                key: id,
                order,
                mine: false,
                member: actor,
                from: Some(source.clone()),
                body: Some(body),
                asset,
                delivery: BTreeMap::new(),
                removed: BTreeMap::new(),
                reactions: BTreeMap::new(),
                seen: false,
                at: self.wall.map(|wall| WallTime {
                    unix_minute: sent_minute(sent, wall.unix_minute),
                    ..wall
                }),
                clearing: false,
                // Only a group's messages are given on.
                seal: seal.filter(|_| matches!(room, RoomKey::Group(_))),
                unsaid: None,
                pinned: None,
            },
        );
        Verdict::Applied
    }
}

/// The minute a received message is shown at: the minute its writer says it sent it, when that is no later than a few
/// minutes past this device's own clock and no earlier than the longest a message waits in a queue; else the minute it got
/// here. The writer's clock is its word only, and a wrong one moves nothing far.
fn sent_minute(sent: Option<i64>, here: i64) -> i64 {
    const AHEAD: i64 = 5;
    const QUEUED: i64 = 30 * 24 * 60;
    sent.filter(|minute| (here - QUEUED..=here + AHEAD).contains(minute))
        .map_or(here, |minute| minute.min(here))
}
