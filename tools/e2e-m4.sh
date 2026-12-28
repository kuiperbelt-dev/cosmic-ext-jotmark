#!/bin/bash
# Milestone 4 in vdesk with real pointer clicks: a WebDAV account set up in Settings (the password goes to a
# gnome-keyring started on vdesk's own bus with a temp home), the first sync, a merge with the "Merged changes" line,
# a clash settled in the Conflicts view, offline changes waiting, and a changed app password entered again. The server is the test server from
# crates/notes-sync on 127.0.0.1 with a temp folder. Coordinates are for the 1100x720 window on the demo vault.
#   E2E_THEME=dark|light   E2E_SHOTS=DIR (screenshots kept there)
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
check() { local d=$1; shift; if "$@"; then gsay "ok: $d"; else gdie "$d"; fi; }
not_in_config() { ! grep -rqs app-pass-1 "$HOME_DIR/.config"; }
not_there() { ! ls "$@" > /dev/null 2>&1; }
SERVED=$WORK/served
PORT=$((20000 + RANDOM % 20000))

dav_up() { # dav_up [PASSWORD]
    "$DAV" "$SERVED" "$PORT" kit "${1:-app-pass-1}" > "$WORK/dav.log" 2>&1 &
    DAV_PID=$!
    GUI_PIDS+=("$DAV_PID")
    for _ in $(seq 50); do grep -q http "$WORK/dav.log" && return 0; sleep 0.1; done
    gdie "the test server did not start"
}
dav_up
URL=$(head -1 "$WORK/dav.log")

# A keyring on vdesk's bus only, with the temp home; the app stores the password there.
printf 'e2e-keyring' | env -i PATH="$PATH" HOME="$HOME_DIR" XDG_DATA_HOME="$HOME_DIR/.local/share" \
    XDG_CONFIG_HOME="$HOME_DIR/.config" XDG_RUNTIME_DIR="$HOME_DIR/run" DBUS_SESSION_BUS_ADDRESS="$VD_BUS" \
    gnome-keyring-daemon --foreground --components=secrets --unlock > "$WORK/keyring.log" 2>&1 &
GUI_PIDS+=("$!")
sleep 1

app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep 3
K="$VAULT/Home/Kitchen renovation.md"

# 1. Settings > Sync: address, user, password, Connect
chord ctrl comma
sleep 1.5
shot "$OUTD/m4-settings-empty.png"
click "${URL_X:-943}" "${URL_Y:-385}"
typed "$URL"
click "${USER_X:-943}" "${USER_Y:-479}"
typed "kit"
click "${PASS_X:-943}" "${PASS_Y:-530}"
typed "app-pass-1"
shot "$OUTD/m4-settings-filled.png"
click "${CONNECT_X:-992}" "${CONNECT_Y:-604}"
check "the first sync ran" wait_for "$WORK/app.log" "sync done" 20
sleep 1.5
check "the notes are on the server" test -f "$SERVED/Home/Kitchen renovation.md"
check "the vault's settings folder stayed home" test ! -e "$SERVED/.obsidian"
check "the password is not in the settings" not_in_config
shot "$OUTD/m4-settings-account.png"
chord ctrl comma
sleep 1

# 2. Another device checks an item while this one edits the first line: both land, and the line says so
sed -i 's/- \[ \] Pick a counter sample/- [x] Pick a counter sample/' "$SERVED/Home/Kitchen renovation.md"
sed -i 's/^New cabinets and counter before spring/New cabinets, sink and counter before spring/' "$K"
sleep 1
chord ctrl comma
sleep 1
click "${SYNCNOW_X:-989}" "${SYNCNOW_Y:-448}"
chord ctrl comma
check "the merge ran" wait_for "$WORK/app.log" "1 merged" 20
sleep 2
check "both changes are in the note" grep -q 'sink and counter' "$K"
check "the checked item came over" grep -q '\- \[x\] Pick a counter sample' "$K"
check "the server has the merge" cmp -s "$K" "$SERVED/Home/Kitchen renovation.md"
shot "$OUTD/m4-merged.png"
click "${SHOW_X:-892}" "${SHOW_Y:-$(by_editor 168 208)}"
check "Show lists the change from the other device" wait_for "$WORK/app.log" "merged changes shown: 1" 5
sleep 0.5
shot "$OUTD/m4-merged-show.png"
# Undo puts this computer's version back and keeps the other as a conflict to decide on
click "${UNDO_X:-972}" "${UNDO_Y:-$(by_editor 168 208)}"
sleep 2
check "Undo put this computer's version back" grep -q '\- \[ \] Pick a counter sample' "$K"
check "the other version is a conflict file" ls "$VAULT/Home/Kitchen renovation (conflict "*.md
shot "$OUTD/m4-undone.png"
click "${MERGE_X:-1003}" "${MERGE_Y:-245}"
sleep 2
check "Merge them brought both changes back" grep -q '\- \[x\] Pick a counter sample' "$K"
check "the conflict file went to Recently deleted" not_there "$VAULT/Home/Kitchen renovation (conflict "*.md
wait_for "$WORK/app.log" "sync done" 20 || true

# 3. A clash: the same line changed on both sides
sed -i 's/^Technician can come Tuesday morning\./Technician can come Wednesday at noon./' "$SERVED/Home/Boiler service call.md"
sed -i 's/^Technician can come Tuesday morning\./Technician can come Thursday after 4./' "$VAULT/Home/Boiler service call.md"
sleep 1
chord ctrl comma
sleep 1
click "${SYNCNOW_X:-989}" "${SYNCNOW_Y:-448}"
chord ctrl comma
check "the clash became a conflict" wait_for "$WORK/app.log" "1 conflicts" 20
sleep 2
check "the other version is kept as a conflict file" ls "$VAULT/Home/Boiler service call (conflict "*.md
click "${CONFLICTS_X:-115}" "${CONFLICTS_Y:-127}"
sleep 1.5
shot "$OUTD/m4-conflict.png"
click "${USE_OTHER_X:-988}" "${USE_OTHER_Y:-402}"
sleep 2
check "the other device's line was used" grep -q 'Wednesday at noon' "$VAULT/Home/Boiler service call.md"
shot "$OUTD/m4-used.png"
# Undo on the toast brings the conflict back, then the line is chosen again
click "${TOAST_UNDO_X:-596}" "${TOAST_UNDO_Y:-681}"
sleep 2
check "Undo put this computer's line back" grep -q 'Thursday after 4' "$VAULT/Home/Boiler service call.md"
check "Undo brought the conflict file back" ls "$VAULT/Home/Boiler service call (conflict "*.md
shot "$OUTD/m4-use-undone.png"
click "${USE_OTHER_X:-988}" "${USE_OTHER_Y:-402}"
sleep 2
check "the other device's line was used again" grep -q 'Wednesday at noon' "$VAULT/Home/Boiler service call.md"
check "the conflict file went to Recently deleted" not_there "$VAULT/Home/Boiler service call (conflict "*.md
wait_for "$WORK/app.log" "sync done" 20 || true

# 4. Offline: the server stops, an edit waits
kill "$DAV_PID"
sleep 0.5
sed -i 's/Ask about the/Also ask about the/' "$VAULT/Home/Boiler service call.md"
sleep 1
chord ctrl comma
sleep 1
click "${SYNCNOW_X:-989}" "${SYNCNOW_Y:-448}"
check "the run noticed the server is gone" wait_for "$WORK/app.log" "offline, 1 waiting" 20
chord ctrl comma
sleep 1
shot "$OUTD/m4-offline.png"
dav_up
sleep 0.5
chord ctrl comma
sleep 1
click "${SYNCNOW_X:-989}" "${SYNCNOW_Y:-448}"
chord ctrl comma
sleep 3
check "the waiting edit went up" grep -q 'Also ask about the' "$SERVED/Home/Boiler service call.md"

# 5. The app password is changed on the server: "Sign in…" asks for the new one. A wrong one says so, the right
# one goes to the keyring and sync carries on.
kill "$DAV_PID"
sleep 0.5
dav_up app-pass-2
sed -i 's/Also ask about the/Then ask about the/' "$VAULT/Home/Boiler service call.md"
sleep 1
chord ctrl comma
sleep 1
click "${SYNCNOW_X:-989}" "${SYNCNOW_Y:-448}"
check "the old password was refused" wait_for "$WORK/app.log" "sign-in refused" 20
sleep 1
shot "$OUTD/m4-refused-settings.png"
chord ctrl comma
sleep 1
shot "$OUTD/m4-refused-sidebar.png"
click "${SIGNIN_X:-79}" "${SIGNIN_Y:-687}"
sleep 1
shot "$OUTD/m4-signin.png"
typed "not-it"
keys Return
check "a wrong password is not taken" wait_for "$WORK/app.log" "new password was not taken" 20
sleep 1
shot "$OUTD/m4-signin-wrong.png"
chord ctrl a
typed "app-pass-2"
keys Return
check "the new password was taken" wait_for "$WORK/app.log" "the account has a new password" 20
sleep 3
check "the edit made meanwhile went up" grep -q 'Then ask about the' "$SERVED/Home/Boiler service call.md"
shot "$OUTD/m4-signed-in.png"
# A new window reads the new password from the keyring.
kill "$APP_PID"
for _ in $(seq 100); do app_alive || break; sleep 0.1; done
app_start "$WORK/app2.log"
check "a new window syncs with the new password" wait_for "$WORK/app2.log" "sync done" 30
check "the app is still running" app_alive
RSS=$(awk '/VmRSS/ {print $2}' /proc/"$APP_PID"/status)
gsay "RSS idle at the end: $((RSS / 1024)) MB"
gsay "PASS"
