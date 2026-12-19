---
name: windows-cross-verify
description: >-
  Use this skill when running end-to-end tests against mock-lcu on Linux,
  cross-compiling unslop-lcu for x86_64-pc-windows-gnu with static MinGW
  runtime linking, or auditing the final standalone Windows .exe imports and
  size.
---

# Linux Testing & Static Windows `.exe` Cross-Verification

Follow this runbook to test locally on CachyOS/Linux and produce a portable single-file `unslop-lcu.exe` that requires no external MinGW DLLs on Windows.

## 1. End-to-End Test with `mock-lcu` (Linux)
1. Build and run workspace unit + integration tests:
   ```bash
   cargo test --workspace
   ```
2. Launch `mock-lcu` to emit a temporary lockfile + local self-signed HTTPS/WSS server simulating:
   `None -> Lobby -> Matchmaking -> ReadyCheck -> ChampSelect -> InProgress -> PreEndOfGame -> EndOfGame`
3. Start `unslop-ui` pointing to the mock lockfile:
   ```bash
   cargo run -p unslop-ui -- --lockfile <path-to-mock-lockfile>
   ```
4. Verify: login-gated `kill-ux`, Auto-Accept toggle, 1ms Champ Select search + rune sync, `InProgress` sleep mode, Honor + EndOfGame scoreboard, and 3-choice exit dialog.

## 2. Standalone Release Build (`x86_64-pc-windows-gnu`)
Ensure Cargo uses static MinGW runtime linking so clean Windows installs do not fail with missing `libgcc_s_seh-1.dll` or `libwinpthread-1.dll`:
- In `.cargo/config.toml` under `[target.x86_64-pc-windows-gnu]`:
  ```toml
  linker = "x86_64-w64-mingw32-gcc"
  rustflags = [
    "-C", "link-arg=-static-libgcc",
    "-C", "link-arg=-Wl,-Bstatic",
    "-C", "link-arg=-lpthread",
    "-C", "link-arg=-Wl,-Bdynamic",
  ]
  ```
- In workspace `Cargo.toml` under `[profile.release]`:
  ```toml
  lto = "fat"
  codegen-units = 1
  strip = "symbols"
  opt-level = "z" # or 3 if prioritizing speed over minimal binary size
  ```
- Build the Windows binary:
  ```bash
  cargo build --release --target x86_64-pc-windows-gnu -p unslop-ui
  ```

## 3. Binary Size & DLL Import Audit
Inspect the generated `target/x86_64-pc-windows-gnu/release/unslop-lcu.exe` (or `unslop-ui.exe`):
```bash
ls -lh target/x86_64-pc-windows-gnu/release/*.exe
llvm-readobj --coff-imports target/x86_64-pc-windows-gnu/release/*.exe | grep "Name:"
```
*(Fallback if `llvm-readobj` is unavailable: `x86_64-w64-mingw32-objdump -p <exe> | grep "DLL Name:"`.)*

### Pass Criteria
- Only standard Windows system DLLs are imported (e.g., `KERNEL32.dll`, `USER32.dll`, `GDI32.dll`, `OPENGL32.dll`, `WS2_32.dll`, `ADVAPI32.dll`, `CRYPT32.dll`, `bcrypt.dll`, `msvcrt.dll`/`ucrtbase`).
- Zero imports of `libgcc_s_seh-1.dll`, `libwinpthread-1.dll`, `libstdc++-6.dll`, `WebView2Loader.dll`, or `d3d12.dll`.
