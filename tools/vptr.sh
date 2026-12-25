#!/bin/bash
# Pointer for the vdesk instance: starts vinput.py (a Wayland virtual-pointer client) against the virtual desktop's
# own socket. It refuses the live session's socket. Source gui-lib.sh first, call gui_init, then vptr_up BEFORE
# app_start so the app sees a pointer.
#   vptr_up W H      start it
#   vptr CMD...      send one command: "move X Y", "down", "up", "wait S" ...
#   click X Y        move, press, release
VINPUT=${VINPUT:-$GUI_HERE/vinput.py}

vptr_up() {
    [ -f "$VINPUT" ] || gdie "vinput.py not found at $VINPUT"
    VPTR_SOCK=$WORK/vinput.sock
    python3 -I "$VINPUT" "$SOCK" "$1" "$2" --listen "$VPTR_SOCK" > "$WORK/vinput.log" 2>&1 < /dev/null &
    GUI_PIDS+=("$!")
    for _ in $(seq 50); do [ -S "$VPTR_SOCK" ] && return 0; sleep 0.1; done
    gdie "vinput did not start: $(cat "$WORK/vinput.log")"
}

vptr() {
    python3 -I - "$VPTR_SOCK" "$*" << 'PY'
import socket, sys
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
f = s.makefile("rw")
f.write(sys.argv[2] + "\n")
f.flush()
assert f.readline().strip() == "done"
PY
}

click() { vptr move "$1" "$2"; vptr wait 0.15; vptr down; vptr wait 0.08; vptr up; sleep 0.5; }
