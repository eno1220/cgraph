#!/bin/sh
set -eu

DEST_DIR="${1:-${PREFIX:-$HOME/.local/bin}}"
mkdir -p "$DEST_DIR"
install -m 755 ./target/release/cgraph "$DEST_DIR/cgraph"

