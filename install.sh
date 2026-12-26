#!/usr/bin/env sh
set -eu

REPO="${1:-osman-ARIK/rust-optimization-anything}"
INSTALL_DIR="${ROA_INSTALL_DIR:-$HOME/.local/bin}"
SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
TARGET_BIN="$INSTALL_DIR/roa"

mkdir -p "$INSTALL_DIR"

if [ -f "$SCRIPT_DIR/roa" ]; then
    cp "$SCRIPT_DIR/roa" "$TARGET_BIN"
    chmod +x "$TARGET_BIN"
    echo "Installed packaged roa -> $TARGET_BIN"
elif [ -f "$SCRIPT_DIR/target/release/roa" ]; then
    cp "$SCRIPT_DIR/target/release/roa" "$TARGET_BIN"
    chmod +x "$TARGET_BIN"
    echo "Installed local release build -> $TARGET_BIN"
elif [ -n "$REPO" ]; then
    OS="$(uname -s)"
    ARCH="$(uname -m)"
    case "$OS-$ARCH" in
        Linux-x86_64) ARCHIVE="roa-linux-x86_64.tar.gz" ;;
        Darwin-arm64|Darwin-aarch64) ARCHIVE="roa-macos-aarch64.tar.gz" ;;
        *)
            echo "No pre-built archive for $OS-$ARCH; falling back to cargo build."
            ARCHIVE=""
            ;;
    esac
    if [ -n "$ARCHIVE" ]; then
        URL="https://github.com/$REPO/releases/latest/download/$ARCHIVE"
        TMP_DIR="$(mktemp -d)"
        echo "Downloading $URL ..."
        curl -fsSL "$URL" -o "$TMP_DIR/$ARCHIVE"
        tar -xzf "$TMP_DIR/$ARCHIVE" -C "$TMP_DIR"
        cp "$TMP_DIR/roa" "$TARGET_BIN"
        chmod +x "$TARGET_BIN"
        rm -rf "$TMP_DIR"
        echo "Installed roa from GitHub Releases -> $TARGET_BIN"
    else
        (cd "$SCRIPT_DIR" && cargo build --release)
        cp "$SCRIPT_DIR/target/release/roa" "$TARGET_BIN"
        chmod +x "$TARGET_BIN"
    fi
elif command -v cargo >/dev/null 2>&1; then
    echo "Building roa from source in $SCRIPT_DIR ..."
    (cd "$SCRIPT_DIR" && cargo build --release)
    cp "$SCRIPT_DIR/target/release/roa" "$TARGET_BIN"
    chmod +x "$TARGET_BIN"
else
    echo "Error: no pre-built roa found. Pass '<owner>/<repo>' to download from GitHub Releases or install Rust (https://rustup.rs)." >&2
    exit 1
fi

case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *)
        echo "Note: add '$INSTALL_DIR' to your PATH to run 'roa' globally."
        ;;
esac

echo ""
"$TARGET_BIN" doctor
