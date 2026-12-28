//! Behavior of the public API against files on disk. Every expected file is
//! written out by hand.

use cosmic_shortcuts::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

struct Env {
    root: PathBuf,
    paths: Paths,
}

impl Env {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .join("cosmic-shortcuts-tests")
            .join(format!(
                "it-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths {
            user: root.join("config/v1"),
            system: vec![root.join("data1/v1"), root.join("data2/v1")],
        };
        std::fs::create_dir_all(&root).unwrap();
        Self { root, paths }
    }

    fn custom(&self) -> PathBuf {
        self.paths.user.join("custom")
    }

    fn actions(&self) -> PathBuf {
        self.paths.user.join("system_actions")
    }

    fn put(&self, path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn custom_text(&self) -> String {
        std::fs::read_to_string(self.custom()).unwrap()
    }

    fn actions_text(&self) -> String {
        std::fs::read_to_string(self.actions()).unwrap()
    }

    fn defaults(&self, text: &str) {
        self.put(&self.paths.system[1].join("defaults"), text);
    }

    /// Files and folders left in the user's folder.
    fn leftovers(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.paths.user)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn key(text: &str) -> Binding {
    Binding::parse(text).unwrap()
}

/// The shape of the real defaults file, trimmed.
const DEFAULTS: &str = r#"{
    (modifiers: [Super, Shift], key: "3"): MoveToWorkspace(3),
    (modifiers: [Super, Shift], key: "4"): MoveToWorkspace(4),
    (modifiers: [Super, Shift], key: "5"): MoveToWorkspace(5),
    (modifiers: [Super, Shift], key: "q"): Disable,
    (modifiers: [], key: "Print"): System(Screenshot),
    (modifiers: [Super], key: "q"): Close,
}
"#;

/// The author's real custom file: one key on a system action.
const ALT_SHIFT_4: &str = "{
    (
        modifiers: [
            Alt,
            Shift,
        ],
        key: \"4\",
    ): System(Screenshot),
}";

const MESSY: &str = r#"// my shortcuts
{
    // terminal
    (modifiers: [Super], key: "t"): Spawn("ghostty"),   // keep
    (modifiers: [Ctrl, Alt], key: "x", description: Some("future")): SomethingNew(Thing(3), "a\"b"),
    /* block */
    (modifiers: [Super, Shift], key: "q"): Disable
}
"#;

// ---- files that are missing, empty or odd ----

#[test]
fn a_missing_file_is_created_with_the_one_entry() {
    let env = Env::new();
    let r = bind(
        &env.paths,
        &key("Super+Shift+S"),
        "astrograph",
        Some("Astrograph"),
        false,
    )
    .unwrap();
    assert_eq!(
        env.custom_text(),
        "{\n    (modifiers: [Super, Shift], key: \"s\", description: Some(\"Astrograph\")): Spawn(\"astrograph\"),\n}\n"
    );
    assert_eq!(r.keys.len(), 1);
    assert_eq!(env.leftovers(), vec!["custom"]);
}

#[test]
fn everything_not_ours_survives_byte_for_byte_and_undo_returns_the_original() {
    let env = Env::new();
    env.put(&env.custom(), MESSY);
    let r = bind(&env.paths, &key("Super+Shift+S"), "astrograph", None, false).unwrap();
    assert_eq!(
        env.custom_text(),
        r#"// my shortcuts
{
    // terminal
    (modifiers: [Super], key: "t"): Spawn("ghostty"),   // keep
    (modifiers: [Ctrl, Alt], key: "x", description: Some("future")): SomethingNew(Thing(3), "a\"b"),
    /* block */
    (modifiers: [Super, Shift], key: "q"): Disable,
    (modifiers: [Super, Shift], key: "s"): Spawn("astrograph"),
}
"#
    );
    let report = undo(&env.paths, &r).unwrap();
    assert_eq!(report.keys[0].1, Undone::Restored);
    // The missing comma after the last entry is the one difference: the entry
    // that was last gained a comma when ours was appended.
    assert_eq!(
        env.custom_text(),
        MESSY.replace("Disable\n}", "Disable,\n}")
    );
}

#[test]
fn a_file_that_does_not_parse_is_never_rewritten() {
    for broken in [
        "{ (modifiers: [Alt], key: ",
        "(modifiers: [Alt], key: \"x\"): Close",
        "{ \"a\" }",
        "{ (modifiers: [Alt], key: \"x\"): Close, ) }",
        "[1, 2]",
    ] {
        let env = Env::new();
        env.put(&env.custom(), broken);
        let err = bind(&env.paths, &key("Super+Shift+S"), "a", None, false).unwrap_err();
        assert!(
            matches!(err, Error::Unparseable { .. }),
            "{broken:?}: {err:?}"
        );
        assert_eq!(env.custom_text(), broken);
        let receipt = Receipt {
            keys: vec![KeyChange {
                binding: "Super+Shift+S".into(),
                ours: "Spawn(\"a\")".into(),
                ..KeyChange::default()
            }],
            actions: vec![],
        };
        assert!(undo(&env.paths, &receipt).is_err());
        assert!(lookup(&env.paths, &key("Super+q")).is_err());
        assert_eq!(env.custom_text(), broken);
        assert_eq!(env.leftovers(), vec!["custom"]);
    }
    let env = Env::new();
    env.put(&env.actions(), "( Launcher: \"x\" )");
    assert!(take_over(&env.paths, "Screenshot", "a", &[]).is_err());
    assert_eq!(env.actions_text(), "( Launcher: \"x\" )");
}

// ---- what a key does now ----

// ---- binding ----

#[test]
fn a_taken_key_is_refused_naming_what_has_it_and_nothing_is_written() {
    let env = Env::new();
    env.defaults(DEFAULTS);
    env.put(&env.custom(), ALT_SHIFT_4);
    let Error::Taken(c) = bind(&env.paths, &key("Shift+Alt+4"), "a", None, false).unwrap_err()
    else {
        panic!()
    };
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].source, Source::Custom);
    assert_eq!(c[0].action, "System(Screenshot)");
    let Error::Taken(c) = bind(&env.paths, &key("Super+Shift+3"), "a", None, false).unwrap_err()
    else {
        panic!()
    };
    assert_eq!(
        (c[0].source, c[0].action.as_str()),
        (Source::Default, "MoveToWorkspace(3)")
    );
    assert_eq!(env.custom_text(), ALT_SHIFT_4);
    assert_eq!(env.leftovers(), vec!["custom"]);
}

#[test]
fn replacing_a_custom_entry_keeps_its_place_and_undo_brings_it_back_exactly() {
    let env = Env::new();
    env.put(&env.custom(), ALT_SHIFT_4);
    let r = bind(
        &env.paths,
        &key("Alt+Shift+4"),
        "astrograph --region",
        None,
        true,
    )
    .unwrap();
    assert_eq!(
        env.custom_text(),
        "{\n    (modifiers: [Alt, Shift], key: \"4\"): Spawn(\"astrograph --region\"),\n}"
    );
    assert_eq!(undo(&env.paths, &r).unwrap().keys[0].1, Undone::Restored);
    assert_eq!(env.custom_text(), ALT_SHIFT_4);
}

#[test]
fn undo_leaves_a_key_somebody_else_took_over_and_says_so() {
    let env = Env::new();
    let r = bind(&env.paths, &key("Super+Shift+S"), "astro", None, false).unwrap();
    let theirs = "{\n    (modifiers: [Super, Shift], key: \"s\"): Spawn(\"flameshot gui\"),\n}\n";
    env.put(&env.custom(), theirs);
    let report = undo(&env.paths, &r).unwrap();
    assert_eq!(
        report.keys[0].1,
        Undone::ChangedByOther {
            current: Some("Spawn(\"flameshot gui\")".into())
        }
    );
    assert_eq!(env.custom_text(), theirs);
}

// ---- sets ----

// ---- system actions ----

const ACTIONS: &str = r#"{
    // my terminal
    Terminal: "/snap/bin/ghostty --gtk-single-instance=true",
    WindowSwitcher: "/usr/bin/faro show --next || cosmic-launcher alt-tab",
}
"#;

#[test]
fn taking_over_screenshot_appends_it_and_giving_back_restores_the_file() {
    let env = Env::new();
    env.put(&env.actions(), ACTIONS);
    let r = take_over(&env.paths, "Screenshot", "astro --toolbar", &[]).unwrap();
    assert_eq!(
        env.actions_text(),
        r#"{
    // my terminal
    Terminal: "/snap/bin/ghostty --gtk-single-instance=true",
    WindowSwitcher: "/usr/bin/faro show --next || cosmic-launcher alt-tab",
    Screenshot: "astro --toolbar",
}
"#
    );
    assert_eq!(r.actions[0].previous, None);
    assert_eq!(undo(&env.paths, &r).unwrap().actions[0].1, Undone::Restored);
    assert_eq!(env.actions_text(), ACTIONS);
}

#[test]
fn giving_back_leaves_a_value_somebody_changed_meanwhile() {
    let env = Env::new();
    env.put(&env.actions(), ACTIONS);
    let r = take_over(&env.paths, "Screenshot", "astro", &[]).unwrap();
    let theirs = env
        .actions_text()
        .replace("Screenshot: \"astro\"", "Screenshot: \"spectacle\"");
    env.put(&env.actions(), &theirs);
    let report = undo(&env.paths, &r).unwrap();
    assert_eq!(
        report.actions[0].1,
        Undone::ChangedByOther {
            current: Some("spectacle".into())
        }
    );
    assert_eq!(env.actions_text(), theirs);
    // Removed by somebody else: also theirs to keep.
    let r = take_over(&env.paths, "Terminal", "astro-term", &[]).unwrap();
    env.put(&env.actions(), "{\n}\n");
    assert_eq!(
        undo(&env.paths, &r).unwrap().actions[0].1,
        Undone::ChangedByOther { current: None }
    );
}

// ---- file handling ----

#[test]
fn a_symlinked_file_is_edited_where_it_points_and_the_link_stays() {
    let env = Env::new();
    let real = env.root.join("dotfiles/custom");
    env.put(
        &real,
        "{\n    (modifiers: [Super], key: \"t\"): Spawn(\"g\"),\n}\n",
    );
    std::fs::create_dir_all(&env.paths.user).unwrap();
    std::os::unix::fs::symlink(&real, env.custom()).unwrap();
    bind(&env.paths, &key("Super+Shift+S"), "a", None, false).unwrap();
    assert!(
        std::fs::symlink_metadata(env.custom())
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        std::fs::read_to_string(&real).unwrap(),
        "{\n    (modifiers: [Super], key: \"t\"): Spawn(\"g\"),\n    (modifiers: [Super, Shift], key: \"s\"): Spawn(\"a\"),\n}\n"
    );
}

// ---- keys ----

// ---- earlier commands of ours stay ours ----
