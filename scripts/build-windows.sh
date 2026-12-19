#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
export RUSTFLAGS="-C dlltool=/usr/bin/llvm-dlltool ${RUSTFLAGS:-}"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Building standalone Windows binary (x86_64-pc-windows-gnu) via cargo-zigbuild..."
cargo zigbuild --release --offline --target x86_64-pc-windows-gnu -p unslop-ui

EXE_PATH="$ROOT_DIR/target/x86_64-pc-windows-gnu/release/unslop-lcu.exe"
if [[ ! -f "$EXE_PATH" ]]; then
    echo "ERROR: Expected binary not found at $EXE_PATH" >&2
    exit 1
fi

echo "==> Binary size:"
ls -lh "$EXE_PATH"

echo "==> Auditing COFF DLL imports:"
llvm-readobj --coff-imports "$EXE_PATH" | grep "Name:" || true
