//! Mock League Client Update (LCU) single-port HTTPS REST + WSS WAMP server.
//!
//! Designed strictly for local integration testing and offline UI development.
//! Binds exclusively to loopback `127.0.0.1` with an ephemeral self-signed TLS
//! certificate generated via `rcgen`.

mod state;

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
use state::{MockState, PendingEvent};
use thiserror::Error;
use tungstenite::Message;
use unslop_proto::{
    encode_wamp_event, GameflowPhase, HonorSubmitDto, LockfileInfo, MySelectionUpdateDto,
    PerkPageDto,
};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum MockError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("TLS certificate generation error: {0}")]
    Rcgen(#[from] rcgen::Error),
    #[error("TLS config error: {0}")]
    Rustls(#[from] rustls::Error),
    #[error("lockfile write error: {0}")]
    Lockfile(String),
}

/// Configuration for [`MockLcuServer`].
#[derive(Debug, Clone)]
pub struct MockLcuConfig {
    pub lockfile_path: PathBuf,
    /// Pass `0` to let the OS assign an ephemeral loopback port.
    pub port: u16,
    /// Delay before `GET /lol-login/v1/session` transitions from `IN_PROGRESS` to `SUCCEEDED`.
    pub auto_login_delay_ms: u64,
    pub initial_phase: GameflowPhase,
}

impl Default for MockLcuConfig {
    fn default() -> Self {
        Self {
            lockfile_path: PathBuf::from("/tmp/unslop-mock.lockfile"),
            port: 0,
            auto_login_delay_ms: 0,
            initial_phase: GameflowPhase::Lobby,
        }
    }
}

/// Replays already-read HTTP header bytes before delegating to the inner stream.
///
/// Allows single-port demuxing where the HTTP upgrade request is parsed with
/// `httparse` and then handed verbatim to `tungstenite::accept`.
pub struct PreReadStream<S> {
    inner: S,
    prefix: Vec<u8>,
    pos: usize,
}

impl<S> PreReadStream<S> {
    pub fn new(inner: S, prefix: Vec<u8>) -> Self {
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

struct SharedContext {
    state: Mutex<MockState>,
    subscribers: Mutex<Vec<mpsc::Sender<String>>>,
    expected_auth: String,
    shutdown: AtomicBool,
}

impl SharedContext {
    fn broadcast_events(&self, events: Vec<PendingEvent>) {
        if events.is_empty() {
            return;
        }
        let frames: Vec<String> = events
            .iter()
            .map(|e| encode_wamp_event(&e.uri, e.event_type, &e.data))
            .collect();
        let mut subs = self.subscribers.lock().expect("subscribers poisoned");
        subs.retain(|tx| {
            let mut ok = true;
            for frame in &frames {
                if tx.send(frame.clone()).is_err() {
                    ok = false;
                    break;
                }
            }
            ok
        });
    }

    fn add_subscriber(&self, tx: mpsc::Sender<String>) {
        self.subscribers
            .lock()
            .expect("subscribers poisoned")
            .push(tx);
    }
}

/// Running single-port HTTPS + WSS mock LCU server.
pub struct MockLcuServer {
    lockfile: LockfileInfo,
    lockfile_path: PathBuf,
    shared: Arc<SharedContext>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
}

impl MockLcuServer {
    /// Start the server on `127.0.0.1:<cfg.port>` and write the lockfile.
    pub fn start(cfg: MockLcuConfig) -> Result<Self, MockError> {
        let tls_config = build_tls_config()?;
        let listener = TcpListener::bind(("127.0.0.1", cfg.port))?;
        let port = listener.local_addr()?.port();

        let token = generate_mock_token(port);
        let lockfile = LockfileInfo {
            process_name: "mock-lcu".to_string(),
            pid: std::process::id(),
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
            .map_err(|e| MockError::Lockfile(format!("{}: {e}", cfg.lockfile_path.display())))?;

        let start_logged_in = cfg.auto_login_delay_ms == 0;
        let expected_auth = lockfile.basic_auth_header();
        let shared = Arc::new(SharedContext {
            state: Mutex::new(MockState::new(cfg.initial_phase, start_logged_in)),
            subscribers: Mutex::new(Vec::new()),
            expected_auth,
            shutdown: AtomicBool::new(false),
        });

        if cfg.auto_login_delay_ms > 0 {
            let shared_login = Arc::clone(&shared);
            let delay_ms = cfg.auto_login_delay_ms;
            thread::spawn(move || {
                let mut elapsed = 0u64;
                while elapsed < delay_ms {
                    if shared_login.shutdown.load(Ordering::SeqCst) {
                        return;
                    }
                    let step = (delay_ms - elapsed).min(25);
                    thread::sleep(Duration::from_millis(step));
                    elapsed += step;
                }
                if shared_login.shutdown.load(Ordering::SeqCst) {
                    return;
                }
                let evt = {
                    let mut st = shared_login.state.lock().expect("state poisoned");
                    st.login_session.state = "SUCCEEDED".to_string();
                    PendingEvent::update("/lol-login/v1/session", &st.login_session)
                };
                shared_login.broadcast_events(vec![evt]);
            });
        }

        let shared_accept = Arc::clone(&shared);
        let accept_thread = thread::spawn(move || {
            accept_loop(listener, tls_config, shared_accept);
        });

        Ok(Self {
            lockfile,
            lockfile_path: cfg.lockfile_path,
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

    pub fn ux_killed(&self) -> bool {
        self.shared.state.lock().expect("state poisoned").ux_killed
    }

    pub fn ux_kill_count(&self) -> u32 {
        self.shared
            .state
            .lock()
            .expect("state poisoned")
            .ux_kill_count
    }

    pub fn ux_launch_count(&self) -> u32 {
        self.shared
            .state
            .lock()
            .expect("state poisoned")
            .ux_launch_count
    }

    pub fn quit_called(&self) -> bool {
        self.shared
            .state
            .lock()
            .expect("state poisoned")
            .quit_called
    }

    pub fn reopen_ux(&self, notify: bool) {
        self.shared.state.lock().expect("state poisoned").ux_killed = false;
        if notify {
            self.shared.broadcast_events(vec![PendingEvent::update(
                "/riotclient/ux-state", &json!("ShowMain"),
            )]);
        }
    }

    /// Simulate another UI answering before the WAMP notification arrives.
    pub fn decline_silently(&self) {
        let mut state = self.shared.state.lock().expect("state poisoned");
        state.ready_check.as_mut().unwrap().player_response = "Declined".into();
    }

    pub fn offer_aram_cards(&self) {
        let event = {
            let mut st = self.shared.state.lock().expect("state poisoned");
            let cs = st.champ_select.as_mut().unwrap();
            cs.queue_id = 2400;
            cs.allow_subset_champion_picks = true;
            cs.my_team[0].champion_id = 0;
            cs.my_team[0].champion_pick_intent = 0;
            cs.actions.truncate(1);
            cs.actions[0][0].action_type = "pick".into();
            cs.actions[0][0].id = 0;
            PendingEvent::update("/lol-champ-select/v1/session", cs)
        };
        self.shared.broadcast_events(vec![event]);
    }

    pub fn set_phase(&self, phase: GameflowPhase) {
        let events = {
            let mut st = self.shared.state.lock().expect("state poisoned");
            st.apply_phase(phase)
        };
        self.shared.broadcast_events(events);
    }

    pub fn advance_phase(&self) -> GameflowPhase {
        let (phase, events) = {
            let mut st = self.shared.state.lock().expect("state poisoned");
            st.advance_phase()
        };
        self.shared.broadcast_events(events);
        phase
    }

    pub fn perk_pages(&self) -> Vec<PerkPageDto> {
        self.shared
            .state
            .lock()
            .expect("state poisoned")
            .perk_pages
            .clone()
    }

    pub fn submitted_honors(&self) -> Vec<HonorSubmitDto> {
        self.shared
            .state
            .lock()
            .expect("state poisoned")
            .submitted_honors
            .clone()
    }

    pub fn shutdown(&self) {
        if self.shared.shutdown.swap(true, Ordering::SeqCst) {
            return;
        }
        // Wake the blocking `listener.accept()`.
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

impl Drop for MockLcuServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn build_tls_config() -> Result<Arc<ServerConfig>, MockError> {
    let sans = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    let certified = rcgen::generate_simple_self_signed(sans)?;
    let cert_der = CertificateDer::from(certified.cert.der().to_vec());
    let key_der =
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(certified.key_pair.serialize_der()));

    let config = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key_der)?;
    Ok(Arc::new(config))
}

fn generate_mock_token(port: u16) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("mock-{port}-{}-{:x}", std::process::id(), nanos & 0xffff_ffff)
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

struct ParsedRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    keep_alive: bool,
    is_websocket_upgrade: bool,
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
            let path = raw_path
                .split('?')
                .next()
                .unwrap_or(raw_path)
                .to_string();
            let version = req.version.unwrap_or(1);
            let mut headers = Vec::with_capacity(req.headers.len());
            for h in req.headers.iter() {
                let name = h.name.to_ascii_lowercase();
                let val = String::from_utf8_lossy(h.value).trim().to_string();
                headers.push((name, val));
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
    let mut buf = Vec::with_capacity(4096);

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
            .map(|v| v == shared.expected_auth)
            .unwrap_or(false);
        if !auth_ok {
            let _ = write_json_response(
                &mut tls,
                401,
                "Unauthorized",
                &error_body(401, "Invalid authorization"),
                false,
            );
            break;
        }

        let is_ws = header_value(&headers, "upgrade")
            .map(|v| v.eq_ignore_ascii_case("websocket"))
            .unwrap_or(false);

        if is_ws {
            // Hand off the exact raw HTTP upgrade request bytes + live TLS stream to tungstenite.
            let _ = tls.sock.set_read_timeout(Some(Duration::from_millis(50)));
            let pre_read = PreReadStream::new(tls, buf);
            handle_websocket(pre_read, shared);
            return;
        }

        let content_length: usize = header_value(&headers, "content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if content_length > MAX_BODY_BYTES {
            let _ = write_json_response(
                &mut tls,
                413,
                "Payload Too Large",
                &error_body(413, "Request body too large"),
                false,
            );
            break;
        }

        let total_needed = header_end + content_length;
        let mut chunk = [0u8; 4096];
        let mut read_err = false;
        while buf.len() < total_needed {
            match tls.read(&mut chunk) {
                Ok(0) => {
                    read_err = true;
                    break;
                }
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => {
                    read_err = true;
                    break;
                }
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

        let req = ParsedRequest {
            method,
            path,
            headers,
            body,
            keep_alive,
            is_websocket_upgrade: false,
        };
        let _ = (&req.headers, req.is_websocket_upgrade);

        let (status, reason, resp_body, events) = route_request(&shared, &req);
        if !events.is_empty() {
            shared.broadcast_events(events);
        }

        if write_json_response(&mut tls, status, reason, &resp_body, req.keep_alive).is_err() {
            break;
        }
        if !req.keep_alive {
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

        // Flush any queued broadcast events to this client.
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
                if e.kind() == io::ErrorKind::WouldBlock
                    || e.kind() == io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(_) => break,
        }
    }
}

fn error_body(status: u16, message: &str) -> String {
    json!({
        "errorCode": "RPC_ERROR",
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

fn json_ok<T: serde::Serialize>(val: &T, events: Vec<PendingEvent>) -> (u16, &'static str, String, Vec<PendingEvent>) {
    (
        200,
        "OK",
        serde_json::to_string(val).unwrap_or_else(|_| "{}".to_string()),
        events,
    )
}

fn not_found(msg: &str) -> (u16, &'static str, String, Vec<PendingEvent>) {
    (404, "Not Found", error_body(404, msg), Vec::new())
}

fn bad_request(msg: &str) -> (u16, &'static str, String, Vec<PendingEvent>) {
    (400, "Bad Request", error_body(400, msg), Vec::new())
}

fn route_request(
    shared: &Arc<SharedContext>,
    req: &ParsedRequest,
) -> (u16, &'static str, String, Vec<PendingEvent>) {
    let method = req.method.as_str();
    let path = req.path.as_str();

    let mut st = shared.state.lock().expect("state poisoned");

    match (method, path) {
        // ---- Login & Patcher ----
        ("GET", "/lol-login/v1/session") => json_ok(&st.login_session, Vec::new()),
        ("GET", "/patcher/v1/products/league_of_legends/state") => {
            json_ok(&st.patcher_status, Vec::new())
        }

        // ---- UX Lifecycle & Process Control ----
        ("POST", "/riotclient/kill-ux") => {
            st.ux_killed = true;
            st.ux_kill_count += 1;
            json_ok(&json!({}), Vec::new())
        }
        ("POST", "/riotclient/launch-ux") => {
            st.ux_killed = false;
            st.ux_launch_count += 1;
            json_ok(&json!({}), Vec::new())
        }
        ("GET", "/lol-game-queues/v1/queues") => json_ok(
            &json!([
                {"id":420,"mapId":11,"name":"Ranked","isVisible":true,"queueAvailability":"Available"},
                {"id":450,"mapId":12,"name":"ARAM","isVisible":true,"queueAvailability":"Available"},
                {"id":2400,"mapId":12,"name":"ARAM: Mayhem","isVisible":true,"queueAvailability":"Available"},
                {"id":3270,"mapId":12,"name":"ARAM: Mayhem","isCustom":true,"isVisible":true,"queueAvailability":"Available"},
                {"id":9992,"mapId":11,"name":"Test","isVisible":true,"queueAvailability":"Disabled"}
            ]),
            Vec::new(),
        ),
        ("GET", "/riotclient/ux-state") => {
            let label = if st.ux_killed { "Quit" } else { "Running" };
            json_ok(&label, Vec::new())
        }
        ("POST", "/process-control/v1/process/quit") => {
            st.quit_called = true;
            json_ok(&json!({}), Vec::new())
        }

        // ---- Gameflow ----
        ("GET", "/lol-gameflow/v1/gameflow-phase") => json_ok(&st.phase, Vec::new()),

        // ---- Lobby ----
        ("GET", "/lol-lobby/v2/lobby") => match &st.lobby {
            Some(lobby) => json_ok(lobby, Vec::new()),
            None => not_found("No active lobby"),
        },
        ("POST", "/lol-lobby/v2/lobby") => {
            let queue_id = serde_json::from_slice::<Value>(&req.body)
                .ok()
                .and_then(|v| {
                    v.get("queueId")
                        .or_else(|| v.get("queue_id"))
                        .and_then(Value::as_i64)
                })
                .unwrap_or(420) as i32;
            let (lobby, events) = st.create_lobby(queue_id);
            json_ok(&lobby, events)
        }
        ("PUT", "/lol-lobby/v2/lobby/members/localMember/position-preferences") => {
            let parsed = serde_json::from_slice::<Value>(&req.body).unwrap_or(Value::Null);
            let first = parsed
                .get("firstPreference")
                .or_else(|| parsed.get("firstPositionPreference"))
                .and_then(Value::as_str)
                .unwrap_or("FILL")
                .to_string();
            let second = parsed
                .get("secondPreference")
                .or_else(|| parsed.get("secondPositionPreference"))
                .and_then(Value::as_str)
                .unwrap_or("UNSELECTED")
                .to_string();
            match st.set_position_prefs(first, second) {
                Some(evt) => json_ok(&json!({}), vec![evt]),
                None => not_found("No active lobby"),
            }
        }
        ("POST", "/lol-lobby/v2/lobby/invitations") => {
            if let Ok(val) = serde_json::from_slice::<Value>(&req.body) {
                let ids: Vec<u64> = if let Some(arr) = val.as_array() {
                    arr.iter()
                        .filter_map(|item| item.get("toSummonerId").and_then(Value::as_u64))
                        .collect()
                } else {
                    val.get("toSummonerId")
                        .and_then(Value::as_u64)
                        .into_iter()
                        .collect()
                };
                st.invitations.extend(ids);
            }
            json_ok(&json!([]), Vec::new())
        }
        ("GET", "/lol-game-data/assets/v1/champion-summary.json") => json_ok(
            &json!([
                {"id":63,"name":"Brand","alias":"Brand"},
                {"id":223,"name":"Tahm Kench","alias":"TahmKench"},
                {"id":-1,"name":"None"}
            ]),
            Vec::new(),
        ),
        ("GET", "/lol-matchmaking/v1/search") => match &st.search_state {
            Some(search) => json_ok(search, Vec::new()),
            None => not_found("No search"),
        },
        ("POST", "/lol-lobby/v2/lobby/matchmaking/search") => {
            let events = st.apply_phase(GameflowPhase::Matchmaking);
            json_ok(&json!({}), events)
        }
        ("DELETE", "/lol-lobby/v2/lobby/matchmaking/search") => {
            let events = st.apply_phase(GameflowPhase::Lobby);
            (204, "No Content", String::new(), events)
        }
        ("POST", "/lol-lobby/v2/play-again") => {
            let events = st.apply_phase(GameflowPhase::Lobby);
            json_ok(&json!({}), events)
        }

        // ---- Friends & Chat ----
        ("GET", "/lol-chat/v1/friends") => json_ok(&st.friends, Vec::new()),

        // ---- Ready Check ----
        ("GET", "/lol-matchmaking/v1/ready-check") => match &st.ready_check {
            Some(rc) => json_ok(rc, Vec::new()),
            None => not_found("Not in ready check"),
        },
        ("POST", "/lol-matchmaking/v1/ready-check/accept") => {
            if let Some(ref mut rc) = st.ready_check {
                rc.player_response = "Accepted".to_string();
                let evt = PendingEvent::update("/lol-matchmaking/v1/ready-check", rc);
                json_ok(&json!({}), vec![evt])
            } else {
                not_found("Not in ready check")
            }
        }
        ("POST", "/lol-matchmaking/v1/ready-check/decline") => {
            if let Some(ref mut rc) = st.ready_check {
                rc.player_response = "Declined".to_string();
                let rc_evt = PendingEvent::update("/lol-matchmaking/v1/ready-check", rc);
                let mut events = vec![rc_evt];
                events.extend(st.apply_phase(GameflowPhase::Lobby));
                json_ok(&json!({}), events)
            } else {
                not_found("Not in ready check")
            }
        }

        // ---- Champ Select ----
        ("GET", "/lol-lobby-team-builder/champ-select/v1/subset-champion-list") =>
            json_ok(&json!([63, 223, 164]), Vec::new()),
        ("GET", "/lol-champ-select/v1/session") => match &st.champ_select {
            Some(cs) => json_ok(cs, Vec::new()),
            None => not_found("Not in champ select"),
        },
        ("PATCH", "/lol-champ-select/v1/session/my-selection") => {
            let Ok(upd) = serde_json::from_slice::<MySelectionUpdateDto>(&req.body) else {
                return bad_request("Invalid my-selection payload");
            };
            match st.update_my_selection(upd) {
                Ok(evt) => json_ok(&json!({}), vec![evt]),
                Err(()) => not_found("Not in champ select"),
            }
        }

        // ---- Perks / Runes ----
        ("GET", "/lol-perks/v1/pages") => json_ok(&st.perk_pages, Vec::new()),
        ("POST", "/lol-perks/v1/pages") => {
            let Ok(page) = serde_json::from_slice::<PerkPageDto>(&req.body) else {
                return bad_request("Invalid perk page payload");
            };
            let (created, evt) = st.create_perk_page(page);
            json_ok(&created, vec![evt])
        }

        // ---- Honor & End of Game ----
        ("GET", "/lol-honor-v2/v1/ballot") => match &st.honor_ballot {
            Some(b) => json_ok(b, Vec::new()),
            None => not_found("No honor ballot available"),
        },
        ("POST", "/lol-honor-v2/v1/honor-player") => {
            let Ok(honor) = serde_json::from_slice::<HonorSubmitDto>(&req.body) else {
                return bad_request("Invalid honor payload");
            };
            st.submitted_honors.push(honor);
            json_ok(&json!({}), Vec::new())
        }
        ("GET", "/lol-end-of-game/v1/eog-stats-block") => match &st.eog_stats {
            Some(eog) => json_ok(eog, Vec::new()),
            None => not_found("No end-of-game stats available"),
        },

        // ---- Test Helpers ----
        ("POST", "/__mock/advance") => {
            let (phase, events) = st.advance_phase();
            json_ok(&phase, events)
        }
        ("POST", "/__mock/set-phase") => {
            let phase = parse_phase_payload(&req.body);
            let Some(phase) = phase else {
                return bad_request("Invalid phase payload");
            };
            let events = st.apply_phase(phase);
            json_ok(&phase, events)
        }

        // ---- Parameterized routes ----
        _ => {
            if let Some(rest) = path.strip_prefix("/lol-chat/v1/conversations/") {
                if let Some(conv_id) = rest.strip_suffix("/messages") {
                    return match method {
                        "GET" => {
                            let msgs = st.chat_messages.get(conv_id).cloned().unwrap_or_default();
                            json_ok(&msgs, Vec::new())
                        }
                        "POST" => {
                            let v = serde_json::from_slice::<Value>(&req.body).unwrap_or(Value::Null);
                            let body = v
                                .get("body")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let msg_type = v
                                .get("type")
                                .and_then(Value::as_str)
                                .unwrap_or("groupchat")
                                .to_string();
                            let (msg, evt) = st.add_chat_message(conv_id, body, msg_type);
                            json_ok(&msg, vec![evt])
                        }
                        _ => not_found(path),
                    };
                }
            }

            if let Some(id_str) = path.strip_prefix("/lol-champ-select/v1/session/actions/") {
                if method == "PATCH" {
                    let Ok(action_id) = id_str.parse::<i64>() else {
                        return bad_request("Invalid action id");
                    };
                    let v = serde_json::from_slice::<Value>(&req.body).unwrap_or(Value::Null);
                    let champ_id = v.get("championId").and_then(Value::as_i64).map(|c| c as i32);
                    let completed = v.get("completed").and_then(Value::as_bool);
                    return match st.update_champ_select_action(action_id, champ_id, completed) {
                        Ok(evt) => json_ok(&json!({}), vec![evt]),
                        Err(()) => not_found("Champ select action not found"),
                    };
                }
            }

            if let Some(rest) = path.strip_prefix("/lol-champ-select/v1/session/champion-swaps/") {
                if let Some(id_str) = rest.strip_suffix("/request") {
                    if method == "POST" {
                        let Ok(trade_id) = id_str.parse::<i64>() else {
                            return bad_request("Invalid trade id");
                        };
                        return match st.request_trade(trade_id) {
                            Ok(evt) => json_ok(&json!({}), vec![evt]),
                            Err(()) => not_found("Trade not found"),
                        };
                    }
                }
            }

            if let Some(id_str) = path.strip_prefix("/lol-champ-select/v1/session/bench/swap/") {
                if method == "POST" {
                    let Ok(champ_id) = id_str.parse::<i32>() else {
                        return bad_request("Invalid champion id");
                    };
                    return match st.bench_swap(champ_id) {
                        Ok(evt) => json_ok(&json!({}), vec![evt]),
                        Err(()) => not_found("Bench champion not found"),
                    };
                }
            }

            if let Some(id_str) = path.strip_prefix("/lol-perks/v1/pages/") {
                let Ok(page_id) = id_str.parse::<i64>() else {
                    return bad_request("Invalid perk page id");
                };
                return match method {
                    "PUT" => {
                        let Ok(page) = serde_json::from_slice::<PerkPageDto>(&req.body) else {
                            return bad_request("Invalid perk page payload");
                        };
                        match st.update_perk_page(page_id, page) {
                            Some((updated, evt)) => json_ok(&updated, vec![evt]),
                            None => not_found("Perk page not found"),
                        }
                    }
                    "DELETE" => match st.delete_perk_page(page_id) {
                        Some(evt) => (204, "No Content", String::new(), vec![evt]),
                        None => not_found("Perk page not found"),
                    },
                    _ => not_found(path),
                };
            }

            not_found(path)
        }
    }
}

fn parse_phase_payload(body: &[u8]) -> Option<GameflowPhase> {
    if let Ok(phase) = serde_json::from_slice::<GameflowPhase>(body) {
        return Some(phase);
    }
    let val = serde_json::from_slice::<Value>(body).ok()?;
    let phase_val = val.get("phase")?;
    serde_json::from_value::<GameflowPhase>(phase_val.clone()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{ServerName, UnixTime};
    use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme};
    use std::sync::atomic::{AtomicUsize, Ordering as AtomOrdering};
    use unslop_proto::{parse_wamp_event, wamp_subscribe_frame, WampEventType};

    #[derive(Debug)]
    struct TestAcceptAnyCert;

    impl ServerCertVerifier for TestAcceptAnyCert {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![
                SignatureScheme::RSA_PKCS1_SHA256,
                SignatureScheme::ECDSA_NISTP256_SHA256,
                SignatureScheme::ECDSA_NISTP384_SHA384,
                SignatureScheme::ED25519,
                SignatureScheme::RSA_PSS_SHA256,
            ]
        }
    }

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_lockfile(name: &str) -> PathBuf {
        let idx = TEST_COUNTER.fetch_add(1, AtomOrdering::SeqCst);
        std::env::temp_dir().join(format!(
            "unslop-mock-test-{name}-{}-{idx}.lockfile",
            std::process::id()
        ))
    }

    fn client_tls_config() -> Arc<ClientConfig> {
        let cfg = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(TestAcceptAnyCert))
        .with_no_client_auth();
        Arc::new(cfg)
    }

    fn https_request(
        port: u16,
        auth_header: &str,
        method: &str,
        path: &str,
        body: &str,
    ) -> (u16, String) {
        let tcp = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
        let server_name = ServerName::try_from("127.0.0.1".to_string()).expect("server name");
        let conn = ClientConnection::new(client_tls_config(), server_name).expect("tls client");
        let mut tls = StreamOwned::new(conn, tcp);

        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth_header}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        tls.write_all(req.as_bytes()).expect("write req");
        tls.flush().expect("flush req");

        let mut resp = Vec::new();
        let _ = tls.read_to_end(&mut resp);
        let text = String::from_utf8_lossy(&resp).to_string();
        let (head, resp_body) = text.split_once("\r\n\r\n").expect("http response framing");
        let status_line = head.lines().next().expect("status line");
        let code: u16 = status_line
            .split_whitespace()
            .nth(1)
            .expect("status code")
            .parse()
            .expect("numeric status");
        (code, resp_body.to_string())
    }

    #[test]
    fn lockfile_created_and_parseable() {
        let path = temp_lockfile("lockfile");
        let server = MockLcuServer::start(MockLcuConfig {
            lockfile_path: path.clone(),
            port: 0,
            auto_login_delay_ms: 0,
            initial_phase: GameflowPhase::Lobby,
        })
        .expect("start mock server");

        let raw = std::fs::read_to_string(&path).expect("read lockfile");
        let parsed = LockfileInfo::parse(&raw).expect("parse lockfile");
        assert_eq!(&parsed, server.lockfile());
        assert_eq!(parsed.protocol, "https");
        assert!(parsed.port > 0);
        server.shutdown();
    }

    #[test]
    fn rejects_invalid_authorization_with_401() {
        let path = temp_lockfile("auth");
        let server = MockLcuServer::start(MockLcuConfig {
            lockfile_path: path,
            port: 0,
            auto_login_delay_ms: 0,
            initial_phase: GameflowPhase::Lobby,
        })
        .expect("start mock server");

        let (code, _) = https_request(
            server.lockfile().port,
            "Basic d3Jvbmc6dG9rZW4=",
            "GET",
            "/lol-gameflow/v1/gameflow-phase",
            "",
        );
        assert_eq!(code, 401);

        let (ok_code, ok_body) = https_request(
            server.lockfile().port,
            &server.lockfile().basic_auth_header(),
            "GET",
            "/lol-gameflow/v1/gameflow-phase",
            "",
        );
        assert_eq!(ok_code, 200);
        assert_eq!(ok_body, "\"Lobby\"");
        server.shutdown();
    }

    #[test]
    fn phase_transitions_and_ux_lifecycle() {
        let path = temp_lockfile("phases");
        let server = MockLcuServer::start(MockLcuConfig {
            lockfile_path: path,
            port: 0,
            auto_login_delay_ms: 0,
            initial_phase: GameflowPhase::Lobby,
        })
        .expect("start mock server");

        let port = server.lockfile().port;
        let auth = server.lockfile().basic_auth_header();

        let (code, body) = https_request(port, &auth, "POST", "/__mock/advance", "");
        assert_eq!(code, 200);
        assert_eq!(body, "\"Matchmaking\"");

        let (code, body) =
            https_request(port, &auth, "POST", "/__mock/set-phase", "\"ChampSelect\"");
        assert_eq!(code, 200);
        assert_eq!(body, "\"ChampSelect\"");

        let (code, cs_body) = https_request(port, &auth, "GET", "/lol-champ-select/v1/session", "");
        assert_eq!(code, 200);
        assert!(cs_body.contains("champ-select-mock-chat"));

        // UX lifecycle counters
        assert!(!server.ux_killed());
        let (code, _) = https_request(port, &auth, "POST", "/riotclient/kill-ux", "");
        assert_eq!(code, 200);
        assert!(server.ux_killed());
        assert_eq!(server.ux_kill_count(), 1);

        let (code, _) = https_request(port, &auth, "POST", "/riotclient/launch-ux", "");
        assert_eq!(code, 200);
        assert!(!server.ux_killed());
        assert_eq!(server.ux_launch_count(), 1);

        let (code, _) = https_request(port, &auth, "POST", "/process-control/v1/process/quit", "");
        assert_eq!(code, 200);
        assert!(server.quit_called());

        server.shutdown();
    }

    #[test]
    fn rune_page_crud() {
        let path = temp_lockfile("runes");
        let server = MockLcuServer::start(MockLcuConfig {
            lockfile_path: path,
            port: 0,
            auto_login_delay_ms: 0,
            initial_phase: GameflowPhase::Lobby,
        })
        .expect("start mock server");

        let port = server.lockfile().port;
        let auth = server.lockfile().basic_auth_header();

        let new_page = PerkPageDto {
            id: 0,
            name: "[Unslop]".to_string(),
            primary_style_id: 8100,
            sub_style_id: 8200,
            selected_perk_ids: vec![8112, 8143, 8138, 8135, 8226, 8210, 5008, 5008, 5001],
            is_editable: true,
            is_deletable: true,
            is_active: true,
            is_temporary: false,
            current: true,
        };
        let payload = serde_json::to_string(&new_page).expect("serialize");
        let (code, body) = https_request(port, &auth, "POST", "/lol-perks/v1/pages", &payload);
        assert_eq!(code, 200);
        let created: PerkPageDto = serde_json::from_str(&body).expect("deserialize");
        assert_eq!(created.name, "[Unslop]");
        assert!(created.id >= 100);

        let mut updated = created.clone();
        updated.name = "[Unslop] Updated".to_string();
        let upd_payload = serde_json::to_string(&updated).expect("serialize");
        let (code, body) = https_request(
            port,
            &auth,
            "PUT",
            &format!("/lol-perks/v1/pages/{}", created.id),
            &upd_payload,
        );
        assert_eq!(code, 200);
        let got: PerkPageDto = serde_json::from_str(&body).expect("deserialize");
        assert_eq!(got.name, "[Unslop] Updated");

        let (code, _) = https_request(
            port,
            &auth,
            "DELETE",
            &format!("/lol-perks/v1/pages/{}", created.id),
            "",
        );
        assert_eq!(code, 204);
        assert!(server.perk_pages().iter().all(|p| p.id != created.id));

        server.shutdown();
    }

    #[test]
    fn wamp_events_broadcast_over_same_tls_port() {
        let path = temp_lockfile("wamp");
        let server = MockLcuServer::start(MockLcuConfig {
            lockfile_path: path,
            port: 0,
            auto_login_delay_ms: 0,
            initial_phase: GameflowPhase::Lobby,
        })
        .expect("start mock server");

        let port = server.lockfile().port;
        let auth = server.lockfile().basic_auth_header();

        let tcp = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
        let server_name = ServerName::try_from("127.0.0.1".to_string()).expect("server name");
        let conn = ClientConnection::new(client_tls_config(), server_name).expect("tls client");
        let tls = StreamOwned::new(conn, tcp);

        let req = tungstenite::http::Request::builder()
            .uri(format!("wss://127.0.0.1:{port}/"))
            .header("Host", format!("127.0.0.1:{port}"))
            .header("Authorization", &auth)
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header(
                "Sec-WebSocket-Key",
                tungstenite::handshake::client::generate_key(),
            )
            .body(())
            .expect("ws request");

        let (mut ws, _resp) = tungstenite::client(req, tls).expect("ws handshake");
        ws.send(Message::Text(wamp_subscribe_frame().into()))
            .expect("subscribe");

        // Give server loop a brief moment to register the subscriber.
        thread::sleep(Duration::from_millis(80));

        server.set_phase(GameflowPhase::ReadyCheck);

        let msg = ws.read().expect("read wamp event");
        let text = msg.into_text().expect("text frame");
        let evt = parse_wamp_event(&text)
            .expect("parse wamp")
            .expect("some event");
        assert_eq!(evt.uri, "/lol-gameflow/v1/gameflow-phase");
        assert_eq!(evt.event_type, WampEventType::Update);
        assert_eq!(evt.data, Value::String("ReadyCheck".to_string()));

        let _ = ws.close(None);
        server.shutdown();
    }
}
