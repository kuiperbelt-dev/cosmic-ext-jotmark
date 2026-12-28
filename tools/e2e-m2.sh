#!/bin/bash
# Milestone 2 in vdesk on a made-up vault: the rich view, Markdown toggle, the [[ popup, undo and
# redo, keys in the note list, delete.
# Real pointer clicks (tools/vptr.sh) on a checkbox, a [[link]], the Undo toast and Change... in Settings; the
# portal chooser is answered by `vdesk choose`. Coordinates are for the 1100x720 window on the demo vault.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$(dirname "$0")/vptr.sh"
gui_init "${E2E_THEME:-dark}" 1100x720
vptr_up 1100 720
vdesk portal > /dev/null
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 30 || { cat "$WORK/app.log" >&2; gdie "the app did not start"; }
sleep 3
OUTD=${E2E_SHOTS:-$WORK}
mkdir -p "$OUTD"
not() { ! "$@"; }
check() { local d=$1; shift; if "$@"; then gsay "ok: $d"; else gdie "$d"; fi; }
chord2() { vdesk sh wtype -M ctrl -M shift -k "$1" -m shift -m ctrl > /dev/null; sleep 0.3; }
K="$VAULT/Home/Kitchen renovation.md"
before=$(sha256sum "$K" | cut -d' ' -f1)
sleep 2
check "viewing changed nothing on disk" test "$(sha256sum "$K" | cut -d' ' -f1)" = "$before"
shot "${E2E_RICH0:-$OUTD/rich.png}"

# Click a checkbox in the rich view: that line flips on disk and nothing else changes
click $(by_editor "567 563" "574 600")
sleep 2.5
check "the click flipped the checkbox on disk" grep -q '^- \[x\] Pick a counter sample' "$K"
check "the other boxes are as they were" grep -q '^- \[ \] Ask about the delivery window' "$K"
# Click a [[link]]: that note opens (72 bytes) and the view stays the rich view
click $(by_editor "715 236" "740 285")
sleep 1
# The new editor opens it from the bubble below it.
if [ "${NEW_EDITOR:-1}" = 1 ]; then
    shot "$OUTD/bubble.png"
    click ${BUBBLE:-740 320}
    sleep 1
fi
check "the link opened the other note" wait_for "$WORK/app.log" "note opened, $(stat -c %s "$VAULT/Home/Contractor quotes.md") bytes" 5
C="$VAULT/Home/Contractor quotes.md"
cbefore=$(sha256sum "$C" | cut -d' ' -f1)
[ "${NEW_EDITOR:-1}" = 1 ] || typed "zzz"
sleep 2.5
check "typing in the rich view changed no file" test "$(sha256sum "$C" | cut -d' ' -f1)" = "$cbefore"
# Click Delete in the toolbar, then the Undo button of the toast
click 787 76
sleep 1
check "Delete moved it to the trash" test -f "$VAULT/.trash/Contractor quotes.md"
shot "$OUTD/toast.png"
click 584 681
sleep 1.5
check "the Undo click brought it back" test -f "$C"
check "the trash is empty again" not test -e "$VAULT/.trash/Contractor quotes.md"

# Down moves through the list without a widget holding the keys
keys Down
sleep 0.5
shot "$OUTD/list-down.png"
keys Up
sleep 0.5

# New note with the [[ popup
chord ctrl n
typed "# Linky"
keys Return
typed "see [[Pai"
sleep 0.8
shot "${E2E_POPUP:-$OUTD/popup.png}"
keys Down
keys Return
sleep 2.5
check "the popup wrote the link" grep -qx 'see \[\[Packing list template\]\]' "$VAULT/Linky.md"
chord ctrl z
sleep 2.5
check "undo took the link back" not grep -q '\[\[Packing' "$VAULT/Linky.md"
chord ctrl y
sleep 2.5
check "redo put it back" grep -q '\[\[Packing' "$VAULT/Linky.md"
# Typing is undone in runs
chord2 m
sleep 0.5
shot "${E2E_RICH:-$OUTD/rich-after-edit.png}"
# Keys in the list: the editor is not shown, so Up/Down/Delete reach the list. The new one lets go of them on Escape.
[ "${NEW_EDITOR:-1}" = 1 ] && keys Escape
keys Up
sleep 0.5
shot "$OUTD/list-up.png"
keys Down
sleep 0.5
keys Delete
sleep 1
check "Delete moved the note to the trash" test -f "$VAULT/.trash/Linky.md"
shot "$OUTD/deleted.png"
# Settings: Ctrl+, opens the drawer; the Change... click opens the portal chooser, answered by vdesk
mkdir -p "$WORK/vault2"
printf '# Other vault\n' > "$WORK/vault2/Only note.md"
vdesk choose "$WORK/vault2"
chord ctrl comma
sleep 1
shot "$OUTD/settings.png"
click 989 186
check "the chooser's folder became the vault" wait_for "$WORK/app.log" "vault switched, 1 notes" 15
sleep 1
shot "$OUTD/vault-switched.png"
check "the app is still running" app_alive
echo PASS
