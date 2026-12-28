#!/bin/bash
# The two sync pictures, on the demo vault and the test WebDAV server: tools/shots-sync-pictures.sh conflict|restored OUTDIR
# conflict is one line changed on both sides; restored is the question about a notes folder put back from a backup.
# The app is started again for each change, so it syncs with the settings closed.   SCALE=2 doubles the pixels.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$GUI_HERE/vptr.sh"
DAV=${DAV:-$GUI_REPO/target/release/examples/dav_server}
[ -x "$DAV" ] || gdie "build first: cargo build --release -p notes-sync --example dav_server"
command -v gnome-keyring-daemon > /dev/null || gdie "gnome-keyring-daemon is needed"
MODE=${1:?usage: shots-sync-pictures.sh conflict|restored OUTDIR}
OUT=$(realpath -m "${2:?usage: shots-sync-pictures.sh conflict|restored OUTDIR}")
mkdir -p "$OUT"
gui_init dark 1100x720
vptr_up 1100 720
SERVED=$WORK/served
PORT=$((20000 + RANDOM % 20000))
"$DAV" "$SERVED" "$PORT" kit app-pass-1 > "$WORK/dav.log" 2>&1 &
GUI_PIDS+=("$!")
for _ in $(seq 50); do grep -q http "$WORK/dav.log" && break; sleep 0.1; done
URL=$(head -1 "$WORK/dav.log")
printf 'e2e-keyring' | env -i PATH="$PATH" HOME="$HOME_DIR" XDG_DATA_HOME="$HOME_DIR/.local/share" \
    XDG_CONFIG_HOME="$HOME_DIR/.config" XDG_RUNTIME_DIR="$HOME_DIR/run" DBUS_SESSION_BUS_ADDRESS="$VD_BUS" \
    gnome-keyring-daemon --foreground --components=secrets --unlock > "$WORK/keyring.log" 2>&1 &
GUI_PIDS+=("$!")
sleep 1
N=0
start() { N=$((N+1)); app_start "$WORK/app$N.log"; wait_for "$WORK/app$N.log" "vault opened" 30 || gdie start; sleep 3; }
stop() { kill "$APP_PID"; for _ in $(seq 100); do app_alive || break; sleep 0.1; done; sleep 0.5; }
NOTE="Home/Kitchen renovation.md"
start
chord ctrl comma; sleep 1.5
click 943 415; typed "$URL"
click 943 510; typed kit
click 943 560; typed app-pass-1
click 992 635
wait_for "$WORK/app1.log" "sync done" 20 || { shot $OUT/failed.png; gdie "first sync"; }
sleep 1
stop
if [ "$MODE" = conflict ]; then
    sed -i 's/^Technician can come Tuesday morning\./Technician can come Wednesday at noon./' "$SERVED/Home/Boiler service call.md"
    sed -i 's/^Technician can come Tuesday morning\./Technician can come Thursday after 4./' "$VAULT/Home/Boiler service call.md"
    start
    wait_for "$WORK/app$N.log" "1 conflicts" 20 || gdie "no conflict"
    sleep 7
    click "${CONFLICTS_X:-90}" "${CONFLICTS_Y:-112}"
    sleep 1.5
    vptr move 1095 700
    sleep 1
else
    cp -a "$VAULT" "$WORK/vault-backup"
    printf '\nTile samples arrive Friday.\n' >> "$SERVED/$NOTE"
    start
    wait_for "$WORK/app$N.log" "sync done" 20 || gdie "change did not come"
    stop
    cp -a "$WORK/vault-backup/." "$VAULT/"
    start
    wait_for "$WORK/app$N.log" "the folder was restored" 20 || { shot $OUT/failed.png; gdie "no question"; }
    sleep 2
fi
shot $OUT/$MODE.png
gsay PASS
