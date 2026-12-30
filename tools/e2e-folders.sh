#!/bin/bash
# Folders in vdesk on a made-up vault, with real pointer clicks and keys (tools/vptr.sh): a new folder, renaming,
# "Move to…", dragging a note onto a folder, and deleting with Undo. Coordinates are for the 1100x720 window.
#   E2E_THEME=dark|light  E2E_SHOTS=DIR keeps the pictures
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$(dirname "$0")/vptr.sh"
gui_init "${E2E_THEME:-dark}" 1100x720
mkdir -p "$VAULT/Home/Attic"
printf '# Old lamps\n\nTwo in a box.\n' > "$VAULT/Home/Attic/Old lamps.md"
vptr_up 1100 720
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep 3
OUTD=${E2E_SHOTS:-$WORK}
mkdir -p "$OUTD"
T=${E2E_THEME:-dark}
not() { ! "$@"; }
check() { local d=$1; shift; if "$@"; then gsay "ok: $d"; else shot "$OUTD/failed.png"; gdie "$d"; fi; }
rclick() { vptr move "$1" "$2"; vptr wait 0.3; vptr rightclick; sleep 0.8; }
# The Undo button of the toast that is up.
undo_toast() { click "${UNDO_X:-582}" 681; sleep 1; }

# 1. A new folder from the button: the field, a taken name, Escape, then Enter
click 211 113
typed "home"
keys Return
sleep 0.5
shot "$OUTD/folder-taken-$T.png"
check "a taken name makes nothing" not test -e "$VAULT/home"
keys Escape
sleep 0.5
click 211 113
typed "Projects"
keys Return
sleep 1
check "Enter made the folder" test -d "$VAULT/Projects"
click 63 71
sleep 0.8

# 2. Right-click a folder and rename it; the link in another note that names it by path follows
printf 'See [[Home/Paint colors]].\n' > "$VAULT/Work/Paint link.md"
sleep 1
rclick 80 191
shot "$OUTD/folder-menu-$T.png"
keys Escape
check "Escape closed the menu and nothing else" test -d "$VAULT/Home"
rclick 80 191
click 148 ${RENAME_Y:-258}
sleep 0.8
shot "$OUTD/folder-rename-$T.png"
chord ctrl a
typed "House"
keys Return
sleep 2
check "the folder has the new name" test -f "$VAULT/House/Kitchen renovation.md"
check "the nested folder came along" test -f "$VAULT/House/Attic/Old lamps.md"
check "the old folder is gone" not test -e "$VAULT/Home"
check "the link by path follows" grep -qx 'See \[\[House/Paint colors\]\].' "$VAULT/Work/Paint link.md"
# The toast of the renaming would push the next one up.
click "${TOAST_CLOSE_X:-651}" 681
shot "$OUTD/folder-renamed-$T.png"

# 3. "Move to…" from a note's menu: the search narrows the list, Enter moves; Undo brings it back
C="Travel/Camping trip.md"
rclick 380 285
shot "$OUTD/note-menu-$T.png"
click 440 ${MOVE_Y:-393}
sleep 0.8
shot "$OUTD/move-dialog-$T.png"
keys Escape
sleep 0.5
check "Escape closed the dialog without moving" test -f "$VAULT/$C"
rclick 380 285
click 440 ${MOVE_Y:-393}
sleep 0.8
typed "proj"
shot "$OUTD/move-search-$T.png"
keys Return
sleep 1.5
check "Enter moved the note" test -f "$VAULT/Projects/Camping trip.md"
check "and it is gone from where it was" not test -e "$VAULT/$C"
shot "$OUTD/moved-$T.png"
undo_toast
check "Undo brought it back" test -f "$VAULT/$C"

# 4. Drag the first note in the list onto a folder
click 63 71
sleep 1
vptr move 380 195
vptr wait 0.3
vptr down
vptr wait 0.2
for p in "360 210" "300 250" "200 300" "90 269" "80 271"; do
    vptr move $p
    vptr wait 0.15
done
shot "$OUTD/dragging-$T.png"
vptr up
sleep 2
check "the dragged note moved" test -f "$VAULT/Journal/Kitchen renovation.md"
undo_toast
check "Undo brought the dragged note back" test -f "$VAULT/House/Kitchen renovation.md"

# 5. Delete a folder: at once, and Undo brings back every file
printf 'px' > "$VAULT/House/scrap.bin"
sleep 1
rclick 80 191
click 148 ${DELETE_Y:-340}
sleep 1.5
check "the folder is gone without a question" not test -e "$VAULT/House"
check "its notes are in Recently deleted" test -f "$VAULT/.trash/Kitchen renovation.md"
shot "$OUTD/folder-deleted-$T.png"
undo_toast
check "Undo put the notes back" test -f "$VAULT/House/Attic/Old lamps.md"
check "and the other file" test -f "$VAULT/House/scrap.bin"
check "the pin is still there" grep -qx 'pinned: true' "$VAULT/House/Kitchen renovation.md"

# 6. Edit menu with a folder chosen
click 80 151
sleep 0.5
click 130 24
sleep 0.8
shot "$OUTD/edit-menu-$T.png"
keys Escape
check "the app is running" app_alive
echo PASS
