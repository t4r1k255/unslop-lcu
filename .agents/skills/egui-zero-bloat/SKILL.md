---
name: egui-zero-bloat
description: >-
  Use this skill when building or optimizing the eframe/egui (glow) user
  interface, implementing reactive repaint wakeups, packing the 32x32 Data
  Dragon Micro-Atlas texture, writing fast champion filtering, or adding
  in-game sleep and memory eviction.
---

# `egui` Zero-Bloat UI & Memory Discipline

Use these patterns to keep `unslop-lcu` within `~15–22 MB RAM` and `0.0%` idle CPU.

## 1. Event-Driven Reactive Repainting
- Never call `ctx.request_repaint()` unconditionally inside `update()`.
- Pass a cloned `egui::Context` to the WebSocket worker thread; call `ctx.request_repaint()` only after sending a state event over `crossbeam-channel`.
- For active countdowns (`ReadyCheck` and `ChampSelect` timers), schedule `ctx.request_repaint_after(Duration::from_secs(1))` **only** while those phases are active.
- Ensure idle lobby and `InProgress` states perform zero continuous redraws.

## 2. Single `RGBA8` Micro-Atlas Texture
- Pack `32x32` champion, rune, and summoner spell icons into a single `512x512` (1.0 MB) or `512x1024` (2.0 MB) `RGBA8` sprite sheet.
- Cache the generated atlas on disk at `<cache_dir>/<patch>/atlas.rgba` alongside `<cache_dir>/<patch>/atlas.json` (UV coordinates keyed by icon ID).
- After calling `ctx.load_texture("micro_atlas", color_image, TextureOptions::LINEAR)`, immediately `drop` the CPU-side `Vec<u8>` pixel buffer so pixels are not duplicated in RAM.
- Keep champion skin selection text-only (no splash art decoding in memory).

## 3. Sub-0.1ms Zero-Allocation Champion Search
- Precompute a search key string per champion once at load time: lowercase ASCII with Turkish character folding:
  - `ş/Ş -> s`, `ı/I/İ -> i`, `ğ/Ğ -> g`, `ü/Ü -> u`, `ö/Ö -> o`, `ç/Ç -> c`
- Fold the query string once per input change (not once per champion).
- Filter directly into a reusable index `Vec<usize>` (`clear()` + `push()`) to avoid per-keystroke heap allocations.

## 4. `GameflowPhase::InProgress` Zero-Resource Mode
- When transitioning into `InProgress`:
  - Drop the cached `TextureHandle` for the Micro-Atlas (and any temporary UI caches).
  - Do not allocate or decode any game/match assets while the match is running.
- When leaving `InProgress` (`PreEndOfGame`, `EndOfGame`, `Lobby`), lazily reload `atlas.rgba` from disk if needed.

## Verification
- Confirm no unconditional `ctx.request_repaint()` calls exist in `unslop-ui`.
- Verify `atlas.rgba` loads cleanly from disk cache with zero per-icon texture allocations and CPU pixel buffer dropped immediately.
- Verify Turkish-folded search matches (e.g., searching `c` matches champions/tags folded cleanly, `kaisa` matches `Kai'Sa`).
