//! Renaming the open note (with its links and an undo) and editing its tags.

use cosmic_ext_log::{debug, error};
use std::time::Duration;

use cosmic::app::Task;
use cosmic::widget;
use cosmic::widget::toaster::Toast;
use notes_core::folders::moved;

use super::extras::Untagged;
use super::unsaved::Why;
use super::{App, Message, Nav};
use crate::fl;

/// A tag as the user typed it, made safe for `#tag` and the `tags:` list: no leading `#`, no spaces or brackets.
pub fn clean_tag(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| !matches!(c, ',' | '[' | ']' | '"' | '\'' | '#'))
        .map(|c| if c.is_whitespace() { '-' } else { c })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Whether `typed` holds a name: something is left of it once it is made into a file name.
fn names_a_note(typed: &str) -> bool {
    let typed = typed.trim().trim_end_matches(".md");
    !typed.is_empty() && (typed == "Untitled" || notes_core::file_stem_for(typed) != "Untitled")
}

impl App {
    pub(super) fn rename_open(&mut self) -> Task<Message> {
        // What was just typed can be the title, and the file gets its name from that now, not while the dialog is up.
        self.save_now();
        self.name_left();
        let Some(rel) = self.open_rel().map(str::to_string) else {
            return Task::none();
        };
        let Some(name) = self.vault.name_to_edit(&rel) else {
            return Task::none();
        };
        self.popup = None;
        self.x.rename_of = rel;
        self.x.rename_input = Some(name);
        self.x.rename_error = None;
        Task::batch([
            widget::text_input::focus(self.x.rename_id.clone()),
            widget::text_input::select_all(self.x.rename_id.clone()),
        ])
    }

    pub(super) fn rename_submit(&mut self) -> Task<Message> {
        let Some(name) = self.x.rename_input.clone() else {
            return Task::none();
        };
        if !names_a_note(&name) {
            self.x.rename_error = Some(fl!("rename-empty"));
            return Task::none();
        }
        self.save_now();
        // The note the dialog was opened for, which need not be the open one any more.
        let rel = self.x.rename_of.clone();
        let shown = self.vault.name_to_edit(&rel);
        if shown.is_none_or(|n| n == name.trim()) {
            self.x.rename_input = None;
            return Task::none();
        }
        let showing = self.open_rel().map(str::to_string);
        match self.vault.rename(&rel, &name) {
            Ok(r) if r.old == r.new && r.edits.is_empty() => {
                self.x.rename_input = None;
                Task::none()
            }
            Ok(r) => {
                self.x.rename_input = None;
                let links = r.edits.len();
                debug!("notes", "note renamed, {links} notes rewritten");
                self.desk.moved(&r.old, &r.new);
                let showing = showing.map(|s| moved(&s, &r.old, &r.new));
                self.refresh_list();
                match showing {
                    Some(s) if s != r.new => self.open_note(&s),
                    _ => self.open_note(&r.new),
                }
                self.x.rename_seq += 1;
                let n = self.x.rename_seq;
                // An older rename to this name no longer has a note of its own to move back.
                self.x.renames.retain(|(_, older)| older.new != r.new);
                self.x.renames.push((n, r));
                self.timed_toast(
                    Toast::new(fl!("renamed", count = links))
                        .action(fl!("trash-undo"), move |toast| {
                            Message::ToastUndo(toast, Box::new(Message::UndoRename(n)))
                        })
                        .duration(Duration::from_secs(8)),
                )
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.x.rename_error = Some(fl!("rename-taken"));
                Task::none()
            }
            Err(e) => {
                error!("rename-failed", "renaming failed");
                self.x.rename_input = None;
                self.say_refused(&Why::of(&e))
            }
        }
    }

    pub(super) fn undo_rename(&mut self, n: u64) -> Task<Message> {
        // Saving can name the file, which the rename then follows.
        self.save_now();
        let Some(i) = self.x.renames.iter().position(|(seq, _)| *seq == n) else {
            return Task::none();
        };
        let (_, r) = self.x.renames.remove(i);
        let showing = self.open_rel().map(str::to_string);
        match self.vault.undo_rename(&r) {
            Ok(skipped) => {
                debug!("notes", "rename undone, {skipped} notes left as they were");
                self.desk.moved(&r.new, &r.old);
                self.refresh_list();
                let back = match showing {
                    Some(s) if s == r.new => r.old.clone(),
                    Some(s) => s,
                    None => r.old.clone(),
                };
                self.open_note(&back);
                Task::none()
            }
            Err(_) => {
                error!("rename-failed", "undoing the rename failed");
                self.timed_toast(Toast::new(fl!("rename-undo-failed")))
            }
        }
    }

    /// The open note's tags: those in its frontmatter (editable) and those only written as `#tag` in the text.
    pub fn open_tags(&self) -> (Vec<String>, Vec<String>) {
        let Some(o) = self.desk.get() else {
            return (Vec::new(), Vec::new());
        };
        let front = o.doc.tags();
        let inline = notes_core::markdown::inline_tags(&o.text.body())
            .into_iter()
            .filter(|t| !front.contains(t))
            .collect();
        (front, inline)
    }

    pub(super) fn toggle_tags(&mut self) -> Task<Message> {
        self.x.colors_open = false;
        self.x.tags_open = !self.x.tags_open;
        if self.x.tags_open {
            widget::text_input::focus(self.x.tag_id.clone())
        } else {
            Task::none()
        }
    }

    /// The dialog for the tags of the marked note, which stays closed.
    pub(super) fn ask_tags(&mut self) -> Task<Message> {
        if self.desk.get().is_none() {
            return Task::none();
        }
        self.x.tags_open = false;
        self.x.colors_open = false;
        self.x.tag_input.clear();
        let mut all: Vec<String> = self.vault.tags().into_iter().map(|(t, _)| t).collect();
        all.sort();
        self.x.tags_ask = Some(all);
        super::dialogs::focus_dialog()
    }

    pub(super) fn tag_switch(&mut self, tag: String) {
        let mut tags = self.tags_to_change();
        match tags.iter().position(|t| *t == tag) {
            Some(at) => drop(tags.remove(at)),
            None => tags.push(tag),
        }
        self.set_tags(tags);
    }

    /// The open note's own tags, for a change to them. Those that were just typed as frontmatter count.
    fn tags_to_change(&mut self) -> Vec<String> {
        let Some(o) = self.desk.get_mut() else {
            return Vec::new();
        };
        o.read_front();
        o.doc.tags()
    }

    fn set_tags(&mut self, tags: Vec<String>) {
        let Some(o) = self.desk.get_mut() else { return };
        o.doc.set_tags(&tags);
        self.save_marks();
    }

    pub(super) fn tag_add(&mut self) -> Task<Message> {
        let tag = clean_tag(&self.x.tag_input);
        self.x.tag_input.clear();
        if tag.is_empty() {
            // Enter in the empty field of the dialog is its button.
            self.x.tags_ask = None;
            return Task::none();
        }
        let mut tags = self.tags_to_change();
        if !tags.contains(&tag) {
            tags.push(tag);
            self.set_tags(tags);
        }
        Task::none()
    }

    pub(super) fn tag_remove(&mut self, tag: &str) -> Task<Message> {
        let mut tags = self.tags_to_change();
        let Some(at) = tags.iter().position(|t| t == tag) else {
            return Task::none();
        };
        tags.remove(at);
        let Some(o) = self.desk.get() else {
            return Task::none();
        };
        let (rel, before) = (o.rel.clone(), o.doc.front());
        self.set_tags(tags);
        let Some(after) = self.desk.get().map(|o| o.doc.front()) else {
            return Task::none();
        };
        self.x.undo_seq += 1;
        let n = self.x.undo_seq;
        self.x.untagged.push((
            n,
            Untagged {
                rel,
                tag: tag.to_string(),
                at,
                before,
                after,
            },
        ));
        self.offer_undo(fl!("tag-removed"), Message::UndoTag(n))
    }

    pub(super) fn undo_tag(&mut self, n: u64) -> Task<Message> {
        let Some(i) = self.x.untagged.iter().position(|(seq, _)| *seq == n) else {
            return Task::none();
        };
        let (_, u) = self.x.untagged.remove(i);
        if self.open_rel() != Some(u.rel.as_str()) {
            self.save_now();
            self.nav = Nav::All;
            self.query.clear();
            self.refresh_list();
            self.open_note(&u.rel);
        }
        let Some(o) = self.desk.get_mut() else {
            return self.timed_toast(Toast::new(fl!("tag-undo-failed")));
        };
        // Put the lines back as they were written, unless the frontmatter has changed since.
        if o.doc.front() == u.after {
            o.doc.set_front(u.before);
            self.save_marks();
        } else {
            let mut tags = o.doc.tags();
            if !tags.contains(&u.tag) {
                tags.insert(u.at.min(tags.len()), u.tag);
                self.set_tags(tags);
            }
        }
        Task::none()
    }

    /// A toast that says what was done, with Undo.
    pub(super) fn offer_undo(&mut self, said: String, undo: Message) -> Task<Message> {
        // Ctrl+Z is not for an earlier delete or move any more.
        self.x.last = None;
        self.timed_toast(
            Toast::new(said)
                .action(fl!("undo"), move |toast| {
                    Message::ToastUndo(toast, Box::new(undo.clone()))
                })
                .duration(Duration::from_secs(8)),
        )
    }
}
