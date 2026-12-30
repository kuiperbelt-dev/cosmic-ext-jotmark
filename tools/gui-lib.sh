#!/bin/bash
# Shared by the GUI scripts: a virtual desktop (vdesk) with the app inside it on a made-up vault.
# Nothing here touches the live desktop, session bus, config or notes.
#
# Source it, then call gui_init. Everything it starts is stopped by pid in gui_cleanup (an EXIT trap).

GUI_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
GUI_REPO=$(dirname "$GUI_HERE")
BIN=${BIN:-$GUI_REPO/target/release/cosmic-ext-jotmark}
export VDESK_NAME=${VDESK_NAME:-notes}

gts() { date +%H:%M:%S.%3N; }
gsay() { echo "$(gts) $*" >&2; }
gdie() { gsay "FAIL: $*"; exit 1; }

GUI_PIDS=()
VD_UP=0

# gui_init THEME(dark|light) WIDTHxHEIGHT
# SCALE=2 draws the same window with twice the pixels, for pictures. The size and the pointer stay in logical pixels.
gui_init() {
    local theme=${1:-dark} size=${2:-1100x720}
    command -v vdesk > /dev/null || gdie "vdesk is not installed"
    [ -x "$BIN" ] || gdie "build first: cargo build --release ($BIN)"
    WORK=$(mktemp -d "${TMPDIR:-/tmp}/notes-gui.XXXXXX")
    trap gui_cleanup EXIT
    VAULT=$WORK/vault
    HOME_DIR=$WORK/home
    mkdir -p "$HOME_DIR/.config/cosmic/com.system76.CosmicTheme.Mode/v1" "$HOME_DIR/.local/share" "$HOME_DIR/.cache"
    [ "$theme" = dark ] && echo -n true > "$HOME_DIR/.config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark" \
        || echo -n false > "$HOME_DIR/.config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark"
    # The first-run offer of the Quick Note key is answered unless OFFER=1.
    local app_conf=$HOME_DIR/.config/cosmic/dev.kuiperbelt.Jotmark/v1
    mkdir -p "$app_conf"
    [ "${OFFER:-0}" = 1 ] || echo -n true > "$app_conf/quick_note_key_answered"
    # NEW_EDITOR=0 runs any of the scripts with the old editor.
    echo -n "$([ "${NEW_EDITOR:-1}" = 1 ] && echo true || echo false)" > "$app_conf/new_editor"
    "$GUI_HERE/make-demo-vault.sh" "$VAULT"
    local k=${SCALE:-1}
    vdesk start "$((${size%x*} * k))x$((${size#*x} * k))" > /dev/null
    VD_UP=1
    [ "$k" = 1 ] || vdesk sh swaymsg output HEADLESS-1 scale "$k" > /dev/null
    local envf=$XDG_RUNTIME_DIR/vdesk-$VDESK_NAME/env
    SOCK=$XDG_RUNTIME_DIR/$(sed -n 's/^WAYLAND_DISPLAY=//p' "$envf")
    VD_BUS=$(sed -n 's/^DBUS_SESSION_BUS_ADDRESS=//p' "$envf")
    [ -S "$SOCK" ] || gdie "no Wayland socket at $SOCK"
    mkdir -p "$HOME_DIR/run"
    chmod 700 "$HOME_DIR/run"
}

# app_start LOGFILE [args...]: starts the app on the demo vault in the virtual desktop.
app_start() {
    local log=$1; shift
    env -i KUIPERBELT_LOG=stderr PATH="$PATH" HOME="$HOME_DIR" XDG_CONFIG_HOME="$HOME_DIR/.config" XDG_DATA_HOME="$HOME_DIR/.local/share" \
        XDG_CACHE_HOME="$HOME_DIR/.cache" XDG_RUNTIME_DIR="$HOME_DIR/run" WAYLAND_DISPLAY="$SOCK" \
        DBUS_SESSION_BUS_ADDRESS="$VD_BUS" \
        COSMIC_DISABLE_DIRECT_SCANOUT=1 "$BIN" --vault "$VAULT" "$@" > "$log" 2>&1 &
    APP_PID=$!
    GUI_PIDS+=("$APP_PID")
}

app_alive() { kill -0 "$APP_PID" 2> /dev/null; }

wait_for() {
    local log=$1 re=$2 secs=${3:-20} i
    for i in $(seq $((secs * 10))); do
        grep -Eq -- "$re" "$log" && return 0
        sleep 0.1
    done
    return 1
}

# by_editor OLD NEW: the one for the editor that is in use, such as the place of a line in the note.
by_editor() { [ "${NEW_EDITOR:-1}" = 1 ] && echo "$2" || echo "$1"; }

shot() { vdesk shot "$1" > /dev/null; }
keys() { vdesk key "$@" > /dev/null; sleep 0.3; }
chord() { vdesk sh wtype -M "$1" -k "$2" -m "$1" > /dev/null; sleep 0.3; }
typed() { vdesk type "$1" > /dev/null; sleep 0.5; }

gui_cleanup() {
    local p
    for p in "${GUI_PIDS[@]}"; do kill "$p" 2> /dev/null || true; done
    for p in "${GUI_PIDS[@]}"; do
        for _ in $(seq 50); do kill -0 "$p" 2> /dev/null || break; sleep 0.1; done
        kill -9 "$p" 2> /dev/null || true
    done
    [ "$VD_UP" = 1 ] && vdesk stop > /dev/null 2>&1 || true
    [ -n "${WORK:-}" ] && rm -rf "$WORK"
    return 0
}
