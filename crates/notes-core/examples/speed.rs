//! Times what the note list waits for, on 5,000 made-up notes in a temporary folder:
//! `cargo run --release -p notes-core --example speed`.

#![allow(clippy::print_stdout)]

use std::time::{Duration, Instant};

use notes_core::{Vault, blocks};

const NOTES: usize = 5_000;

/// About 1.5 kB with every kind of line.
fn note(n: usize) -> String {
    let mut s = format!(
        "# Note {n} about the lake\n\nA **bold** start and a [[Note {}|link]].\n",
        n / 2
    );
    for i in 0..6 {
        s.push_str(&format!(
            "\n## Part {i}\n\nWords that go on for a while, with *more* of them, `code` and #tag{} at the end.\n\
             - [ ] buy milk\n- [x] call [the shop](https://example.org/shop_{i})\n  1. first\n  2. second\n\
             > said once\n\n| Item | Cost |\n| --- | ---: |\n| Boat | {n} |\n\n```\nlet x = {i};\n```\n",
            n % 50
        ));
    }
    s
}

/// The middle of nine runs.
fn time(name: &str, mut f: impl FnMut()) {
    let mut runs: Vec<Duration> = (0..9)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .collect();
    runs.sort();
    println!("{name:<28} {:>9.2} ms", runs[4].as_secs_f64() * 1000.0);
}

fn main() -> std::io::Result<()> {
    let dir = tempfile::tempdir()?;
    for n in 0..NOTES {
        std::fs::write(dir.path().join(format!("Note {n}.md")), note(n))?;
    }
    println!("{NOTES} notes of {} bytes", note(0).len());
    time("open and index", || drop(Vault::open(dir.path())));
    let mut v = Vault::open(dir.path())?;
    time("list", || drop(v.list(&notes_core::Scope::All)));
    time("tags", || drop(v.tags()));
    for q in ["milk", "boat 4711", "nowhere"] {
        time(&format!("search {q:?}"), || drop(v.search(q)));
    }
    time("1,000 links", || {
        for n in 0..1_000 {
            v.resolve_link(&format!("Note {n} about the lake"), "Note 1.md");
        }
    });
    let long = note(1).repeat(30);
    time("draw a note of 3,000 lines", || drop(blocks::blocks(&long)));
    let start = Instant::now();
    v.rename("Note 7.md", "Lake seven")?;
    println!(
        "{:<28} {:>9.2} ms",
        "rename, once",
        start.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}
