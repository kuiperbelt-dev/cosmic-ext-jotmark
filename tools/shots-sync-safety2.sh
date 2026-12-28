#!/bin/bash
# The questions a folder that went back in time asks, in vdesk with real pointer clicks, on the demo vault and the
# test WebDAV server:
#   1. the server folder put back from a backup: the run stops and asks; Merge both sides merges, nothing is lost
#   2. this folder put back from a backup: the run stops and asks; Merge both sides keeps the server's newer text
# Coordinates are for the 1100x720 window.   E2E_THEME=dark|light   E2E_SHOTS=DIR (screenshots kept there)
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$(dirname "$0")/vptr.sh"
DAV=${DAV:-$GUI_REPO/target/release/examples/dav_server}
[ -x "$DAV" ] || gdie "build first: cargo build --release -p notes-sync --example dav_server"
command -v gnome-keyring-daemon > /dev/null || gdie "gnome-keyring-daemon is needed"
gui_init "${E2E_THEME:-dark}" 1100x720
vptr_up 1100 720
OUTD=${E2E_SHOTS:-$WORK}
mkdir -p "$OUTD"
check() {
    local d=$1; shift
    if "$@"; then gsay "ok: $d"; else tail -5 "$WORK/app.log" >&2; shot "$OUTD/failed.png"; gdie "$d"; fi
}
SERVED=$WORK/served
PORT=$((20000 + RANDOM % 20000))
"$DAV" "$SERVED" "$PORT" kit app-pass-1 > "$WORK/dav.log" 2>&1 &
DAV_PID=$!
GUI_PIDS+=("$DAV_PID")
for _ in $(seq 50); do grep -q http "$WORK/dav.log" && break; sleep 0.1; done
URL=$(head -1 "$WORK/dav.log")

printf 'e2e-keyring' | env -i PATH="$PATH" HOME="$HOME_DIR" XDG_DATA_HOME="$HOME_DIR/.local/share" \
    XDG_CONFIG_HOME="$HOME_DIR/.config" XDG_RUNTIME_DIR="$HOME_DIR/run" DBUS_SESSION_BUS_ADDRESS="$VD_BUS" \
    gnome-keyring-daemon --foreground --components=secrets --unlock > "$WORK/keyring.log" 2>&1 &
GUI_PIDS+=("$!")
sleep 1

app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep 3

# runs_done: how many runs have ended so far. wait_runs N: waits until more than N have.
runs_done() { grep -Ec "sync (done|stopped)" "$WORK/app.log" || true; }
wait_runs() {
    local n=$1 i
    for i in $(seq 200); do
        [ "$(runs_done)" -gt "$n" ] && return 0
        sleep 0.1
    done
    return 1
}
sync_now() {
    chord ctrl comma
    sleep 1
    # The server is held until the click is done, so the run starts from a settled window.
    kill -STOP "$DAV_PID"
    click "${SYNCNOW_X:-989}" "${SYNCNOW_Y:-469}"
    click "${CLOSE_X:-1007}" "${CLOSE_Y:-88}"
    kill -CONT "$DAV_PID"
}

# Connect, as in e2e-m4.sh
chord ctrl comma
sleep 1.5
click "${URL_X:-943}" "${URL_Y:-415}"
typed "$URL"
click "${USER_X:-943}" "${USER_Y:-510}"
typed "kit"
click "${PASS_X:-943}" "${PASS_Y:-560}"
typed "app-pass-1"
click "${CONNECT_X:-992}" "${CONNECT_Y:-635}"
check "the first sync ran" wait_for "$WORK/app.log" "sync done" 20
sleep 1.5
chord ctrl comma
sleep 1
check "all fifteen notes are on the server" test "$(find "$SERVED" -name '*.md' | wc -l)" = 15

NOTE="Home/Kitchen renovation.md"

# 1. The server goes back to a backup taken before this edit
cp -a "$SERVED" "$WORK/served-backup"
printf '\nTile samples arrive Friday.\n' >> "$VAULT/$NOTE"
n=$(runs_done)
sync_now
check "the edit went up" wait_runs "$n"
check "the server has the edit" grep -q "Tile samples arrive Friday" "$SERVED/$NOTE"
chord ctrl comma
sleep 1
rm -rf "$WORK/served"
cp -a "$WORK/served-backup" "$WORK/served"
sync_now
check "the run stopped to ask" wait_for "$WORK/app.log" "the server folder went back" 20
sleep 1.5
shot "$OUTD/sync2-ask-server.png"
check "the note here kept the edit" grep -q "Tile samples arrive Friday" "$VAULT/$NOTE"
n=$(runs_done)
click "${KEEP_X:-744}" "${KEEP_Y:-410}"
check "Merge both sides was answered" wait_for "$WORK/app.log" "both sides are merged once" 10
check "the merge ran" wait_runs "$n"
sleep 2
check "the server has the edit again" grep -q "Tile samples arrive Friday" "$SERVED/$NOTE"
check "the older text is a conflict copy" test -f "$VAULT/Home/Kitchen renovation (conflict $(date +%F)).md"

# 2. This folder goes back to a backup taken before a change from another device
cp -a "$VAULT" "$WORK/vault-backup"
printf '\nThe electrician comes Monday.\n' >> "$SERVED/$NOTE"
n=$(runs_done)
sync_now
check "the change came down" wait_runs "$n"
check "the note has the change" grep -q "electrician comes Monday" "$VAULT/$NOTE"
cp -a "$WORK/vault-backup/." "$VAULT/"
sync_now
check "the run stopped to ask" wait_for "$WORK/app.log" "the folder was restored" 20
sleep 1.5
shot "$OUTD/sync2-ask-restored.png"
check "the server kept the change" grep -q "electrician comes Monday" "$SERVED/$NOTE"
n=$(runs_done)
click "${KEEP2_X:-744}" "${KEEP2_Y:-410}"
check "the merge ran" wait_runs "$n"
sleep 2
check "the note has the server's text again" grep -q "electrician comes Monday" "$VAULT/$NOTE"
check "the app is still running" app_alive
gsay "PASS"
