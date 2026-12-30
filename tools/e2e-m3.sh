#!/bin/bash
# Milestone 3 in vdesk on a made-up vault, with real pointer clicks (tools/vptr.sh): renaming a note and its links
# with undo, tags in the toolbar, a picture chosen through the portal and one pasted from the clipboard, and the
# Recently deleted view with restore and empty. Coordinates are for the 1100x720 window on the demo vault.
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
K="$VAULT/Home/Kitchen renovation.md"
C="$VAULT/Home/Contractor quotes.md"

# A one-pixel-per-block test picture
PNG=$WORK/red.png
python3 -I - "$PNG" << 'PY'
import struct, sys, zlib
w, h = 160, 90
raw = b"".join(b"\x00" + bytes([200, 60, 60]) * w for _ in range(h))
def chunk(t, d):
    c = struct.pack(">I", len(d)) + t + d
    return c + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
PY

# 1. Rename: the link in the Kitchen note follows, and the Undo click takes it back
click $(by_editor "715 236" "740 285")
sleep 1
if [ "${NEW_EDITOR:-1}" = 1 ]; then
    click ${BUBBLE:-740 320}
    sleep 1
fi
keys F2
sleep 0.8
shot "$OUTD/rename-dialog.png"
chord ctrl a
typed "Quotes"
shot "$OUTD/rename-typed.png"
keys Return
sleep 2
check "the file has the new name" test -f "$VAULT/Home/Quotes.md"
check "the old name is gone" not test -e "$C"
check "the heading followed the name" test "$(head -1 "$VAULT/Home/Quotes.md")" = "# Quotes"
check "the link in the other note was rewritten" grep -q 'are in \[\[Quotes\]\]\.' "$K"
shot "$OUTD/renamed.png"
click 643 681
sleep 1.5
check "Undo brought the old name back" test -f "$C"
check "Undo put the heading back" test "$(head -1 "$C")" = "# Contractor quotes"
check "Undo put the link back" grep -q 'are in \[\[Contractor quotes\]\]\.' "$K"

# 2. A picture chosen through the portal chooser, then one pasted from the clipboard; the note is still open
vdesk choose "$PNG"
click 655 76
check "the chosen picture is copied into the vault" wait_for "$WORK/app.log" "1 pictures added" 15
sleep 2.5
check "it is in the attachment folder" cmp -s "$PNG" "$VAULT/attachments/red.png"
check "the note links it on its own line" grep -qx '!\[\[red.png\]\]' "$C"
vdesk sh sh -c "wl-copy --type image/png < '$PNG'"
sleep 0.5
chord ctrl v
sleep 3
check "the pasted picture is a second file" test "$(ls "$VAULT/attachments" | grep -c '^Pasted image .*\.png$')" = 1
check "the note links it too" grep -q '^!\[\[Pasted image .*\.png\]\]$' "$C"
shot "$OUTD/images.png"

# 3. Recently deleted: delete, look at the list, restore; delete again and empty it
click 787 76
sleep 1
check "Delete moved it to the trash" test -f "$VAULT/.trash/Contractor quotes.md"
click 115 523
sleep 1
shot "$OUTD/trash.png"
click 610 76
sleep 1.5
check "Restore put it back in its folder" test -f "$C"
check "the trash is empty again" not test -e "$VAULT/.trash/Contractor quotes.md"
click 787 76
sleep 1
click 115 523
sleep 1
click 290 165
sleep 0.6
shot "$OUTD/trash-confirm.png"
check "asking to empty deletes nothing" test -f "$VAULT/.trash/Contractor quotes.md"
keys Return
sleep 0.6
check "Enter on the question deletes nothing" test -f "$VAULT/.trash/Contractor quotes.md"
click 290 165
sleep 0.6
click 750 394
sleep 1
check "Empty deleted the note for good" not test -e "$VAULT/.trash/Contractor quotes.md"
check "and it is not back in the vault" not test -e "$C"
click 63 78
sleep 0.8

# 2. Tags in the toolbar
click 380 173
sleep 0.5
click 699 76
sleep 0.6
typed "e2e-tag"
keys Return
sleep 1.5
check "the tag is in the frontmatter" grep -q '^tags: \[e2e-tag\]' "$K"
shot "$OUTD/tags.png"
click "${TAG_X:-628}" "${TAG_Y:-$(by_editor 123 163)}"
sleep 1.5
check "the chip's x removed the tag" not grep -q 'e2e-tag' "$K"
shot "$OUTD/tag-removed.png"
click "${TAG_UNDO_X:-577}" "${TAG_UNDO_Y:-681}"
sleep 1.5
check "Undo on the toast put the tag back" grep -q '^tags: \[e2e-tag\]' "$K"

# A popup menu closing must not end the app: open Edit and choose Pin note
click 130 24
sleep 0.8
shot "$OUTD/menu.png"
click 150 ${E2E_MENU_ITEM_Y:-$(by_editor 273 447)}
sleep 1
sleep 1.5
check "the menu entry (Pin note) ran" not grep -q "^pinned: true" "$K"
check "the app survives choosing a menu entry" app_alive
echo "rss_kb=$(awk '/VmRSS/{print $2}' /proc/$APP_PID/status)"
check "the app is still running" app_alive
echo PASS
