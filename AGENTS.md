# unslop-lcu — Workspace Rules

Ultra-lightweight native Rust League of Legends LCU client targeting a single standalone Windows `.exe` (`~15–22 MB RAM`, `0.0%` idle CPU, zero WebView2/Electron/AI bloat).

## 1. Zero-Bloat Tech Stack
- **UI:** `eframe` with the **`glow` (OpenGL 2D)** backend only.
- **Forbidden dependencies:** Strictly NO `tokio`, `reqwest`, `hyper`, `wgpu`, WebView2, Tauri, Electron, or `sysinfo`.
- **Networking & concurrency:** Standard OS threads + `ureq` (keep-alive REST) + `tungstenite` (WAMP WebSocket) + `rustls` (TLS) + `crossbeam-channel`.
- **Single-binary release:** Configure workspace release profile with `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, and `#![windows_subsystem = "windows"]` on Windows.

## 2. 100% Vanguard-Safe Discovery
- **Zero process inspection:** Strictly NO `OpenProcess`, memory reading, DLL injection, hooking, or command-line scraping of any Riot/League process.
- **Filesystem-only `lockfile` discovery:** Locate `lockfile` exclusively via filesystem I/O:
  1. Explicit CLI flag (`--lockfile <path>`) or saved user config path.
  2. `%PROGRAMDATA%\Riot Games\Metadata\league_of_legends.live\league_of_legends.live.product_settings.yaml`.
  3. `%PROGRAMDATA%\Riot Games\RiotClientInstalls.json`.
  4. Standard drive install roots (e.g. `C:\Riot Games\League of Legends\lockfile`).

## 3. RAM (~15–22 MB) & Idle CPU (0.0%) Budget
- **Reactive rendering only:** Never run a continuous repaint loop. Call `ctx.request_repaint()` exclusively on user input or incoming LCU `crossbeam-channel` events (with a 1 Hz countdown tick *only* while `ReadyCheck` or `ChampSelect` timers are active).
- **Micro-Atlas textures:** Pack `32x32` champion, rune, and summoner spell icons into a single `RGBA8` atlas (`512x512` or `512x1024`), cache on disk (`atlas.rgba` + `atlas.json`), and immediately `drop` CPU pixel buffers after `ctx.load_texture()`. Keep skin selection as a fast text-only list.
- **In-game sleep mode:** When `GameflowPhase == InProgress`, release GPU texture handles and sleep at `0 FPS` until phase transitions back out of game.

## 4. Process Isolation & UX Lifecycle Guard
- **Pre-`kill-ux` guard:** Never call `POST /riotclient/kill-ux` until `GET /lol-login/v1/session` reports `SUCCEEDED` and patcher state is idle.
- **Crash safety:** Register a `std::panic::set_hook` handler that fires a best-effort `POST /riotclient/launch-ux` so a crash never leaves an orphaned headless `LeagueClient.exe`.
- **Safe exit dialog:** Never auto-kill `LeagueClient.exe` when the user closes this app. Always present the 3-choice exit dialog:
  1. Open original UX and exit (`POST /riotclient/launch-ux`).
  2. Quit League completely (`POST /process-control/v1/process/quit`) — **disabled/locked** during `GameStart`, `InProgress`, and `Reconnect`.
  3. Leave UX closed in the background and exit only this UI.
