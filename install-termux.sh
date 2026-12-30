#!/usr/bin/env sh
set -eu

echo "Installing I Programming Language (Termux / Android)..."

MISSING=0
if ! command -v cargo >/dev/null 2>&1; then
    echo "error: 'cargo' (Rust toolchain) is not installed."
    MISSING=1
fi
if ! command -v clang >/dev/null 2>&1; then
    echo "error: 'clang' (LLVM compiler) is not installed."
    MISSING=1
fi

if [ "$MISSING" -ne 0 ]; then
    echo ""
    echo "Install the required packages in Termux with:"
    echo "  pkg install rust clang"
    exit 1
fi

echo "Building release compiler binary..."
cargo build --release

TARGET_PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$TARGET_PREFIX/bin"
mkdir -p "$BIN_DIR"
cp "target/release/i" "$BIN_DIR/i"
chmod +x "$BIN_DIR/i"

echo ""
echo "Installed 'i' to $BIN_DIR/i"
"$BIN_DIR/i" --version
echo "Try it out with: i repl"
