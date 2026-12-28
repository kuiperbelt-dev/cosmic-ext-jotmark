#!/bin/bash
# The sync safety questions in vdesk with real pointer clicks, on the demo vault and the test WebDAV server:
#   1. six of fifteen notes deleted here: the run stops and asks; Keep files brings them back
#   2. a note that cannot be read: the rest syncs and Settings lists the file
#   3. the folder emptied and its marker gone: the run stops and offers to download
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

sync_now() {
    chord ctrl comma
    sleep 1
    # The server is held until the settings are closed, so a question comes up over the notes alone.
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

# 1. Six notes deleted here
rm "$VAULT"/Travel/*.md "$VAULT/Journal/Morning pages.md"
sleep 1
sync_now
check "the run stopped to ask" wait_for "$WORK/app.log" "deletions wait for a yes" 20
sleep 1.5
shot "$OUTD/sync-ask-delete.png"
check "nothing was deleted on the server" test "$(find "$SERVED" -name '*.md' | wc -l)" = 15
click "${KEEP_X:-768}" "${KEEP_Y:-464}"
check "Keep files synced again" wait_for "$WORK/app.log" "deletions kept" 10
sleep 3
check "the notes came back" test -f "$VAULT/Travel/Camping trip.md"
check "the server still has them" test "$(find "$SERVED" -name '*.md' | wc -l)" = 15
chord ctrl comma
sleep 1

# 2. A note that cannot be read
chmod 000 "$VAULT/Home/Contractor quotes.md"
sync_now
check "the run went on past the file" wait_for "$WORK/app.log" "1 failed" 20
sleep 1.5
shot "$OUTD/sync-failed-files.png"
chmod 644 "$VAULT/Home/Contractor quotes.md"
check "the server kept the note" test -f "$SERVED/Home/Contractor quotes.md"

# 3. The folder emptied, as when a drive is not mounted and an empty folder stands in its place
find "$VAULT" -mindepth 1 -maxdepth 1 ! -name .obsidian -exec rm -rf {} +
sleep 1
sync_now
check "the run stopped at the empty folder" wait_for "$WORK/app.log" "the folder is empty" 20
sleep 1.5
shot "$OUTD/sync-ask-empty.png"
check "the server still has every note" test "$(find "$SERVED" -name '*.md' | wc -l)" = 15
click "${DOWNLOAD_X:-648}" "${DOWNLOAD_Y:-398}"
check "Download notes filled the folder" wait_for "$WORK/app.log" "15 down" 20
check "the app is still running" app_alive
gsay "PASS"
