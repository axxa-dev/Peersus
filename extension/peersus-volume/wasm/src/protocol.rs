//! Volume service v1, owned by this guest. The app only forwards its bytes.
use peersus_api::{
    extension_data::ScopeId,
    filesystem::{self as fs, MAX_HEADER, MAX_READ},
    serde::{Deserialize, Serialize},
    serde_json,
};

pub(crate) const MAX_PUBLISHED: usize = 8;
#[cfg(any(test, target_family = "wasm", feature = "native"))]
pub(crate) const MAX_SESSIONS: usize = 8;
#[cfg(any(test, target_family = "wasm", feature = "native"))]
pub(crate) const MAX_MOUNTS: usize = 4;
pub(crate) type VolumeId = ScopeId;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(crate = "peersus_api::serde", deny_unknown_fields)]
pub(crate) struct Offered {
    pub(crate) id: VolumeId,
    pub(crate) label: String,
    pub(crate) access: fs::Access,
}

#[derive(Deserialize, Serialize)]
#[serde(
    crate = "peersus_api::serde",
    tag = "type",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
pub(crate) enum Packet {
    Catalog,
    CatalogReply { volumes: Vec<Offered> },
    Open { volume: VolumeId },
    Opened { epoch: u64, access: fs::Access },
    Access { status: fs::DirectoryStatus },
    Denied,
    Operation { request: fs::Request },
    Result { response: fs::Response },
}

pub(crate) fn valid_catalog(volumes: &[Offered]) -> bool {
    let mut ids = std::collections::BTreeSet::new();
    volumes.len() <= MAX_PUBLISHED
        && volumes
            .iter()
            .all(|volume| ids.insert(&volume.id) && peersus_api::name::text(&volume.label, 100))
}

pub(crate) type Handle = i32;
pub(crate) type FResult<T> = Result<T, &'static str>;

pub(crate) trait Data {
    fn open(&mut self, claim: u64) -> FResult<Handle>;
    fn close(&mut self, handle: Handle);
    fn read(&mut self, handle: Handle, into: &mut [u8]) -> FResult<usize>;
    fn write(&mut self, handle: Handle, bytes: &[u8]) -> FResult<usize>;
}

#[derive(Clone, Copy)]
pub(crate) enum Wire {
    Peer,
    Mount,
    Directory,
}

pub(crate) enum Message {
    Peer(Packet),
    Mount(fs::Request),
    Directory(fs::DirectoryMessage),
}

impl Message {
    fn decode(wire: Wire, header: &[u8]) -> FResult<Self> {
        let invalid = |_| "Invalid volume message";
        match wire {
            Wire::Peer => serde_json::from_slice(header)
                .map(Self::Peer)
                .map_err(invalid),
            Wire::Mount => serde_json::from_slice(header)
                .map(Self::Mount)
                .map_err(invalid),
            Wire::Directory => serde_json::from_slice(header)
                .map(Self::Directory)
                .map_err(invalid),
        }
    }

    fn bytes(&self) -> FResult<usize> {
        match self {
            Self::Peer(packet) => packet.payload_len(),
            Self::Directory(fs::DirectoryMessage::Result { response }) => response.payload_len(),
            Self::Directory(fs::DirectoryMessage::Status { status }) => status_payload(*status),
            Self::Mount(request) => request.payload_len(),
        }
    }
}

pub(crate) trait Header: Serialize {
    fn payload_len(&self) -> FResult<usize>;
}

impl Header for fs::Request {
    fn payload_len(&self) -> FResult<usize> {
        self.valid()
            .then_some(self.data_len())
            .ok_or("Invalid filesystem request")
    }
}

impl Header for fs::Response {
    fn payload_len(&self) -> FResult<usize> {
        (self.data_len() <= MAX_READ as usize)
            .then_some(self.data_len())
            .ok_or("Oversized volume read")
    }
}

impl Header for Packet {
    fn payload_len(&self) -> FResult<usize> {
        match self {
            Self::Operation { request } => request.payload_len(),
            Self::Result { response } => response.payload_len(),
            Self::Access { status } => status_payload(*status),
            _ => Ok(0),
        }
    }
}

fn status_payload(status: fs::DirectoryStatus) -> FResult<usize> {
    status
        .valid()
        .then_some(0)
        .ok_or("Invalid publisher access status")
}

pub(crate) enum Item {
    Ready,
    Frame(Message, Vec<u8>),
}

/// Incremental decoder. One poll reads at most one bounded fragment, allowing other
/// mounts and control replies to make progress while a peer trickles part of a frame.
pub(crate) struct Pipe {
    pub(crate) handle: Handle,
    wire: Wire,
    prelude: Option<&'static [u8]>,
    prefix: [u8; 4],
    progress: usize,
    header: Vec<u8>,
    body: Option<(Message, Vec<u8>)>,
}

impl Pipe {
    pub(crate) fn new(handle: Handle, wire: Wire, prelude: Option<&'static [u8]>) -> Self {
        Self {
            handle,
            wire,
            prelude,
            prefix: [0; 4],
            progress: 0,
            header: Vec::new(),
            body: None,
        }
    }

    pub(crate) fn receive(&mut self, io: &mut impl Data) -> FResult<Option<Item>> {
        if let Some(expected) = self.prelude {
            let end = read(
                io,
                self.handle,
                &mut self.prefix[..expected.len()],
                self.progress,
            )?;
            if end < expected.len() {
                self.progress = end;
                return Ok(None);
            }
            if &self.prefix[..end] != expected {
                return Err("The other endpoint did not admit the lane");
            }
            self.prelude = None;
            self.progress = 0;
            return Ok(Some(Item::Ready));
        }
        if let Some((_, body)) = &mut self.body {
            self.progress = read(io, self.handle, body, self.progress)?;
            return Ok(if self.progress == body.len() {
                self.progress = 0;
                self.body
                    .take()
                    .map(|(message, bytes)| Item::Frame(message, bytes))
            } else {
                None
            });
        }
        if self.header.is_empty() {
            self.progress = read(io, self.handle, &mut self.prefix, self.progress)?;
            if self.progress == self.prefix.len() {
                let size = u32::from_be_bytes(self.prefix) as usize;
                if !(1..=MAX_HEADER).contains(&size) {
                    return Err("Invalid volume frame size");
                }
                self.header.resize(size, 0);
                self.progress = 0;
            }
            return Ok(None);
        }
        self.progress = read(io, self.handle, &mut self.header, self.progress)?;
        if self.progress != self.header.len() {
            return Ok(None);
        }
        let message = Message::decode(self.wire, &self.header)?;
        self.header.clear();
        self.progress = 0;
        match message.bytes()? {
            0 => Ok(Some(Item::Frame(message, Vec::new()))),
            length => {
                self.body = Some((message, vec![0; length]));
                Ok(None)
            }
        }
    }
}

fn read(io: &mut impl Data, handle: Handle, buffer: &mut [u8], at: usize) -> FResult<usize> {
    let end = buffer.len().min(at + 16 * 1024);
    let slice = &mut buffer[at..end];
    let got = io.read(handle, slice)?;
    if !(1..=slice.len()).contains(&got) {
        return Err("The data connection ended early");
    }
    Ok(at + got)
}

pub(crate) fn send(
    io: &mut impl Data,
    handle: Handle,
    header: &impl Header,
    data: &[u8],
) -> FResult<()> {
    if data.len() != header.payload_len()? {
        return Err("Volume payload length does not match its header");
    }
    let header = serde_json::to_vec(header).map_err(|_| "Could not encode volume frame")?;
    let length = u32::try_from(header.len())
        .ok()
        .filter(|len| *len as usize <= MAX_HEADER)
        .ok_or("Oversized volume header")?;
    for mut bytes in [length.to_be_bytes().as_slice(), &header, data] {
        while !bytes.is_empty() {
            let sent = io.write(handle, bytes)?;
            if !(1..=bytes.len()).contains(&sent) {
                return Err("The data connection stopped accepting volume bytes");
            }
            bytes = &bytes[sent..];
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
