#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
export RUSTFLAGS="-C dlltool=/usr/bin/llvm-dlltool ${RUSTFLAGS:-}"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Building standalone Windows binaries (x86_64-pc-windows-gnu) via cargo-zigbuild..."
cargo zigbuild --release --offline --target x86_64-pc-windows-gnu -p unslop-ui -p unslop-service

for BIN in unslop-lcu.exe unslop-service.exe; do
    EXE_PATH="$ROOT_DIR/target/x86_64-pc-windows-gnu/release/$BIN"
    if [[ ! -f "$EXE_PATH" ]]; then
        echo "ERROR: Expected binary not found at $EXE_PATH" >&2
        exit 1
    fi
    echo "==> Binary size ($BIN):"
    ls -lh "$EXE_PATH"
    echo "==> Auditing COFF DLL imports ($BIN):"
    llvm-readobj --coff-imports "$EXE_PATH" | grep "Name:" || true
done
