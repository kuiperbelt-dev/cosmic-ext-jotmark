//! Two devices editing, renaming and deleting notes at random, syncing at random, with dropped
//! connections and runs stopped halfway. At the end both devices and the remote agree, and every
//! line anyone wrote is still somewhere unless someone deleted that line on purpose.

mod sim;

use notes_sync::MemoryRemote;

#[test]
fn two_devices_at_random_lose_no_text() {
    let mut totals = sim::Totals::default();
    for seed in 1..=300u64 {
        let remote = MemoryRemote::new();
        let (faults, heal) = (remote.clone(), remote.clone());
        totals.add(sim::run(
            seed,
            60,
            || remote.clone(),
            move |n| faults.fail_call(n),
            move || heal.clear_failure(),
        ));
    }
    eprintln!("{totals:?}");
    // The runs exercised every path that matters.
    assert!(totals.merged > 50, "{totals:?}");
    assert!(totals.conflicts > 50, "{totals:?}");
    assert!(totals.stopped > 50, "{totals:?}");
    assert!(totals.dropped > 50, "{totals:?}");
    assert!(totals.renamed > 20, "{totals:?}");
    assert!(totals.trashed > 20, "{totals:?}");
}
