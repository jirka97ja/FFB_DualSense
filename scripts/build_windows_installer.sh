#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

VERSION="$(grep -m1 '^version =' Cargo.toml | cut -d'"' -f2)"
SETUP_OUT="dist/DualSenseFFB_v${VERSION}_Setup.exe"

echo "[1/3] Spouštím unit testy jádra (v${VERSION})..."
cargo test

echo "[2/3] Kompiluji nativní Windows aplikaci dualsense-ffb-studio.exe (v${VERSION}, x86_64-pc-windows-gnu)..."
cargo build --release --target x86_64-pc-windows-gnu --bin dualsense-ffb-studio

echo "[3/3] Kompiluji custom grafický instalátor ${SETUP_OUT} (vložený zlib payload, 0 % PowerShell)..."
mkdir -p dist
rm -f dist/DualSenseFFB_*_Setup.exe
DUALSENSE_EMBED_EXE="$(pwd)/target/x86_64-pc-windows-gnu/release/dualsense-ffb-studio.exe" \
    cargo build --release --target x86_64-pc-windows-gnu --bin dualsense-ffb-setup

cp target/x86_64-pc-windows-gnu/release/dualsense-ffb-setup.exe "${SETUP_OUT}"

ls -lh target/x86_64-pc-windows-gnu/release/dualsense-ffb-studio.exe "${SETUP_OUT}"
echo "Hotovo! Nativní grafický instalátor s verzí v názvu je připraven v ${SETUP_OUT}"
