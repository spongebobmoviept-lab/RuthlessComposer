#!/usr/bin/env bash
# Tries the real keychain code on a keychain of its own: a private message bus and a private home.
# The keychain of whoever runs this is never touched, and everything started here ends with it.
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$app/../target-field}
export REAL_CARGO=${CARGO_HOME:-$HOME/.cargo} REAL_RUSTUP=${RUSTUP_HOME:-$HOME/.rustup}
home=$(mktemp -d); trap 'rm -rf "$home"' EXIT
cd "$app"
env -u WAYLAND_DISPLAY -u DISPLAY HOME="$home" XDG_DATA_HOME="$home/data" XDG_RUNTIME_DIR="$home" XDG_CONFIG_HOME="$home/config" XDG_CACHE_HOME="$home/cache" CARGO_HOME="$REAL_CARGO" RUSTUP_HOME="$REAL_RUSTUP" \
  dbus-run-session -- bash -ec '
    printf "test\n" | gnome-keyring-daemon --unlock --components=secrets --foreground >/dev/null 2>&1 & k=$!
    trap "kill $k 2>/dev/null || true" EXIT
    sleep 1
    FIELD_TEST_KEYCHAIN=1 cargo test -j 3 -q -p field --test flow the_real_keychain -- --nocapture'
