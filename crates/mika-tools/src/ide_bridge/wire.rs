//! Length-delimited local protocol. See integrations/PROTOCOL.md.
//! Never send a path, text or task identity to an unauthenticated client.
use super::{Diagnostic, Document, Failure, Hint, Stack, Target};
use mika_core::ide_session::Configuration;
use ring::{hmac, rand};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fmt::Write,
    net::Ipv4Addr,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const LIMIT: usize = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(4);
const PAIRING: Duration = Duration::from_secs(90);

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(super) enum Instruction<'a> {
    Read,
    Ping,
    Reveal {
        expected: &'a Document,
        line: u32,
    },
    Replace {
        expected: &'a Document,
        replacement: &'a str,
    },
}

#[derive(Serialize)]
struct Request<'a> {
    task: &'a str,
    root: &'a Path,
    path: &'a Path,
    disk: &'a str,
    deadline: u64,
    #[serde(flatten)]
    instruction: Instruction<'a>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    task: String,
    error: Option<Failure>,
    document: Option<Document>,
    pub text: Option<String>,
    #[serde(default)]
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default)]
    pub tests: Vec<Hint>,
    pub stack: Option<Stack>,
    #[serde(default)]
    pub symbols: Vec<Hint>,
    #[serde(default)]
    pub configurations: Vec<Configuration>,
    pub dialect: Option<String>,
    pub paused_line: Option<u32>,
}

pub(super) fn random_id() -> Result<String, Failure> {
    let random: [u8; 16] = rand::generate(&rand::SystemRandom::new())
        .map_err(|_| Failure::Invalid)?
        .expose();
    let mut value = String::with_capacity(32);
    for byte in random {
        write!(value, "{byte:02x}").expect("writing to a String");
    }
    Ok(value)
}

pub(super) struct Pending {
    listener: TcpListener,
    key: hmac::Key,
}

impl Pending {
    pub async fn bind() -> Result<(Self, String), Failure> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| Failure::Closed)?;
        let port = listener.local_addr().map_err(|_| Failure::Closed)?.port();
        let secret: [u8; 16] = rand::generate(&rand::SystemRandom::new())
            .map_err(|_| Failure::Invalid)?
            .expose();
        let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
        let mut code = format!("{port}-");
        for byte in secret {
            write!(code, "{byte:02x}").expect("writing to a String");
        }
        Ok((Self { listener, key }, code))
    }

    pub async fn accept(self) -> Result<Wire, Failure> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Hello {
            hello: String,
        }
        let (mut socket, peer) = timeout(PAIRING, self.listener.accept())
            .await
            .map_err(|_| Failure::Expired)?
            .map_err(|_| Failure::Closed)?;
        drop(self.listener);
        if !peer.ip().is_loopback() {
            return Err(Failure::Invalid);
        }
        timeout(TIMEOUT, async move {
            let mut salt: [u8; 32] = rand::generate(&rand::SystemRandom::new())
                .map_err(|_| Failure::Invalid)?
                .expose();
            socket
                .read_exact(&mut salt[..16])
                .await
                .map_err(|_| Failure::Closed)?;
            socket
                .write_all(&salt[16..])
                .await
                .map_err(|_| Failure::Closed)?;
            let mut wire = Wire {
                socket,
                salt,
                key: self.key,
                seq: 0,
            };
            if wire.read::<Hello>().await?.hello != "mika.1" {
                return Err(Failure::Invalid);
            }
            Ok(wire)
        })
        .await
        .map_err(|_| Failure::Expired)?
    }
}

pub(super) struct Wire {
    socket: TcpStream,
    key: hmac::Key,
    salt: [u8; 32],
    seq: u32,
}

impl Wire {
    fn prefix(&self, direction: u8) -> Vec<u8> {
        let mut data = vec![direction];
        data.extend_from_slice(&self.salt);
        data.extend_from_slice(&self.seq.to_be_bytes());
        data
    }

    async fn read<T: DeserializeOwned>(&mut self) -> Result<T, Failure> {
        let n = self.socket.read_u32().await.map_err(|_| Failure::Closed)? as usize;
        if !(1..=LIMIT).contains(&n) {
            return Err(Failure::Invalid);
        }
        let mut data = self.prefix(b'I');
        let start = data.len();
        data.resize(start + n, 0);
        let mut tag = [0u8; 32];
        self.socket
            .read_exact(&mut data[start..])
            .await
            .map_err(|_| Failure::Closed)?;
        self.socket
            .read_exact(&mut tag)
            .await
            .map_err(|_| Failure::Closed)?;
        hmac::verify(&self.key, &data, &tag).map_err(|_| Failure::Invalid)?;
        serde_json::from_slice(&data[start..]).map_err(|_| Failure::Invalid)
    }

    async fn send(&mut self, request: Request<'_>) -> Result<Reply, Failure> {
        self.seq = self.seq.checked_add(1).ok_or(Failure::Expired)?;
        let mut data = self.prefix(b'M');
        let start = data.len();
        serde_json::to_writer(&mut data, &request).map_err(|_| Failure::Invalid)?;
        let tag = hmac::sign(&self.key, &data);
        let mut frame = Vec::with_capacity(data.len());
        frame.extend_from_slice(&((data.len() - start) as u32).to_be_bytes());
        frame.extend_from_slice(&data[start..]);
        frame.extend_from_slice(tag.as_ref());
        self.socket
            .write_all(&frame)
            .await
            .map_err(|_| Failure::Closed)?;
        self.read().await
    }

    pub async fn exchange(
        &mut self,
        target: &Target,
        instruction: Instruction<'_>,
    ) -> Result<(Document, Reply), Failure> {
        if !target.active() {
            return Err(Failure::Revoked);
        }
        let owner = target.scope.owner();
        let task = format!("{}.{}", owner.task_id.0, owner.epoch);
        let until = SystemTime::now() + TIMEOUT;
        let request = Request {
            task: &task,
            root: &target.root,
            path: &target.path,
            disk: &target.disk.sha256,
            deadline: until
                .duration_since(UNIX_EPOCH)
                .map_err(|_| Failure::Expired)?
                .as_millis() as u64,
            instruction,
        };
        let mut reply = timeout(TIMEOUT, self.send(request))
            .await
            .map_err(|_| Failure::Expired)??;
        if reply.task != task || !target.active() {
            return Err(Failure::Revoked);
        }
        if let Some(error) = reply.error {
            return Err(error);
        }
        let document = reply.document.take().ok_or(Failure::Invalid)?;
        Ok((document, reply))
    }
}
