//! Background OS-thread workers for LCU WAMP WebSocket events and keep-alive
//! REST commands, plus crash-safety UX restore hook.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Fixed deterministic settle/debounce delay between automatic or chained LCU
/// API mutations so `LeagueClient.exe` is never hit with 0 ms request bursts.
pub const API_SETTLE_DELAY: Duration = Duration::from_millis(300);

use crossbeam_channel::{unbounded, Receiver, Sender};
use log::{debug, warn};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use tungstenite::Message;
use unslop_proto::{
    parse_wamp_event, wamp_subscribe_frame, ChampSelectSessionDto, ChatMessageDto,
    EndOfGameStatsDto, ExitAction, FriendDto, GameflowPhase, HonorBallotDto, LcuCommand, LcuEvent,
    LobbyDto, LockfileInfo, LoginSessionDto, PatcherStatusDto, PerkPageDto, ReadyCheckDto,
    RuneTemplate, SearchStateDto, UxState, WampEvent, WampEventType,
};

use crate::discovery::discover_lockfile;
use crate::safety::{build_rune_page_payload, select_rune_page_target, SafetyState};
use crate::tls::{build_loopback_agent, connect_loopback_ws, ensure_loopback_url};

/// Callback invoked whenever an `LcuEvent` is pushed to the UI channel so the
/// reactive `eframe` window wakes up immediately (0.0% idle CPU).
pub type WakeupCallback = Arc<dyn Fn() + Send + Sync>;

/// Install a panic hook that performs a best-effort synchronous
/// `POST /riotclient/launch-ux` if the app panics while connected to a live LCU
/// instance, preventing an orphaned headless `LeagueClient.exe`.
pub fn install_panic_ux_restore_hook(active_lockfile: Arc<RwLock<Option<LockfileInfo>>>) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(guard) = active_lockfile.read() {
            if let Some(lockfile) = guard.as_ref() {
                let url = format!("{}/riotclient/launch-ux", lockfile.base_https_url());
                if ensure_loopback_url(&url).is_ok() {
                    let agent = build_loopback_agent();
                    let _ = agent
                        .post(&url)
                        .header("Authorization", &lockfile.basic_auth_header())
                        .send_empty();
                }
            }
        }
        prev(info);
    }));
}

/// Handle to the two background LCU worker threads (WAMP WebSocket listener +
/// keep-alive REST command worker).
pub struct LcuHandle {
    cmd_tx: Sender<LcuCommand>,
    event_rx: Receiver<LcuEvent>,
    active_lockfile: Arc<RwLock<Option<LockfileInfo>>>,
    shutdown: Arc<AtomicBool>,
    _ws_thread: Option<JoinHandle<()>>,
    _rest_thread: Option<JoinHandle<()>>,
}

impl LcuHandle {
    /// Start both background OS threads immediately.
    pub fn start(initial_lockfile: Option<PathBuf>, wakeup: WakeupCallback) -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<LcuCommand>();
        let (event_tx, event_rx) = unbounded::<LcuEvent>();

        let active_lockfile = Arc::new(RwLock::new(None));
        let lockfile_override = Arc::new(RwLock::new(initial_lockfile));
        let safety = Arc::new(Mutex::new(SafetyState::default()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let force_reconnect = Arc::new(AtomicBool::new(false));

        let ws_ctx = WorkerCtx {
            active_lockfile: Arc::clone(&active_lockfile),
            lockfile_override: Arc::clone(&lockfile_override),
            safety: Arc::clone(&safety),
            shutdown: Arc::clone(&shutdown),
            force_reconnect: Arc::clone(&force_reconnect),
            event_tx: event_tx.clone(),
            wakeup: Arc::clone(&wakeup),
            internal_cmd_tx: cmd_tx.clone(),
        };

        let rest_ctx = WorkerCtx {
            active_lockfile: Arc::clone(&active_lockfile),
            lockfile_override,
            safety,
            shutdown: Arc::clone(&shutdown),
            force_reconnect,
            event_tx,
            wakeup,
            internal_cmd_tx: cmd_tx.clone(),
        };

        let ws_thread = thread::Builder::new()
            .name("lcu-ws-listener".to_string())
            .spawn(move || run_ws_listener(ws_ctx))
            .expect("failed to spawn lcu-ws-listener thread");

        let rest_thread = thread::Builder::new()
            .name("lcu-rest-worker".to_string())
            .spawn(move || run_rest_worker(rest_ctx, cmd_rx))
            .expect("failed to spawn lcu-rest-worker thread");

        Self {
            cmd_tx,
            event_rx,
            active_lockfile,
            shutdown,
            _ws_thread: Some(ws_thread),
            _rest_thread: Some(rest_thread),
        }
    }

    /// Queue a command for asynchronous execution on the keep-alive REST thread.
    pub fn send(&self, cmd: LcuCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Cloneable sender handle for wiring into UI state.
    pub fn command_sender(&self) -> Sender<LcuCommand> {
        self.cmd_tx.clone()
    }

    /// Receiver for incoming `LcuEvent`s pushed to the UI thread.
    pub fn events(&self) -> &Receiver<LcuEvent> {
        &self.event_rx
    }

    /// Shared handle to the currently active `LockfileInfo` (used by panic hook).
    pub fn active_lockfile(&self) -> Arc<RwLock<Option<LockfileInfo>>> {
        Arc::clone(&self.active_lockfile)
    }
}

impl Drop for LcuHandle {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(LcuCommand::Shutdown);
    }
}

#[derive(Clone)]
struct WorkerCtx {
    active_lockfile: Arc<RwLock<Option<LockfileInfo>>>,
    lockfile_override: Arc<RwLock<Option<PathBuf>>>,
    safety: Arc<Mutex<SafetyState>>,
    shutdown: Arc<AtomicBool>,
    force_reconnect: Arc<AtomicBool>,
    event_tx: Sender<LcuEvent>,
    wakeup: WakeupCallback,
    internal_cmd_tx: Sender<LcuCommand>,
}

impl WorkerCtx {
    fn emit(&self, event: LcuEvent) {
        if self.event_tx.send(event).is_ok() {
            (self.wakeup)();
        }
    }

    fn emit_toast(&self, is_error: bool, message: impl Into<String>) {
        self.emit(LcuEvent::Toast {
            is_error,
            message: message.into(),
        });
    }

    fn current_lockfile(&self) -> Option<LockfileInfo> {
        self.active_lockfile.read().ok().and_then(|g| g.clone())
    }

    fn set_active_lockfile(&self, info: Option<LockfileInfo>) {
        if let Ok(mut g) = self.active_lockfile.write() {
            *g = info;
        }
    }

    fn current_override(&self) -> Option<PathBuf> {
        self.lockfile_override.read().ok().and_then(|g| g.clone())
    }

    fn sleep_interruptible(&self, total: Duration) {
        let step = Duration::from_millis(50);
        let mut elapsed = Duration::ZERO;
        while elapsed < total {
            if self.shutdown.load(Ordering::Relaxed) || self.force_reconnect.load(Ordering::Relaxed)
            {
                return;
            }
            let remaining = total.saturating_sub(elapsed);
            let s = remaining.min(step);
            thread::sleep(s);
            elapsed += s;
        }
    }
}

// ---------------------------------------------------------------------------
// Thread 1: Lockfile watcher + WAMP WebSocket listener
// ---------------------------------------------------------------------------

fn run_ws_listener(ctx: WorkerCtx) {
    let mut last_disconnected_msg: Option<String> = None;

    while !ctx.shutdown.load(Ordering::Relaxed) {
        ctx.force_reconnect.store(false, Ordering::Relaxed);

        let override_path = ctx.current_override();
        let Some((path, lockfile)) = discover_lockfile(override_path.as_deref()) else {
            ctx.set_active_lockfile(None);
            let msg = "Lockfile bulunamadı — League Client bekleniyor...".to_string();
            if last_disconnected_msg.as_deref() != Some(&msg) {
                ctx.emit(LcuEvent::Disconnected(msg.clone()));
                last_disconnected_msg = Some(msg);
            }
            ctx.sleep_interruptible(Duration::from_millis(750));
            continue;
        };

        debug!("discovered LCU lockfile at {}", path.display());

        let (mut socket, _resp) = match connect_loopback_ws(&lockfile) {
            Ok(pair) => pair,
            Err(err) => {
                ctx.set_active_lockfile(None);
                let msg = format!("LCU bağlantısı kurulamadı: {err}");
                if last_disconnected_msg.as_deref() != Some(&msg) {
                    ctx.emit(LcuEvent::Disconnected(msg.clone()));
                    last_disconnected_msg = Some(msg);
                }
                ctx.sleep_interruptible(Duration::from_millis(1000));
                continue;
            }
        };

        if let Ok(mut s) = ctx.safety.lock() {
            s.reset_connection_state();
        }
        ctx.set_active_lockfile(Some(lockfile.clone()));
        last_disconnected_msg = None;
        ctx.emit(LcuEvent::Connected(lockfile.clone()));

        if let Err(err) = socket.send(Message::Text(wamp_subscribe_frame().into())) {
            warn!("failed to send WAMP subscribe frame: {err}");
            ctx.set_active_lockfile(None);
            ctx.emit(LcuEvent::Disconnected(format!(
                "WAMP abonelik hatası: {err}"
            )));
            ctx.sleep_interruptible(Duration::from_millis(500));
            continue;
        }

        // Populate initial snapshots on the keep-alive REST thread.
        let _ = ctx.internal_cmd_tx.send(LcuCommand::RefreshAll);

        loop {
            if ctx.shutdown.load(Ordering::Relaxed) || ctx.force_reconnect.load(Ordering::Relaxed) {
                let _ = socket.close(None);
                break;
            }

            match socket.read() {
                Ok(Message::Text(text)) => {
                    match parse_wamp_event(text.as_str()) {
                        Ok(Some(event)) => handle_wamp_event(&ctx, event),
                        Ok(None) => {}
                        Err(err) => debug!("ignoring malformed WAMP frame: {err}"),
                    }
                }
                Ok(Message::Ping(payload)) => {
                    let _ = socket.send(Message::Pong(payload));
                }
                Ok(Message::Close(_)) => {
                    break;
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(ref io_err))
                    if matches!(io_err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    continue;
                }
                Err(err) => {
                    debug!("WAMP socket error: {err}");
                    break;
                }
            }
        }

        ctx.set_active_lockfile(None);
        if !ctx.shutdown.load(Ordering::Relaxed) {
            let msg = "LCU bağlantısı koptu — yeniden bağlanılıyor...".to_string();
            ctx.emit(LcuEvent::Disconnected(msg.clone()));
            last_disconnected_msg = Some(msg);
            ctx.sleep_interruptible(Duration::from_millis(600));
        }
    }
}

fn handle_wamp_event(ctx: &WorkerCtx, event: WampEvent) {
    let uri = event.uri.as_str();
    let is_delete = event.event_type == WampEventType::Delete;

    match uri {
        "/lol-login/v1/session" => {
            if let Ok(dto) = serde_json::from_value::<LoginSessionDto>(event.data) {
                let trigger_auto_kill = if let Ok(mut s) = ctx.safety.lock() {
                    s.login = dto.clone();
                    s.should_auto_kill_ux()
                } else {
                    false
                };
                ctx.emit(LcuEvent::LoginSession(dto));
                if trigger_auto_kill {
                    let _ = ctx.internal_cmd_tx.send(LcuCommand::KillUx);
                }
            }
        }
        "/lol-patcher/v1/status" | "/patcher/v1/products/league_of_legends/state" => {
            if let Some(dto) = parse_patcher_value(&event.data) {
                let trigger_auto_kill = if let Ok(mut s) = ctx.safety.lock() {
                    s.patcher = dto.clone();
                    s.should_auto_kill_ux()
                } else {
                    false
                };
                ctx.emit(LcuEvent::PatcherStatus(dto));
                if trigger_auto_kill {
                    let _ = ctx.internal_cmd_tx.send(LcuCommand::KillUx);
                }
            }
        }
        "/lol-gameflow/v1/gameflow-phase" => {
            if let Ok(phase) = serde_json::from_value::<GameflowPhase>(event.data) {
                if let Ok(mut s) = ctx.safety.lock() {
                    s.gameflow = phase;
                }
                ctx.emit(LcuEvent::GameflowPhase(phase));
            }
        }
        "/lol-lobby/v2/lobby" => {
            if is_delete || event.data.is_null() {
                ctx.emit(LcuEvent::Lobby(None));
            } else if let Ok(dto) = serde_json::from_value::<LobbyDto>(event.data) {
                ctx.emit(LcuEvent::Lobby(Some(dto)));
            }
        }
        "/lol-lobby/v2/lobby/matchmaking/search-state" => {
            if is_delete || event.data.is_null() {
                ctx.emit(LcuEvent::SearchState(None));
            } else if let Ok(dto) = serde_json::from_value::<SearchStateDto>(event.data) {
                ctx.emit(LcuEvent::SearchState(Some(dto)));
            }
        }
        "/lol-chat/v1/friends" => {
            if let Ok(friends) = serde_json::from_value::<Vec<FriendDto>>(event.data) {
                ctx.emit(LcuEvent::Friends(friends));
            }
        }
        "/lol-matchmaking/v1/ready-check" => {
            if is_delete || event.data.is_null() {
                if let Ok(mut s) = ctx.safety.lock() {
                    s.ready_check_accept_sent = false;
                }
                ctx.emit(LcuEvent::ReadyCheck(None));
            } else if let Ok(dto) = serde_json::from_value::<ReadyCheckDto>(event.data) {
                let should_accept = if let Ok(mut s) = ctx.safety.lock() {
                    s.evaluate_auto_accept(&dto)
                } else {
                    false
                };
                ctx.emit(LcuEvent::ReadyCheck(Some(dto)));
                if should_accept {
                    let _ = ctx.internal_cmd_tx.send(LcuCommand::AcceptReadyCheck);
                }
            }
        }
        "/lol-champ-select/v1/session" => {
            if is_delete || event.data.is_null() {
                ctx.emit(LcuEvent::ChampSelect(None));
            } else if let Ok(dto) = serde_json::from_value::<ChampSelectSessionDto>(event.data) {
                ctx.emit(LcuEvent::ChampSelect(Some(dto)));
            }
        }
        "/lol-perks/v1/pages" => {
            if let Ok(pages) = serde_json::from_value::<Vec<PerkPageDto>>(event.data) {
                ctx.emit(LcuEvent::PerkPages(pages));
            }
        }
        "/lol-honor-v2/v1/ballot" => {
            if is_delete || event.data.is_null() {
                ctx.emit(LcuEvent::HonorBallot(None));
            } else if let Ok(dto) = serde_json::from_value::<HonorBallotDto>(event.data) {
                ctx.emit(LcuEvent::HonorBallot(Some(dto)));
            }
        }
        "/lol-end-of-game/v1/eog-stats-block" => {
            if is_delete || event.data.is_null() {
                ctx.emit(LcuEvent::EndOfGame(None));
            } else if let Ok(dto) = serde_json::from_value::<EndOfGameStatsDto>(event.data) {
                ctx.emit(LcuEvent::EndOfGame(Some(dto)));
            }
        }
        u if u.starts_with("/lol-chat/v1/conversations/") && u.ends_with("/messages") => {
            if !is_delete {
                if event.data.is_array() {
                    if let Ok(msgs) = serde_json::from_value::<Vec<ChatMessageDto>>(event.data) {
                        ctx.emit(LcuEvent::ChatHistory(msgs));
                    }
                } else if let Ok(msg) = serde_json::from_value::<ChatMessageDto>(event.data) {
                    ctx.emit(LcuEvent::ChatMessage(msg));
                }
            }
        }
        u if u.starts_with("/lol-chat/v1/conversations/") && u.contains("/messages/") => {
            if !is_delete {
                if let Ok(msg) = serde_json::from_value::<ChatMessageDto>(event.data) {
                    ctx.emit(LcuEvent::ChatMessage(msg));
                }
            }
        }
        _ => {}
    }
}

fn parse_patcher_value(val: &Value) -> Option<PatcherStatusDto> {
    if let Ok(dto) = serde_json::from_value::<PatcherStatusDto>(val.clone()) {
        return Some(dto);
    }
    // Fallback for Riot's `/patcher/v1/products/league_of_legends/state` shape.
    let action = val.get("action").and_then(Value::as_str)?;
    let is_idle = action.eq_ignore_ascii_case("Idle");
    Some(PatcherStatusDto {
        is_up_to_date: is_idle,
        is_stopped: is_idle,
        is_update_available: !is_idle,
        ..Default::default()
    })
}

// ---------------------------------------------------------------------------
// Thread 2: Keep-alive REST command worker
// ---------------------------------------------------------------------------

struct RestClient {
    agent: ureq::Agent,
    last_mutation_at: Option<Instant>,
}

impl RestClient {
    fn new() -> Self {
        Self {
            agent: build_loopback_agent(),
            last_mutation_at: None,
        }
    }

    fn record_mutation(&mut self) {
        self.last_mutation_at = Some(Instant::now());
    }

    fn pace_followup(&mut self, ctx: &WorkerCtx) {
        if let Some(last) = self.last_mutation_at {
            let elapsed = last.elapsed();
            if elapsed < API_SETTLE_DELAY {
                ctx.sleep_interruptible(API_SETTLE_DELAY - elapsed);
            }
        }
        self.last_mutation_at = Some(Instant::now());
    }

    fn settle_delay(&mut self, ctx: &WorkerCtx) {
        ctx.sleep_interruptible(API_SETTLE_DELAY);
        self.last_mutation_at = Some(Instant::now());
    }

    fn url(&self, lockfile: &LockfileInfo, path: &str) -> Result<String, String> {
        let full = format!("{}{}", lockfile.base_https_url(), path);
        ensure_loopback_url(&full).map_err(|e| e.to_string())?;
        Ok(full)
    }

    fn get_json<T: DeserializeOwned>(&self, lockfile: &LockfileInfo, path: &str) -> Result<Option<T>, String> {
        let url = self.url(lockfile, path)?;
        let mut resp = self
            .agent
            .get(&url)
            .header("Authorization", &lockfile.basic_auth_header())
            .call()
            .map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        if status == 404 || status == 204 {
            return Ok(None);
        }
        if status >= 400 {
            return Err(format!("GET {path} -> HTTP {status}"));
        }
        let body = resp.body_mut().read_json::<T>().map_err(|e| e.to_string())?;
        Ok(Some(body))
    }

    fn get_raw_json(&self, lockfile: &LockfileInfo, path: &str) -> Result<Option<Value>, String> {
        self.get_json::<Value>(lockfile, path)
    }

    fn post_empty(&self, lockfile: &LockfileInfo, path: &str) -> Result<u16, String> {
        let url = self.url(lockfile, path)?;
        let resp = self
            .agent
            .post(&url)
            .header("Authorization", &lockfile.basic_auth_header())
            .send_empty()
            .map_err(|e| e.to_string())?;
        Ok(resp.status().as_u16())
    }

    fn post_json<B: Serialize>(
        &self,
        lockfile: &LockfileInfo,
        path: &str,
        body: &B,
    ) -> Result<u16, String> {
        let url = self.url(lockfile, path)?;
        let resp = self
            .agent
            .post(&url)
            .header("Authorization", &lockfile.basic_auth_header())
            .send_json(body)
            .map_err(|e| e.to_string())?;
        Ok(resp.status().as_u16())
    }

    fn put_json<B: Serialize>(
        &self,
        lockfile: &LockfileInfo,
        path: &str,
        body: &B,
    ) -> Result<u16, String> {
        let url = self.url(lockfile, path)?;
        let resp = self
            .agent
            .put(&url)
            .header("Authorization", &lockfile.basic_auth_header())
            .send_json(body)
            .map_err(|e| e.to_string())?;
        Ok(resp.status().as_u16())
    }

    fn patch_json<B: Serialize>(
        &self,
        lockfile: &LockfileInfo,
        path: &str,
        body: &B,
    ) -> Result<u16, String> {
        let url = self.url(lockfile, path)?;
        let resp = self
            .agent
            .patch(&url)
            .header("Authorization", &lockfile.basic_auth_header())
            .send_json(body)
            .map_err(|e| e.to_string())?;
        Ok(resp.status().as_u16())
    }

    fn delete(&self, lockfile: &LockfileInfo, path: &str) -> Result<u16, String> {
        let url = self.url(lockfile, path)?;
        let resp = self
            .agent
            .delete(&url)
            .header("Authorization", &lockfile.basic_auth_header())
            .call()
            .map_err(|e| e.to_string())?;
        Ok(resp.status().as_u16())
    }
}

fn run_rest_worker(ctx: WorkerCtx, cmd_rx: Receiver<LcuCommand>) {
    let mut client = RestClient::new();

    while let Ok(cmd) = cmd_rx.recv() {
        if matches!(cmd, LcuCommand::Shutdown) {
            ctx.shutdown.store(true, Ordering::SeqCst);
            break;
        }
        handle_command(&ctx, &mut client, cmd);
    }
}

fn handle_command(ctx: &WorkerCtx, client: &mut RestClient, cmd: LcuCommand) {
    // Commands that do not require an active connection.
    match cmd {
        LcuCommand::SetLockfilePath(path) => {
            if let Ok(mut g) = ctx.lockfile_override.write() {
                *g = path;
            }
            ctx.force_reconnect.store(true, Ordering::SeqCst);
            return;
        }
        LcuCommand::SetAutoKillUx(enabled) => {
            let trigger_now = if let Ok(mut s) = ctx.safety.lock() {
                s.auto_kill_ux = enabled;
                if enabled {
                    s.auto_kill_attempted = false;
                }
                s.should_auto_kill_ux()
            } else {
                false
            };
            if trigger_now {
                if let Some(lockfile) = ctx.current_lockfile() {
                    execute_kill_ux(ctx, client, &lockfile);
                }
            }
            return;
        }
        LcuCommand::SetAutoAccept(enabled) => {
            if let Ok(mut s) = ctx.safety.lock() {
                s.auto_accept = enabled;
            }
            return;
        }
        LcuCommand::SkipHonor => {
            ctx.emit(LcuEvent::HonorBallot(None));
            return;
        }
        LcuCommand::ExecuteExit(action) => {
            handle_exit(ctx, client, action);
            return;
        }
        LcuCommand::Shutdown => return,
        _ => {}
    }

    let Some(lockfile) = ctx.current_lockfile() else {
        ctx.emit_toast(true, "LCU bağlı değil.");
        return;
    };

    match cmd {
        LcuCommand::RefreshAll => refresh_all(ctx, client, &lockfile),
        LcuCommand::KillUx => execute_kill_ux(ctx, client, &lockfile),
        LcuCommand::LaunchUx => {
            match client.post_empty(&lockfile, "/riotclient/launch-ux") {
                Ok(status) if status < 400 => {
                    if let Ok(mut s) = ctx.safety.lock() {
                        s.ux_state = UxState::Running;
                        // Keep UX open until user explicitly clicks KillUx or re-toggles AutoKillUx.
                        s.auto_kill_attempted = true;
                    }
                    ctx.emit(LcuEvent::UxState(UxState::Running));
                    ctx.emit_toast(false, "Orijinal Riot UX yeniden başlatıldı.");
                }
                Ok(status) => ctx.emit_toast(true, format!("launch-ux hatası: HTTP {status}")),
                Err(e) => ctx.emit_toast(true, format!("launch-ux hatası: {e}")),
            }
        }
        LcuCommand::CreateLobby(queue_id) => {
            let body = json!({ "queueId": queue_id.as_i32() });
            check_status(
                ctx,
                client.post_json(&lockfile, "/lol-lobby/v2/lobby", &body),
                "Lobi oluşturma",
            );
        }
        LcuCommand::SetPositionPreferences { first, second } => {
            let body = json!({
                "firstPreference": first,
                "secondPreference": second,
            });
            check_status(
                ctx,
                client.put_json(
                    &lockfile,
                    "/lol-lobby/v2/lobby/members/localMember/position-preferences",
                    &body,
                ),
                "Rol tercihi",
            );
        }
        LcuCommand::InviteFriend(summoner_id) => {
            let body = json!([{ "toSummonerId": summoner_id }]);
            check_status(
                ctx,
                client.post_json(&lockfile, "/lol-lobby/v2/lobby/invitations", &body),
                "Arkadaş daveti",
            );
        }
        LcuCommand::StartSearch => {
            check_status(
                ctx,
                client.post_empty(&lockfile, "/lol-lobby/v2/lobby/matchmaking/search"),
                "Sıra başlatma",
            );
        }
        LcuCommand::CancelSearch => {
            check_status(
                ctx,
                client.delete(&lockfile, "/lol-lobby/v2/lobby/matchmaking/search"),
                "Sıra iptali",
            );
        }
        LcuCommand::AcceptReadyCheck => {
            let auto_enabled = ctx.safety.lock().map(|s| s.auto_accept).unwrap_or(false);
            if auto_enabled {
                client.settle_delay(ctx);
            }
            check_status(
                ctx,
                client.post_empty(&lockfile, "/lol-matchmaking/v1/ready-check/accept"),
                "Maç kabulü",
            );
            client.record_mutation();
        }
        LcuCommand::DeclineReadyCheck => {
            check_status(
                ctx,
                client.post_empty(&lockfile, "/lol-matchmaking/v1/ready-check/decline"),
                "Maç reddi",
            );
        }
        LcuCommand::ChampSelectAction {
            action_id,
            champion_id,
            completed,
        } => {
            let path = format!("/lol-champ-select/v1/session/actions/{action_id}");
            let body = json!({
                "championId": champion_id,
                "completed": completed,
            });
            check_status(
                ctx,
                client.patch_json(&lockfile, &path, &body),
                "Şampiyon seçimi",
            );
            client.record_mutation();
        }
        LcuCommand::UpdateMySelection(dto) => {
            client.pace_followup(ctx);
            check_status(
                ctx,
                client.patch_json(&lockfile, "/lol-champ-select/v1/session/my-selection", &dto),
                "Büyü/Kostüm güncelleme",
            );
        }
        LcuCommand::BenchSwap(champion_id) => {
            let path = format!("/lol-champ-select/v1/session/bench/swap/{champion_id}");
            check_status(ctx, client.post_empty(&lockfile, &path), "ARAM takas");
        }
        LcuCommand::RequestTrade(trade_id) => {
            let path = format!("/lol-champ-select/v1/session/trades/{trade_id}/request");
            check_status(ctx, client.post_empty(&lockfile, &path), "Takas isteği");
        }
        LcuCommand::SendChatMessage {
            conversation_id,
            body,
        } => {
            let path = format!("/lol-chat/v1/conversations/{conversation_id}/messages");
            let payload = json!({ "body": body, "type": "chat" });
            check_status(ctx, client.post_json(&lockfile, &path, &payload), "Sohbet");
        }
        LcuCommand::PushRuneTemplate(template) => push_rune_template(ctx, client, &lockfile, &template),
        LcuCommand::SubmitHonor(dto) => {
            check_status(
                ctx,
                client.post_json(&lockfile, "/lol-honor-v2/v1/honor-player", &dto),
                "Takdir gönderme",
            );
        }
        LcuCommand::PlayAgain => {
            check_status(
                ctx,
                client.post_empty(&lockfile, "/lol-lobby/v2/play-again"),
                "Tekrar oyna",
            );
        }
        LcuCommand::MockAdvancePhase => {
            check_status(
                ctx,
                client.post_empty(&lockfile, "/__mock/advance"),
                "Mock advance",
            );
        }
        LcuCommand::SetLockfilePath(_)
        | LcuCommand::SetAutoKillUx(_)
        | LcuCommand::SetAutoAccept(_)
        | LcuCommand::SkipHonor
        | LcuCommand::ExecuteExit(_)
        | LcuCommand::Shutdown => unreachable!(),
    }
}

fn check_status(ctx: &WorkerCtx, result: Result<u16, String>, label: &str) {
    match result {
        Ok(status) if status < 400 => {}
        Ok(status) => ctx.emit_toast(true, format!("{label} başarısız: HTTP {status}")),
        Err(err) => ctx.emit_toast(true, format!("{label} hatası: {err}")),
    }
}

fn execute_kill_ux(ctx: &WorkerCtx, client: &mut RestClient, lockfile: &LockfileInfo) {
    let check = ctx
        .safety
        .lock()
        .map(|s| s.can_kill_ux())
        .unwrap_or(Err("Güvenlik durumu kilitlenemedi."));

    if let Err(reason) = check {
        ctx.emit_toast(true, reason);
        return;
    }

    if let Ok(mut s) = ctx.safety.lock() {
        s.auto_kill_attempted = true;
    }

    client.settle_delay(ctx);

    match client.post_empty(lockfile, "/riotclient/kill-ux") {
        Ok(status) if status < 400 => {
            if let Ok(mut s) = ctx.safety.lock() {
                s.ux_state = UxState::Killed;
            }
            ctx.emit(LcuEvent::UxState(UxState::Killed));
            ctx.emit_toast(false, "Riot Chromium UX kapatıldı (Headless mod aktif).");
        }
        Ok(status) => ctx.emit_toast(true, format!("kill-ux başarısız: HTTP {status}")),
        Err(err) => ctx.emit_toast(true, format!("kill-ux hatası: {err}")),
    }
}

fn handle_exit(ctx: &WorkerCtx, client: &RestClient, action: ExitAction) {
    match action {
        ExitAction::RestoreUxAndExit => {
            if let Some(lockfile) = ctx.current_lockfile() {
                let _ = client.post_empty(&lockfile, "/riotclient/launch-ux");
                ctx.emit(LcuEvent::UxState(UxState::Running));
            }
            ctx.emit(LcuEvent::ExitCompleted(action));
        }
        ExitAction::QuitLeagueCompletely => {
            let check = ctx
                .safety
                .lock()
                .map(|s| s.can_quit_league())
                .unwrap_or(Err("Güvenlik durumu kilitlenemedi."));
            if let Err(reason) = check {
                ctx.emit_toast(true, reason);
                return;
            }
            if let Some(lockfile) = ctx.current_lockfile() {
                match client.post_empty(&lockfile, "/process-control/v1/process/quit") {
                    Ok(status) if status < 400 => {
                        ctx.emit(LcuEvent::ExitCompleted(action));
                    }
                    Ok(status) => {
                        ctx.emit_toast(true, format!("LeagueClient kapatılamadı: HTTP {status}"));
                    }
                    Err(err) => {
                        ctx.emit_toast(true, format!("LeagueClient kapatılamadı: {err}"));
                    }
                }
            } else {
                ctx.emit(LcuEvent::ExitCompleted(action));
            }
        }
        ExitAction::LeaveHeadlessAndExit => {
            ctx.emit(LcuEvent::ExitCompleted(action));
        }
    }
}

fn refresh_all(ctx: &WorkerCtx, client: &mut RestClient, lockfile: &LockfileInfo) {
    if let Ok(Some(login)) = client.get_json::<LoginSessionDto>(lockfile, "/lol-login/v1/session") {
        if let Ok(mut s) = ctx.safety.lock() {
            s.login = login.clone();
        }
        ctx.emit(LcuEvent::LoginSession(login));
    }

    let patcher_opt = client
        .get_raw_json(lockfile, "/lol-patcher/v1/status")
        .ok()
        .flatten()
        .and_then(|v| parse_patcher_value(&v))
        .or_else(|| {
            client
                .get_raw_json(lockfile, "/patcher/v1/products/league_of_legends/state")
                .ok()
                .flatten()
                .and_then(|v| parse_patcher_value(&v))
        });

    if let Some(patcher) = patcher_opt {
        if let Ok(mut s) = ctx.safety.lock() {
            s.patcher = patcher.clone();
        }
        ctx.emit(LcuEvent::PatcherStatus(patcher));
    }

    if let Ok(Some(phase)) =
        client.get_json::<GameflowPhase>(lockfile, "/lol-gameflow/v1/gameflow-phase")
    {
        if let Ok(mut s) = ctx.safety.lock() {
            s.gameflow = phase;
        }
        ctx.emit(LcuEvent::GameflowPhase(phase));
    }

    if let Ok(lobby) = client.get_json::<LobbyDto>(lockfile, "/lol-lobby/v2/lobby") {
        ctx.emit(LcuEvent::Lobby(lobby));
    }
    if let Ok(search) =
        client.get_json::<SearchStateDto>(lockfile, "/lol-lobby/v2/lobby/matchmaking/search-state")
    {
        ctx.emit(LcuEvent::SearchState(search));
    }
    if let Ok(Some(friends)) = client.get_json::<Vec<FriendDto>>(lockfile, "/lol-chat/v1/friends") {
        ctx.emit(LcuEvent::Friends(friends));
    }
    if let Ok(Some(pages)) = client.get_json::<Vec<PerkPageDto>>(lockfile, "/lol-perks/v1/pages") {
        ctx.emit(LcuEvent::PerkPages(pages));
    }
    if let Ok(rc) = client.get_json::<ReadyCheckDto>(lockfile, "/lol-matchmaking/v1/ready-check") {
        ctx.emit(LcuEvent::ReadyCheck(rc));
    }
    if let Ok(cs) =
        client.get_json::<ChampSelectSessionDto>(lockfile, "/lol-champ-select/v1/session")
    {
        ctx.emit(LcuEvent::ChampSelect(cs));
    }
    if let Ok(ballot) = client.get_json::<HonorBallotDto>(lockfile, "/lol-honor-v2/v1/ballot") {
        ctx.emit(LcuEvent::HonorBallot(ballot));
    }
    if let Ok(eog) =
        client.get_json::<EndOfGameStatsDto>(lockfile, "/lol-end-of-game/v1/eog-stats-block")
    {
        ctx.emit(LcuEvent::EndOfGame(eog));
    }

    let should_auto_kill = ctx
        .safety
        .lock()
        .map(|s| s.should_auto_kill_ux())
        .unwrap_or(false);
    if should_auto_kill {
        execute_kill_ux(ctx, client, lockfile);
    }
}

/// Sync a local rune template into the single editable `[Unslop]` LCU page:
/// 1. Query `GET /lol-perks/v1/pages` and locate `[Unslop]` (or first editable non-temporary page).
/// 2. Attempt `PUT /lol-perks/v1/pages/{id}`.
/// 3. If `PUT` returns 4xx/5xx or fails, fall back to `DELETE /lol-perks/v1/pages/{id}`
///    (ignoring 404) followed by `POST /lol-perks/v1/pages`.
/// 4. If no editable page existed, directly `POST /lol-perks/v1/pages`.
fn push_rune_template(
    ctx: &WorkerCtx,
    client: &mut RestClient,
    lockfile: &LockfileInfo,
    template: &RuneTemplate,
) {
    client.pace_followup(ctx);
    let pages = match client.get_json::<Vec<PerkPageDto>>(lockfile, "/lol-perks/v1/pages") {
        Ok(Some(list)) => list,
        Ok(None) => Vec::new(),
        Err(err) => {
            ctx.emit_toast(true, format!("Rün sayfaları okunamadı: {err}"));
            return;
        }
    };

    let payload = build_rune_page_payload(template);
    let target_id = select_rune_page_target(&pages);

    let synced_ok = if let Some(id) = target_id {
        let put_path = format!("/lol-perks/v1/pages/{id}");
        match client.put_json(lockfile, &put_path, &payload) {
            Ok(status) if status < 400 => true,
            _ => {
                // Fallback: DELETE (ignore 404) then POST.
                let _ = client.delete(lockfile, &put_path);
                matches!(client.post_json(lockfile, "/lol-perks/v1/pages", &payload), Ok(s) if s < 400)
            }
        }
    } else {
        matches!(client.post_json(lockfile, "/lol-perks/v1/pages", &payload), Ok(s) if s < 400)
    };

    if synced_ok {
        ctx.emit_toast(false, format!("Rün sayfası eşitlendi: {}", template.name));
    } else {
        ctx.emit_toast(true, format!("Rün sayfası eşitlenemedi: {}", template.name));
    }

    if let Ok(Some(updated)) = client.get_json::<Vec<PerkPageDto>>(lockfile, "/lol-perks/v1/pages")
    {
        ctx.emit(LcuEvent::PerkPages(updated));
    }
}
