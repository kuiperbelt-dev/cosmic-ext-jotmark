#!/bin/bash
# Processor time of the window in vdesk with 5,000 notes and a note of 5,000 lines: start, opening that note, and a
# key press in it. NEW_EDITOR=1 for the new editor, BIN for another build,
# NOTES and NOTE_LINES for other numbers, KEYS and DELAY (milliseconds) for other typing.
set -euo pipefail
. "$(dirname "$0")/gui-lib.sh"
gui_init dark 1100x720
KEYS=${KEYS:-100}
python3 -I - "$VAULT" << 'PY'
import os, sys, time
root = sys.argv[1]
now = time.time()
os.makedirs(f"{root}/Many")
for i in range(int(os.environ.get("NOTES", "5000"))):
    p = f"{root}/Many/Note {i}.md"
    open(p, "w").write(f"# Note {i}\n\nSome words about item {i}, see [[Note {(i * 7) % 5000}]].\n- [ ] first\n- [x] second\n")
    os.utime(p, (now - 86400 * 30 - i, now - 86400 * 30 - i))
kinds = ["Plain words with **bold** and *slanted* text in a line of usual length.", "- [ ] something to do", "", "- an item with [a link](https://example.org)", "## A heading", "1. counted"]
p = f"{root}/Long.md"
open(p, "w").write("---\npinned: true\n---\n# Long\n" + "".join(kinds[i % 6] + "\n" for i in range(int(os.environ.get("NOTE_LINES", "5000")))))
os.utime(p, (now + 5, now + 5))
PY
cpu() { awk -v hz="$(getconf CLK_TCK)" '{printf "%d", ($14 + $15) * 1000 / hz}' "/proc/$APP_PID/stat"; }
# Waits until the window has nothing left to do, but no longer than 8 seconds: a blinking caret may keep it at work.
settle() {
    local was=-1 now i
    sleep 1.5
    for i in 1 2 3 4 5 6 7; do
        now=$(cpu)
        [ $((now - was)) -gt 20 ] || return 0
        was=$now
        sleep 1
    done
}
t0=$(date +%s%3N)
app_start "$WORK/app.log"
wait_for "$WORK/app.log" "vault opened" 60 || gdie "the app did not start"
t1=$(date +%s%3N)
settle
start=$(cpu)
# The keyboard goes into the text: Enter in the list opens the note for writing.
keys Down
sleep 1
settle; a=$(cpu); keys Up; settle; b=$(cpu)
keys Return; settle
c=$(cpu)
# Slow enough for a frame after each.
vdesk sh wtype -d "${DELAY:-80}" "$(printf 'x%.0s' $(seq "$KEYS"))" > /dev/null
settle
d=$(cpu)
echo "vault opened after $((t1 - t0)) ms; start $start ms cpu; opening the long note $((b - a)) ms cpu; a key $(((d - c) / KEYS)) ms cpu (saves in it); typed $(grep -o 'xxx*' "$VAULT/Long.md" | tr -d '\n' | wc -c); rss $(awk '/VmRSS/{print int($2/1024)}' /proc/$APP_PID/status) MB"
