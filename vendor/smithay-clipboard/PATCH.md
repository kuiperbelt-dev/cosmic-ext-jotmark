# smithay-clipboard patch

Source: github.com/pop-os/smithay-clipboard, tag `sctk-0.20` (859b02c8), its `src/` and `Cargo.toml`.

Change, `src/lib.rs`, `src/worker.rs`, `src/state.rs`, `src/wait.rs`: a load does not wait forever for the program that
owns the selection. On the window's thread it waits at most `TIME_LIMIT` in all. `load_elsewhere` loads from another
thread and gives up only after `IDLE_LIMIT` without a new byte. Upstream waits on the caller's thread with no limit, so
an owner that never answers stops the app. Each load has its own reply channel.

Drop this folder and the `[patch]` entry in the root `Cargo.toml` when the pinned clipboard library can load with
a time limit.
