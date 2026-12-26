//! `keys install | remove | status`: binds Super+Alt+N to `cosmic-ext-jotmark quick-note` through
//! `cosmic-shortcuts`, and remembers how to undo it.
//!
//! The undo record (a `Receipt`) is kept in the state folder. Later installs merge into it, so `remove` goes back to
//! what the user had before the first one.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use cosmic_shortcuts::{Binding, Error, Lookup, Paths, Receipt, Request, Source, Undone};

use crate::DISPLAY_NAME;

pub const BINARY: &str = env!("CARGO_PKG_NAME");
const RECEIPT_FILE: &str = "shortcuts-receipt";
/// The key as COSMIC's files spell it.
const KEY: &str = "Super+Alt+n";
pub const KEY_LABEL: &str = "Super+Alt+N";
const VERB: &str = "quick-note";

/// Folders every session's PATH has.
const SYSTEM_PATH: [&str; 3] = ["/usr/local/bin", "/usr/bin", "/bin"];

/// The program to name in the shortcut: the bare name when a system folder holds `exe`, else its full path.
pub fn command_base(exe: &Path, system_dirs: &[&str]) -> Result<String, String> {
    let exe = exe
        .canonicalize()
        .map_err(|e| format!("cannot find the program: {e}"))?;
    let on_path = system_dirs.iter().any(|d| {
        Path::new(d)
            .join(BINARY)
            .canonicalize()
            .is_ok_and(|p| p == exe)
    });
    if on_path {
        return Ok(BINARY.to_owned());
    }
    let text = exe.to_string_lossy().into_owned();
    // The shortcut runs through a shell.
    if !text
        .chars()
        .all(|c| c.is_alphanumeric() || "/._-+".contains(c))
    {
        return Err(format!(
            "the program's path has spaces or other marks a shortcut cannot hold; install it in {} instead",
            SYSTEM_PATH[0]
        ));
    }
    Ok(text)
}

/// Where everything is, so tests can point it at a scratch folder.
#[derive(Clone, Debug)]
pub struct Setup {
    pub paths: Paths,
    pub receipt: PathBuf,
    /// The program from [`command_base`].
    pub program: String,
}

/// What the key does now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Free,
    /// It opens Quick Note.
    Ours,
    /// It does something else, named by the action text.
    Taken(String),
}

/// What [`install`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installed {
    Bound,
    AlreadyBound,
    /// The key is in use; nothing was written. The text says by what.
    Refused(String),
}

/// The shell command of the shortcut: nothing happens once the program is uninstalled.
fn command(program: &str) -> String {
    format!("if command -v {program} >/dev/null; then exec {program} {VERB}; fi")
}

/// Whether `command` opens Quick Note: one recorded, or the form [`command`] writes for any path of this program.
fn is_ours(found: &str, recorded: &[String]) -> bool {
    recorded.iter().any(|c| c == found)
        || found
            .strip_prefix("if command -v ")
            .and_then(|rest| rest.split_once(' '))
            .is_some_and(|(program, _)| {
                program.rsplit('/').next() == Some(BINARY) && found == command(program)
            })
}

impl Setup {
    pub fn from_env() -> Result<Setup, String> {
        Setup::new(crate::in_flatpak())
    }

    /// Inside Flatpak the app has no access to the desktop's shortcuts: a program that can write them
    /// can run any command outside the sandbox. The person adds the key in COSMIC Settings.
    fn new(flatpak: bool) -> Result<Setup, String> {
        if flatpak {
            return Err(format!(
                "not available in Flatpak; add the shortcut in COSMIC Settings with: {}",
                flatpak_command()
            ));
        }
        let paths = Paths::from_env().ok_or("no HOME or XDG_CONFIG_HOME")?;
        let dir = crate::state_dir().ok_or("no HOME or XDG_STATE_HOME")?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(Setup {
            paths,
            receipt: dir.join(RECEIPT_FILE),
            program: command_base(&exe, &SYSTEM_PATH)?,
        })
    }
}

/// The command that opens Quick Note when the app is installed from Flatpak.
pub fn flatpak_command() -> String {
    format!("flatpak run {} {VERB}", crate::APP_ID)
}

fn binding() -> Binding {
    Binding::parse(KEY).expect("the built-in key parses")
}

fn read_receipt(path: &Path) -> Result<Option<Receipt>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Receipt::from_text(&text)
            .map(Some)
            .map_err(|e| format!("{} is damaged ({e}); it was left alone", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Writes the record through a temporary file, so a crash never leaves half of one.
fn write_receipt(path: &Path, receipt: &Receipt) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".receipt-{}.tmp", std::process::id()));
    let result = fs::File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(receipt.to_text().as_bytes())?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Puts the record back as it was before a change that did not happen.
fn restore_receipt(path: &Path, stored: Option<&Receipt>) -> io::Result<()> {
    match stored {
        Some(r) => write_receipt(path, r),
        None => match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

fn taken_by(action: &str, source: Source) -> String {
    let whose = match source {
        Source::Custom => "your shortcuts",
        Source::Default => "COSMIC's defaults",
    };
    format!("{action} ({whose})")
}

pub fn state(setup: &Setup) -> Result<State, String> {
    let recorded = read_receipt(&setup.receipt)?
        .map(|r| r.key_commands(&binding().to_string()))
        .unwrap_or_default();
    Ok(
        match cosmic_shortcuts::lookup(&setup.paths, &binding()).map_err(|e| e.to_string())? {
            Lookup::Free | Lookup::Disabled { .. } => State::Free,
            Lookup::Bound { action, source } => {
                if cosmic_shortcuts::spawn_command(&action).is_some_and(|c| is_ours(&c, &recorded))
                {
                    State::Ours
                } else {
                    State::Taken(taken_by(&action, source))
                }
            }
        },
    )
}

/// Binds the key. The record is stored before the shortcut file changes, so it never lacks a change; when the write
/// fails the record is put back.
pub fn install(setup: &Setup, replace: bool) -> Result<Installed, String> {
    let stored = read_receipt(&setup.receipt)?;
    let before = stored.clone().unwrap_or_default();
    let owned = before.key_commands(&binding().to_string());
    let command = command(&setup.program);
    let request = [Request {
        binding: binding(),
        command: &command,
        description: Some(DISPLAY_NAME),
        owned: &owned,
    }];
    let planned = match cosmic_shortcuts::plan_bind_set(&setup.paths, &request, replace) {
        Ok(r) => r,
        Err(Error::Taken(conflicts)) => {
            let by: Vec<String> = conflicts
                .iter()
                .map(|c| taken_by(&c.action, c.source))
                .collect();
            return Ok(Installed::Refused(by.join(", ")));
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut merged = before.clone();
    merged.merge(planned);
    if merged != before {
        write_receipt(&setup.receipt, &merged)
            .map_err(|e| format!("cannot store the undo record, nothing was changed: {e}"))?;
    }
    let done = match cosmic_shortcuts::bind_set(&setup.paths, &request, replace) {
        Ok(d) => d,
        Err(e) => {
            let why = e.to_string();
            return Err(match restore_receipt(&setup.receipt, stored.as_ref()) {
                Ok(()) => why,
                Err(b) => format!(
                    "{why}; the undo record could not be put back ({b}), `keys remove` handles it"
                ),
            });
        }
    };
    let changed = !done.is_empty();
    let mut actual = before;
    actual.merge(done);
    if actual != merged {
        write_receipt(&setup.receipt, &actual).map_err(|e| {
            format!("the shortcut changed but the undo record could not be updated: {e}")
        })?;
    }
    Ok(if changed {
        Installed::Bound
    } else {
        Installed::AlreadyBound
    })
}

/// Puts back what [`install`] replaced, leaving anything changed since. Returns what to tell the user.
pub fn remove(setup: &Setup) -> Result<Vec<String>, String> {
    let Some(record) = read_receipt(&setup.receipt)? else {
        return Ok(vec![format!(
            "Nothing to remove: {DISPLAY_NAME} has not changed any shortcuts."
        )]);
    };
    let report = cosmic_shortcuts::undo(&setup.paths, &record).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = report
        .keys
        .iter()
        .map(|(key, done)| match done {
            Undone::Restored => format!("{key}: put back"),
            Undone::AlreadyRestored => format!("{key}: already as it was"),
            Undone::ChangedByOther { .. } => format!("{key}: changed by you since, left alone"),
        })
        .collect();
    let mut rest = record;
    rest.keep_left_alone(&report);
    if rest.is_empty() {
        fs::remove_file(&setup.receipt)
            .map_err(|e| format!("cannot delete the undo record: {e}"))?;
    } else {
        write_receipt(&setup.receipt, &rest)
            .map_err(|e| format!("cannot update the undo record: {e}"))?;
        lines.push("Entries you changed since were left as they are.".into());
    }
    Ok(lines)
}

fn status(setup: &Setup) -> Result<String, String> {
    Ok(match state(setup)? {
        State::Free => format!("{KEY_LABEL}: free"),
        State::Ours => format!("{KEY_LABEL}: opens Quick Note"),
        State::Taken(by) => format!("{KEY_LABEL}: bound to {by}"),
    })
}

/// The `keys` command. Returns the exit code.
pub fn run(args: &[String]) -> i32 {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let usage = || {
        say!("usage: {BINARY} keys install [--replace] | remove | status");
        2
    };
    if !matches!(
        words.as_slice(),
        ["install"] | ["install", "--replace"] | ["remove"] | ["status"]
    ) {
        return usage();
    }
    let result = Setup::from_env().and_then(|setup| match words.as_slice() {
        ["remove"] => remove(&setup).map(|l| (l, 0)),
        ["status"] => status(&setup).map(|l| (vec![l], 0)),
        _ => install(&setup, words.len() == 2).map(|done| match done {
            Installed::Bound => (vec![format!("{KEY_LABEL} now opens Quick Note")], 0),
            Installed::AlreadyBound => (vec![format!("{KEY_LABEL} already opens Quick Note")], 0),
            Installed::Refused(by) => (
                vec![format!(
                    "{KEY_LABEL} is already bound to {by}; not replaced, use --replace to take it"
                )],
                1,
            ),
        }),
    });
    match result {
        Ok((lines, code)) => {
            for l in lines {
                answer!("{l}");
            }
            code
        }
        Err(e) => {
            say!("{BINARY}: {e}");
            1
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn scratch(dir: &Path) -> Setup {
        Setup {
            paths: Paths {
                user: dir.join("config/v1"),
                system: vec![dir.join("data/v1")],
            },
            receipt: dir.join("state/receipt"),
            program: BINARY.into(),
        }
    }

    pub(crate) fn custom(s: &Setup) -> String {
        fs::read_to_string(s.paths.user.join("custom")).unwrap_or_default()
    }

    fn put(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    const THEIRS: &str =
        "{\n    (modifiers: [Super, Alt], key: \"n\"): Spawn(\"their-thing\"),\n}\n";

    #[test]
    fn inside_flatpak_the_shortcuts_are_left_alone() {
        let Err(why) = Setup::new(true) else {
            panic!("a sandboxed app set up the shortcuts");
        };
        assert!(
            why.ends_with("flatpak run io.github.prestonbrown.cosmic_ext_jotmark quick-note"),
            "{why}"
        );
    }

    #[test]
    fn install_binds_the_key_and_remove_takes_it_back() {
        let d = tempfile::tempdir().unwrap();
        let s = scratch(d.path());
        assert_eq!(state(&s).unwrap(), State::Free);
        assert_eq!(install(&s, false).unwrap(), Installed::Bound);
        assert!(
            custom(&s).contains(
                "if command -v cosmic-ext-jotmark >/dev/null; then exec cosmic-ext-jotmark quick-note; fi"
            ),
            "{}",
            custom(&s)
        );
        assert!(custom(&s).contains("key: \"n\""), "{}", custom(&s));
        assert_eq!(state(&s).unwrap(), State::Ours);
        assert_eq!(install(&s, false).unwrap(), Installed::AlreadyBound);
        remove(&s).unwrap();
        assert!(!custom(&s).contains("Spawn"), "{}", custom(&s));
        assert!(!s.receipt.exists());
        assert_eq!(state(&s).unwrap(), State::Free);
    }

    #[test]
    fn a_key_in_use_is_refused_and_replace_can_be_undone() {
        let d = tempfile::tempdir().unwrap();
        let s = scratch(d.path());
        put(s.paths.user.join("custom"), THEIRS);
        assert!(matches!(install(&s, false).unwrap(), Installed::Refused(_)));
        assert_eq!(custom(&s), THEIRS);
        assert!(!s.receipt.exists());
        assert!(matches!(state(&s).unwrap(), State::Taken(_)));
        assert_eq!(install(&s, true).unwrap(), Installed::Bound);
        remove(&s).unwrap();
        assert_eq!(custom(&s), THEIRS);
    }

    #[test]
    fn a_key_in_cosmics_defaults_is_in_use() {
        let d = tempfile::tempdir().unwrap();
        let s = scratch(d.path());
        put(
            s.paths.system[0].join("defaults"),
            "{\n    (modifiers: [Super, Alt], key: \"n\"): System(Launcher),\n}\n",
        );
        assert!(matches!(install(&s, false).unwrap(), Installed::Refused(_)));
        assert!(custom(&s).is_empty());
    }

    #[test]
    fn a_path_install_is_still_recognized_and_other_commands_are_not() {
        let d = tempfile::tempdir().unwrap();
        let mut s = scratch(d.path());
        s.program = "/opt/tools/cosmic-ext-jotmark".into();
        install(&s, false).unwrap();
        fs::remove_file(&s.receipt).unwrap();
        assert_eq!(state(&s).unwrap(), State::Ours);
        put(
            s.paths.user.join("custom"),
            "{\n    (modifiers: [Super, Alt], key: \"n\"): Spawn(\"cosmic-ext-jotmark --vault /x\"),\n}\n",
        );
        assert!(matches!(state(&s).unwrap(), State::Taken(_)));
    }

    #[test]
    fn a_path_the_shell_would_split_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("with space");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(BINARY), "").unwrap();
        assert!(command_base(&dir.join(BINARY), &[]).is_err());
        let bin = d.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(BINARY), "").unwrap();
        let listed = bin.to_string_lossy().into_owned();
        assert_eq!(
            command_base(&bin.join(BINARY), &[listed.as_str()]).unwrap(),
            BINARY
        );
    }
}
