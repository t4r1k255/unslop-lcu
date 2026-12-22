//! Standalone lightweight local service (`unslop-service`) implementing the
//! snapshot + monotonic revision protocol from `CANLI-ISTEMCI-PLANI.md`.
//!
//! Uses a single loopback `127.0.0.1` TLS port for both HTTPS REST and WAMP
//! WebSocket events, tagged with `(instanceId, revision)`.

pub mod backend;
pub mod memory;
pub mod persistence;

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{json, Value};
use thiserror::Error;
use tungstenite::Message;
use unslop_proto::{
    encode_service_wamp_event, GameflowPhase, LockfileInfo, PerkPageDto,
    ServiceSnapshotEnvelope, WampEventType,
};

pub use backend::{Backend, BackendError, BackendEvent, MockBackend, QueueScenario};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("TLS certificate error: {0}")]
    Rcgen(#[from] rcgen::Error),
    #[error("TLS config error: {0}")]
    Rustls(#[from] rustls::Error),
    #[error("discovery file error: {0}")]
    Discovery(String),
}

/// Configuration for [`ServiceServer`].
#[derive(Debug, Clone)]
pub struct ServiceConfig {
    pub lockfile_path: PathBuf,
    pub state_path: Option<PathBuf>,
    /// Pass `0` to bind an ephemeral loopback port.
    pub port: u16,
    pub scenario: QueueScenario,
}

impl Default for ServiceConfig {
    fn default() -> Self {
        Self {
            lockfile_path: PathBuf::from("/tmp/unslop-service.lockfile"),
            state_path: None,
            port: 0,
            scenario: QueueScenario::Aram,
        }
    }
}

struct PreReadStream<S> {
    inner: S,
    prefix: Vec<u8>,
    pos: usize,
}

impl<S> PreReadStream<S> {
    fn new(inner: S, prefix: Vec<u8>) -> Self {
        Self {
            inner,
            prefix,
            pos: 0,
        }
    }
}

impl<S: Read> Read for PreReadStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos < self.prefix.len() {
            let remaining = &self.prefix[self.pos..];
            let n = remaining.len().min(buf.len());
            buf[..n].copy_from_slice(&remaining[..n]);
            self.pos += n;
            return Ok(n);
        }
        self.inner.read(buf)
    }
}

impl<S: Write> Write for PreReadStream<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct ServerState {
    backend: Box<dyn Backend>,
    instance_id: String,
    revision: u64,
}

impl ServerState {
    fn snapshot(&self) -> ServiceSnapshotEnvelope {
        ServiceSnapshotEnvelope {
            instance_id: self.instance_id.clone(),
            revision: self.revision,
            state: self.backend.snapshot_state(),
        }
    }

    fn next_revision(&mut self) -> u64 {
        self.revision += 1;
        self.revision
    }
}

struct SharedContext {
    state: Mutex<ServerState>,
    subscribers: Mutex<Vec<mpsc::Sender<String>>>,
    expected_auth: String,
    shutdown: AtomicBool,
}

impl SharedContext {
    fn broadcast(&self, instance_id: &str, revision: u64, events: Vec<BackendEvent>) {
        if events.is_empty() {
            return;
        }
        let frames: Vec<String> = events
            .iter()
            .map(|e| {
                encode_service_wamp_event(&e.uri, e.event_type, &e.data, instance_id, revision)
            })
            .collect();
        self.broadcast_raw(frames);
    }

    fn broadcast_raw(&self, frames: Vec<String>) {
        let mut subs = self.subscribers.lock().expect("subscribers poisoned");
        subs.retain(|tx| {
            for frame in &frames {
                if tx.send(frame.clone()).is_err() {
                    return false;
                }
            }
            true
        });
    }

    fn add_subscriber(&self, tx: mpsc::Sender<String>) {
        self.subscribers
            .lock()
            .expect("subscribers poisoned")
            .push(tx);
    }
}

/// Running single-port HTTPS + WAMP WebSocket `unslop-service` instance.
pub struct ServiceServer {
    lockfile: LockfileInfo,
    lockfile_path: PathBuf,
    instance_id: String,
    shared: Arc<SharedContext>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
}

impl ServiceServer {
    /// Start a service backed by [`MockBackend`] using `cfg`.
    pub fn start(cfg: ServiceConfig) -> Result<Self, ServiceError> {
        let backend = MockBackend::new(cfg.scenario, cfg.state_path.clone());
        Self::start_with_backend(cfg, Box::new(backend))
    }

    /// Start a service with a custom [`Backend`] implementation.
    pub fn start_with_backend(
        cfg: ServiceConfig,
        backend: Box<dyn Backend>,
    ) -> Result<Self, ServiceError> {
        let tls_config = build_tls_config()?;
        let listener = TcpListener::bind(("127.0.0.1", cfg.port))?;
        let port = listener.local_addr()?.port();

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        let token = format!("svc-{port}-{pid}-{:x}", nanos & 0xffff_ffff);
        let instance_id = format!("inst-{pid}-{port}-{:x}", nanos);

        let lockfile = LockfileInfo {
            process_name: "unslop-service".to_string(),
            pid,
            port,
            token,
            protocol: "https".to_string(),
        };

        if let Some(parent) = cfg.lockfile_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        std::fs::write(&cfg.lockfile_path, lockfile.to_lockfile_string())
            .map_err(|e| ServiceError::Discovery(format!("{}: {e}", cfg.lockfile_path.display())))?;

        let expected_auth = lockfile.basic_auth_header();
        let shared = Arc::new(SharedContext {
            state: Mutex::new(ServerState {
                backend,
                instance_id: instance_id.clone(),
                revision: 1,
            }),
            subscribers: Mutex::new(Vec::new()),
            expected_auth,
            shutdown: AtomicBool::new(false),
        });

        let shared_accept = Arc::clone(&shared);
        let accept_thread = thread::Builder::new()
            .name("unslop-service-accept".to_string())
            .spawn(move || accept_loop(listener, tls_config, shared_accept))?;

        memory::trim_working_set();

        Ok(Self {
            lockfile,
            lockfile_path: cfg.lockfile_path,
            instance_id,
            shared,
            accept_thread: Mutex::new(Some(accept_thread)),
        })
    }

    pub fn lockfile(&self) -> &LockfileInfo {
        &self.lockfile
    }

    pub fn lockfile_path(&self) -> &Path {
        &self.lockfile_path
    }

    pub fn instance_id(&self) -> &str {
        &self.instance_id
    }

    pub fn revision(&self) -> u64 {
        self.shared.state.lock().expect("state poisoned").revision
    }

    pub fn snapshot(&self) -> ServiceSnapshotEnvelope {
        self.shared.state.lock().expect("state poisoned").snapshot()
    }

    pub fn set_phase(&self, phase: GameflowPhase) {
        let (inst, rev, events) = {
            let mut st = self.shared.state.lock().expect("state poisoned");
            let events = st.backend.set_phase(phase);
            let rev = st.next_revision();
            (st.instance_id.clone(), rev, events)
        };
        self.shared.broadcast(&inst, rev, events);
        memory::trim_working_set();
    }

    pub fn advance_phase(&self) -> GameflowPhase {
        let (phase, inst, rev, events) = {
            let mut st = self.shared.state.lock().expect("state poisoned");
            let (phase, events) = st.backend.advance_phase();
            let rev = st.next_revision();
            (phase, st.instance_id.clone(), rev, events)
        };
        self.shared.broadcast(&inst, rev, events);
        memory::trim_working_set();
        phase
    }

    /// Inject a raw tagged WAMP event (used by reconnect/regression tests).
    pub fn inject_wamp_event_for_test(
        &self,
        uri: &str,
        data: Value,
        instance_id: &str,
        revision: u64,
    ) {
        let frame = encode_service_wamp_event(uri, WampEventType::Update, &data, instance_id, revision);
        self.shared.broadcast_raw(vec![frame]);
    }

    pub fn shutdown(&self) {
        if self.shared.shutdown.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = TcpStream::connect_timeout(
            &format!("127.0.0.1:{}", self.lockfile.port)
                .parse()
                .expect("valid loopback addr"),
            Duration::from_millis(200),
        );
        if let Some(handle) = self
            .accept_thread
            .lock()
            .expect("accept_thread poisoned")
            .take()
        {
            let _ = handle.join();
        }
        let _ = std::fs::remove_file(&self.lockfile_path);
    }
}

impl Drop for ServiceServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn build_tls_config() -> Result<Arc<ServerConfig>, ServiceError> {
    let sans = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    let certified = rcgen::generate_simple_self_signed(sans)?;
    let cert_der = CertificateDer::from(certified.cert.der().to_vec());
    let key_der =
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(certified.key_pair.serialize_der()));

    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)?;
    Ok(Arc::new(config))
}

fn accept_loop(listener: TcpListener, tls_config: Arc<ServerConfig>, shared: Arc<SharedContext>) {
    for stream in listener.incoming() {
        if shared.shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(tcp) = stream else {
            continue;
        };
        let _ = tcp.set_nodelay(true);
        let tls_cfg = Arc::clone(&tls_config);
        let shared_conn = Arc::clone(&shared);
        thread::spawn(move || {
            handle_connection(tcp, tls_cfg, shared_conn);
        });
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

fn read_http_head<R: Read>(stream: &mut R, buf: &mut Vec<u8>) -> io::Result<Option<usize>> {
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = find_header_end(buf) {
            return Ok(Some(end));
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP headers too large",
            ));
        }
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn parse_head_fields(
    head_bytes: &[u8],
) -> Result<(String, String, u8, Vec<(String, String)>), ()> {
    let mut headers_buf = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers_buf);
    match req.parse(head_bytes) {
        Ok(httparse::Status::Complete(_)) => {
            let method = req.method.ok_or(())?.to_string();
            let raw_path = req.path.ok_or(())?;
            let path = raw_path.split('?').next().unwrap_or(raw_path).to_string();
            let version = req.version.unwrap_or(1);
            let mut headers = Vec::with_capacity(req.headers.len());
            for h in req.headers.iter() {
                headers.push((
                    h.name.to_ascii_lowercase(),
                    String::from_utf8_lossy(h.value).trim().to_string(),
                ));
            }
            Ok((method, path, version, headers))
        }
        _ => Err(()),
    }
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn handle_connection(tcp: TcpStream, tls_config: Arc<ServerConfig>, shared: Arc<SharedContext>) {
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
    let Ok(tls_conn) = ServerConnection::new(tls_config) else {
        return;
    };
    let mut tls = StreamOwned::new(tls_conn, tcp);
    let mut buf = Vec::with_capacity(2048);

    loop {
        if shared.shutdown.load(Ordering::SeqCst) {
            break;
        }
        let header_end = match read_http_head(&mut tls, &mut buf) {
            Ok(Some(end)) => end,
            _ => break,
        };
        let Ok((method, path, version, headers)) = parse_head_fields(&buf[..header_end]) else {
            let _ = write_json_response(&mut tls, 400, "Bad Request", &error_body(400, "Bad HTTP request"), false);
            break;
        };
        let auth_ok = header_value(&headers, "authorization")
            .is_some_and(|v| v == shared.expected_auth);
        if !auth_ok {
            let _ = write_json_response(&mut tls, 401, "Unauthorized", &error_body(401, "Unauthorized"), false);
            break;
        }

        let is_ws = header_value(&headers, "upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
        if is_ws {
            let _ = tls.sock.set_read_timeout(Some(Duration::from_millis(50)));
            let pre_read = PreReadStream::new(tls, buf);
            handle_websocket(pre_read, shared);
            return;
        }

        let content_length: usize = header_value(&headers, "content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if content_length > MAX_BODY_BYTES {
            let _ = write_json_response(&mut tls, 413, "Payload Too Large", &error_body(413, "Body too large"), false);
            break;
        }
        let total_needed = header_end + content_length;
        let mut chunk = [0u8; 4096];
        let mut read_err = false;
        while buf.len() < total_needed {
            match tls.read(&mut chunk) {
                Ok(0) | Err(_) => {
                    read_err = true;
                    break;
                }
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        if read_err {
            break;
        }

        let body = buf[header_end..total_needed].to_vec();
        buf.drain(..total_needed);

        let conn_hdr = header_value(&headers, "connection").unwrap_or("");
        let keep_alive = if version == 0 {
            conn_hdr.eq_ignore_ascii_case("keep-alive")
        } else {
            !conn_hdr.eq_ignore_ascii_case("close")
        };

        let (status, reason, resp_body, broadcast) = route_request(&shared, &method, &path, &body);
        if let Some((inst, rev, events)) = broadcast {
            shared.broadcast(&inst, rev, events);
        }

        if write_json_response(&mut tls, status, reason, &resp_body, keep_alive).is_err() {
            break;
        }
        if !keep_alive {
            break;
        }
    }
}

fn handle_websocket(
    pre_read: PreReadStream<StreamOwned<ServerConnection, TcpStream>>,
    shared: Arc<SharedContext>,
) {
    let Ok(mut ws) = tungstenite::accept(pre_read) else {
        return;
    };
    let (tx, rx) = mpsc::channel::<String>();
    let mut subscribed = false;

    loop {
        if shared.shutdown.load(Ordering::SeqCst) {
            let _ = ws.close(None);
            break;
        }
        while let Ok(frame) = rx.try_recv() {
            if ws.send(Message::Text(frame.into())).is_err() {
                return;
            }
        }
        match ws.read() {
            Ok(Message::Text(text)) => {
                if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&text) {
                    if items.len() >= 2 && items[1].as_str() == Some("OnJsonApiEvent") {
                        match items[0].as_u64() {
                            Some(5) if !subscribed => {
                                subscribed = true;
                                shared.add_subscriber(tx.clone());
                            }
                            Some(6) => {
                                subscribed = false;
                            }
                            _ => {}
                        }
                    }
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = ws.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => {
                let _ = ws.close(None);
                break;
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(ref e))
                if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) =>
            {
                continue;
            }
            Err(_) => break,
        }
    }
}

fn error_body(status: u16, message: &str) -> String {
    json!({
        "errorCode": "SERVICE_ERROR",
        "httpStatus": status,
        "message": message,
    })
    .to_string()
}

fn write_json_response<W: Write>(
    stream: &mut W,
    status: u16,
    reason: &str,
    body: &str,
    keep_alive: bool,
) -> io::Result<()> {
    let conn = if keep_alive { "keep-alive" } else { "close" };
    let header = if status == 204 {
        format!("HTTP/1.1 204 {reason}\r\nConnection: {conn}\r\nContent-Length: 0\r\n\r\n")
    } else {
        format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nConnection: {conn}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
    };
    stream.write_all(header.as_bytes())?;
    if status != 204 && !body.is_empty() {
        stream.write_all(body.as_bytes())?;
    }
    stream.flush()
}

type RouteResult = (u16, &'static str, String, Option<(String, u64, Vec<BackendEvent>)>);

fn json_ok<T: serde::Serialize>(
    val: &T,
    broadcast: Option<(String, u64, Vec<BackendEvent>)>,
) -> RouteResult {
    (
        200,
        "OK",
        serde_json::to_string(val).unwrap_or_else(|_| "{}".to_string()),
        broadcast,
    )
}

fn backend_err(err: BackendError) -> RouteResult {
    let (code, reason) = match err {
        BackendError::BadRequest(_) => (400, "Bad Request"),
        BackendError::NotFound(_) => (404, "Not Found"),
        BackendError::Conflict(_) => (409, "Conflict"),
    };
    (code, reason, error_body(code, &err.to_string()), None)
}

fn route_request(
    shared: &Arc<SharedContext>,
    method: &str,
    path: &str,
    body: &[u8],
) -> RouteResult {
    let mut st = shared.state.lock().expect("state poisoned");

    match (method, path) {
        ("GET", "/unslop-service/v1/snapshot") => json_ok(&st.snapshot(), None),
        ("GET", "/lol-gameflow/v1/gameflow-phase") => json_ok(&st.backend.snapshot_state().phase, None),
        ("GET", "/lol-game-queues/v1/queues") => json_ok(&st.backend.snapshot_state().queues, None),
        ("GET", "/lol-chat/v1/friends") => json_ok(&st.backend.snapshot_state().friends, None),
        ("GET", "/lol-lobby/v2/lobby") => match st.backend.snapshot_state().lobby {
            Some(lobby) => json_ok(&lobby, None),
            None => (404, "Not Found", error_body(404, "No active lobby"), None),
        },
        ("POST", "/lol-lobby/v2/lobby") => {
            let queue_id = serde_json::from_slice::<Value>(body)
                .ok()
                .and_then(|v| {
                    v.get("queueId")
                        .or_else(|| v.get("queue_id"))
                        .and_then(Value::as_i64)
                })
                .unwrap_or(450) as i32;
            match st.backend.create_lobby(queue_id) {
                Ok((lobby, events)) => {
                    let rev = st.next_revision();
                    json_ok(&lobby, Some((st.instance_id.clone(), rev, events)))
                }
                Err(e) => backend_err(e),
            }
        }
        ("DELETE", "/lol-lobby/v2/lobby") => match st.backend.leave_lobby() {
            Ok(events) => {
                let rev = st.next_revision();
                (204, "No Content", String::new(), Some((st.instance_id.clone(), rev, events)))
            }
            Err(e) => backend_err(e),
        },
        ("POST", "/lol-lobby/v2/lobby/matchmaking/search") => match st.backend.start_search() {
            Ok(events) => {
                let rev = st.next_revision();
                json_ok(&json!({}), Some((st.instance_id.clone(), rev, events)))
            }
            Err(e) => backend_err(e),
        },
        ("DELETE", "/lol-lobby/v2/lobby/matchmaking/search") => match st.backend.cancel_search() {
            Ok(events) => {
                let rev = st.next_revision();
                (204, "No Content", String::new(), Some((st.instance_id.clone(), rev, events)))
            }
            Err(e) => backend_err(e),
        },
        ("GET", "/lol-matchmaking/v1/ready-check") => match st.backend.snapshot_state().ready_check {
            Some(rc) => json_ok(&rc, None),
            None => (404, "Not Found", error_body(404, "Not in ready check"), None),
        },
        ("POST", "/lol-matchmaking/v1/ready-check/accept") => match st.backend.accept_ready_check() {
            Ok(events) => {
                let rev = st.next_revision();
                json_ok(&json!({}), Some((st.instance_id.clone(), rev, events)))
            }
            Err(e) => backend_err(e),
        },
        ("POST", "/lol-matchmaking/v1/ready-check/decline") => match st.backend.decline_ready_check() {
            Ok(events) => {
                let rev = st.next_revision();
                json_ok(&json!({}), Some((st.instance_id.clone(), rev, events)))
            }
            Err(e) => backend_err(e),
        },
        ("GET", "/lol-champ-select/v1/session") => match st.backend.snapshot_state().champ_select {
            Some(cs) => json_ok(&cs, None),
            None => (404, "Not Found", error_body(404, "Not in champ select"), None),
        },
        ("GET", "/lol-perks/v1/pages") => json_ok(&st.backend.perk_pages(), None),
        ("POST", "/lol-perks/v1/pages") => {
            let Ok(page) = serde_json::from_slice::<PerkPageDto>(body) else {
                return (400, "Bad Request", error_body(400, "Invalid perk page"), None);
            };
            let (saved, events) = st.backend.upsert_perk_page(page);
            let rev = st.next_revision();
            json_ok(&saved, Some((st.instance_id.clone(), rev, events)))
        }
        ("POST", "/__mock/advance") => {
            let (phase, events) = st.backend.advance_phase();
            let rev = st.next_revision();
            json_ok(&phase, Some((st.instance_id.clone(), rev, events)))
        }
        ("POST", "/__mock/set-phase") => {
            let phase: GameflowPhase = serde_json::from_slice(body).unwrap_or(GameflowPhase::Lobby);
            let events = st.backend.set_phase(phase);
            let rev = st.next_revision();
            json_ok(&phase, Some((st.instance_id.clone(), rev, events)))
        }
        ("GET", "/lol-honor-v2/v1/ballot") => match st.backend.snapshot_state().honor_ballot {
            Some(b) => json_ok(&b, None),
            None => (404, "Not Found", error_body(404, "No honor ballot"), None),
        },
        ("GET", "/lol-end-of-game/v1/eog-stats-block") => {
            match st.backend.snapshot_state().end_of_game {
                Some(e) => json_ok(&e, None),
                None => (404, "Not Found", error_body(404, "No EOG stats"), None),
            }
        }
        ("POST", "/lol-lobby/v2/play-again") => {
            let events = st.backend.set_phase(GameflowPhase::Lobby);
            let rev = st.next_revision();
            json_ok(&json!({}), Some((st.instance_id.clone(), rev, events)))
        }
        ("PATCH", p) if p.starts_with("/lol-champ-select/v1/session/actions/") => {
            let champ_id = serde_json::from_slice::<Value>(body)
                .ok()
                .and_then(|v| v.get("championId").and_then(Value::as_i64))
                .unwrap_or(0) as i32;
            match st.backend.pick_card(champ_id) {
                Ok(events) => {
                    let rev = st.next_revision();
                    json_ok(&json!({}), Some((st.instance_id.clone(), rev, events)))
                }
                Err(e) => backend_err(e),
            }
        }
        ("POST", p) if p.starts_with("/lol-champ-select/v1/session/bench/swap/") => {
            let Ok(champ_id) = p
                .trim_start_matches("/lol-champ-select/v1/session/bench/swap/")
                .parse::<i32>()
            else {
                return (400, "Bad Request", error_body(400, "Invalid champion ID"), None);
            };
            match st.backend.bench_swap(champ_id) {
                Ok(events) => {
                    let rev = st.next_revision();
                    json_ok(&json!({}), Some((st.instance_id.clone(), rev, events)))
                }
                Err(e) => backend_err(e),
            }
        }
        ("PUT", p) if p.starts_with("/lol-perks/v1/pages/") => {
            let id = p
                .trim_start_matches("/lol-perks/v1/pages/")
                .parse::<i64>()
                .unwrap_or(0);
            let Ok(mut page) = serde_json::from_slice::<PerkPageDto>(body) else {
                return (400, "Bad Request", error_body(400, "Invalid perk page"), None);
            };
            page.id = id;
            let (saved, events) = st.backend.upsert_perk_page(page);
            let rev = st.next_revision();
            json_ok(&saved, Some((st.instance_id.clone(), rev, events)))
        }
        _ => (404, "Not Found", error_body(404, path), None),
    }
}
