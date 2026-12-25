# Jotmark

A notes app for the COSMIC desktop, in Rust with libcosmic. Every note is a Markdown file in a folder that Obsidian
can open as a vault. The display name ("Jotmark") is one constant, `DISPLAY_NAME` in `src/lib.rs`, plus the .desktop and
metainfo files.

- `docs/DESIGN.md`: what it does and why.

## Build and check

```sh
cargo build --release
cargo test --workspace
cargo fmt --check
cargo clippy --workspace --all-targets
tools/shot.sh OUT.png dark|light [WxH]   # a screenshot on a made-up vault, in vdesk
```

`vdesk`, the virtual desktop the `tools/` scripts use, is not part of this repository.

## Rules

- **Never open a window, send keys or take screenshots on the live desktop.** Use a virtual desktop (`tools/gui-lib.sh`
  starts one with `vdesk`). Run everything else with `WAYLAND_DISPLAY`, `DISPLAY` and `DBUS_SESSION_BUS_ADDRESS`
  unset. Never `ydotool`.
- Tests and scripts use a temp folder as the vault and as HOME. Never read or write the user's own `~/Notes`.
- Only made-up notes in tests, fixtures and screenshots.
- Logs carry timestamps and hold counts, timings and error codes. Never note titles, text, paths or searches.
- Expected values in tests are written by hand, never computed by the code under test.
- Comments say what the code does now, not its history. American spelling.
- `.obsidian/` is read and never written. Dot folders and files are never indexed or synced.

## Git

Stage explicit paths.
