---
name: lcu-protocol-safety
description: >-
  Use this skill when implementing or modifying League Client Update (LCU)
  lockfile discovery, loopback TLS/REST requests, WAMP WebSocket event handling,
  rune page syncing, or kill-ux/launch-ux lifecycle guards.
---

# LCU Protocol & Vanguard Safety Runbook

Follow these procedures for all code interacting with `LeagueClient.exe` or `mock-lcu`.

## 1. Filesystem-Only Lockfile Discovery
Never inspect running processes (`OpenProcess`, `sysinfo`, command-line args). Read only from disk:
1. CLI override `--lockfile <path>` or user-configured path.
2. `%PROGRAMDATA%\Riot Games\Metadata\league_of_legends.live\league_of_legends.live.product_settings.yaml` (`product_install_full_path`).
3. `%PROGRAMDATA%\Riot Games\RiotClientInstalls.json`.
4. Fallback common install directories (`C:\Riot Games\League of Legends\lockfile`, etc.).

Parse the colon-delimited lockfile format:
```text
<process>:<pid>:<port>:<token>:<protocol>
```
Authenticate every REST and WebSocket request with HTTP Basic Auth (`riot:<token>`).

## 2. Loopback-Only Self-Signed TLS (`rustls`)
- Restrict TLS connections strictly to `127.0.0.1` or `localhost`.
- Use a custom `rustls` `ServerCertVerifier` scoped solely to the loopback LCU client instance; never disable TLS verification globally or reuse that verifier for Data Dragon HTTPS downloads (Data Dragon uses normal web PKI roots).
- Keep a dedicated OS thread with a persistent keep-alive `ureq` agent for non-blocking REST commands sent from the UI over `crossbeam-channel`.

## 3. WAMP 1.0 WebSocket Protocol (`tungstenite`)
- Connect to `wss://127.0.0.1:<port>/` with `Authorization: Basic base64("riot:<token>")`.
- Immediately subscribe to all LCU events:
  ```json
  [5, "OnJsonApiEvent"]
  ```
- Decode incoming event frames:
  ```json
  [8, "OnJsonApiEvent", {"uri": "/...", "eventType": "Create|Update|Delete", "data": ...}]
  ```
- Ignore non-array frames, empty keep-alives, and unhandled URIs cleanly without panicking.
- On socket disconnect, transition UI state to reconnecting and watch the lockfile again (never crash if the user closed the original UX window).

## 4. Dedicated Editable `[Unslop]` Rune Page Sync
Because accounts have a limited number of editable rune pages:
1. Query `GET /lol-perks/v1/pages` and find an existing editable page named `[Unslop]` (or the first `isEditable == true && isTemporary == false` page).
2. Update it via `PUT /lol-perks/v1/pages/{id}` with the selected `primaryStyleId`, `subStyleId`, and 9 `selectedPerkIds`.
3. If `PUT` returns 4xx/5xx or the page ID disappeared, fall back to `DELETE /lol-perks/v1/pages/{id}` (ignore 404) followed by `POST /lol-perks/v1/pages`.
4. Store unlimited user templates locally in `runes.toml`; on Champ Select Lock-in, automatically sync the champion's default template if assigned.

## 5. `kill-ux` / `launch-ux` Safety Guards
- **Precondition:** Only call `POST /riotclient/kill-ux` after `GET /lol-login/v1/session` returns `state == "SUCCEEDED"` and patching is idle.
- **Panic hook:** Install `std::panic::set_hook` to send a best-effort synchronous `POST /riotclient/launch-ux` using cached lockfile credentials.
- **Exit dialog:** Always prompt the user with:
  1. Open original UX & exit (`POST /riotclient/launch-ux`)
  2. Quit League completely (`POST /process-control/v1/process/quit`) — **disabled** during `GameStart`, `InProgress`, and `Reconnect`
  3. Leave UX closed in background & exit UI only

## Verification
- Run integration tests against `mock-lcu` covering lockfile parsing, WAMP subscription/event dispatch, rune `PUT` + fallback `DELETE`/`POST`, and `kill-ux` gating before login succeeds.
