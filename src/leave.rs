//! Ending the process. Closing the toolkit's event loop instead frees the Wayland connection while the toolkit's own
//! Wayland thread may still be destroying popups and cursors on it, which crashes.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How many pieces of work off the window's thread are writing or deleting files here.
static WRITING: AtomicUsize = AtomicUsize::new(0);
/// How many are talking to a server or the keyring. A run that ends partway is finished by the next one.
static RESUMABLE: AtomicUsize = AtomicUsize::new(0);
/// How long leaving waits for those: a server that stops answering must not hold the window.
const RESUMABLE_WAIT: Duration = Duration::from_secs(3);

/// Held by such a piece of work from when it is asked for until it is done.
pub(crate) struct Writing(&'static AtomicUsize);

impl Writing {
    pub(crate) fn new() -> Writing {
        Writing::count(&WRITING)
    }

    pub(crate) fn resumable() -> Writing {
        Writing::count(&RESUMABLE)
    }

    fn count(kind: &'static AtomicUsize) -> Writing {
        kind.fetch_add(1, Ordering::SeqCst);
        Writing(kind)
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn wait_for_writes() {
    let asked = Instant::now();
    while WRITING.load(Ordering::SeqCst) > 0
        || (RESUMABLE.load(Ordering::SeqCst) > 0 && asked.elapsed() < RESUMABLE_WAIT)
    {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Ends the process once the work that writes files is done. The caller has saved everything first.
/// A test's process goes on.
pub(crate) fn leave() {
    wait_for_writes();
    #[cfg(not(test))]
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use super::*;

    #[test]
    fn leaving_waits_for_a_write_that_is_running() {
        let written = Arc::new(AtomicBool::new(false));
        let (done, writing) = (written.clone(), Writing::new());
        let work = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            done.store(true, Ordering::SeqCst);
            drop(writing);
        });
        leave();
        assert!(written.load(Ordering::SeqCst));
        work.join().expect("the work ends");
    }

    #[test]
    fn a_server_that_never_answers_holds_the_window_for_seconds_only() {
        let _syncing = Writing::resumable();
        let asked = Instant::now();
        leave();
        assert!(asked.elapsed() < Duration::from_secs(5));
    }
}
