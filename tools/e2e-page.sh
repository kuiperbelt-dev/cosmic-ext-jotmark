#!/bin/bash
# Writes a note with the new editor in vdesk, by keys, menus and the clipboard, and compares its file byte for byte.
# Then the same words with the setting off. Exits non-zero on the first failed check. SHOTS=DIR keeps screenshots.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
. "$GUI_HERE/vptr.sh"
export NEW_EDITOR=1
gui_init dark 1100x720
SHOTS=${SHOTS:-$WORK}
mkdir -p "$SHOTS"
vptr_up 1100 720
chord2() { vdesk sh wtype -M "$1" -M "$2" -k "$3" -m "$2" -m "$1" > /dev/null; sleep 0.3; }
same() { # same DESC FILE TEXT
    printf '%s' "$3" > "$WORK/want"
    if cmp -s "$WORK/want" "$2"; then gsay "ok: $1"; else
        shot "$SHOTS/failed.png"
        diff "$WORK/want" "$2" >&2 || true
        gdie "$1"
    fi
}
check() { local d=$1; shift; if "$@"; then gsay "ok: $d"; else shot "$SHOTS/failed.png"; gdie "$d"; fi; }
start() {
    app_start "$WORK/$1.log"
    wait_for "$WORK/$1.log" "vault opened" 30 || { cat "$WORK/$1.log" >&2; gdie "the app did not start"; }
    sleep 2.5
}
clip() { vdesk sh wl-paste -n -t "$1"; }
F="$VAULT/Trip plan.md"

start first
chord ctrl n
typed "# Trip plan"
keys Return
typed "We go "
chord ctrl b
typed "early"
chord ctrl b
typed ", see [[Paint"
sleep 0.3
shot "$SHOTS/names.png"
keys Return
typed "."
keys Return
chord2 ctrl shift 8
typed "tent"
keys Return
typed "stove"
keys Return
keys Return
chord2 ctrl shift l
typed "book"
chord ctrl Return
keys Return
keys Return
chord2 ctrl alt 2
typed "Food"
sleep 2
WANT='# Trip plan
We go **early**, see [[Paint colors]].
- tent
- stove
- [x] book
## Food
'
same "typed text, looks, lists, a link and a heading" "$F" "$WANT"
check "the file has the name of the title" test ! -e "$VAULT/Untitled.md"
shot "$SHOTS/typed.png"

chord ctrl z
sleep 1.5
same "Ctrl+Z takes back one step" "$F" "${WANT%Food$'\n'}"$'\n'
chord ctrl y
sleep 1.5
same "Ctrl+Y brings it back" "$F" "$WANT"

# A web link by its key and the dialog.
keys End Return
typed "Camp"
chord2 shift ctrl Left
chord2 ctrl shift k
sleep 0.5
typed "https://example.org/camp"
shot "$SHOTS/link.png"
keys Return
sleep 2
WANT="$WANT"'[Camp](https://example.org/camp)
'
same "a web link from the dialog" "$F" "$WANT"

# The clipboard.
chord ctrl a
chord ctrl c
check "copied without marks" grep -qx "We go early, see Paint colors." <(clip text/plain)
check "copied as Markdown for notes" grep -qxF "We go **early**, see [[Paint colors]]." <(clip text/markdown)
chord2 ctrl shift c
check "Copy as Markdown gives the marks to every program" grep -qxF -- "- [x] book" <(clip text/plain)
keys Right
chord ctrl End
keys Return
vdesk sh sh -c 'printf "<p>From <b>the web</b></p>" | wl-copy -t text/html' > /dev/null
chord ctrl v
sleep 2
WANT="$WANT"'From **the web**
'
same "HTML comes in as Markdown" "$F" "$WANT"
printf 'P1 2 2 1 0 0 1' > "$WORK/p.pbm"
ffmpeg -loglevel error -f lavfi -i color=teal:s=300x120 -frames:v 1 "$WORK/p.png"
vdesk sh sh -c "wl-copy -t image/png < '$WORK/p.png'" > /dev/null
chord ctrl v
sleep 2
shot "$SHOTS/picture.png"
check "a picture gets a line of its own" grep -Eq '^!\[\[Pasted image .*\.png\]\]$' "$F"

# Closing and opening writes nothing.
cp -p "$F" "$WORK/before"
kill "$APP_PID"
while app_alive; do sleep 0.1; done
start second
sleep 1
click 390 195
click 780 420
keys Down Up End
sleep 2
check "looking at the note changed nothing" cmp "$WORK/before" "$F"
check "and did not write the file" test "$(stat -c %Y "$WORK/before")" = "$(stat -c %Y "$F")"

# The switch, with text that is not saved yet.
chord ctrl n
typed "# Switched"
keys Return
typed "one"
chord ctrl comma
sleep 1
shot "$SHOTS/settings.png"
click ${SWITCH_AT:-1012 282}
sleep 0.5
shot "$SHOTS/switched.png"
sleep 1.5
same "the switch loses nothing" "$VAULT/Switched.md" $'# Switched\none\n'
check "the switch is kept" grep -qx false "$HOME_DIR/.config/cosmic/dev.kuiperbelt.Jotmark/v1/new_editor"
check "the app is still running" app_alive
echo PASS
