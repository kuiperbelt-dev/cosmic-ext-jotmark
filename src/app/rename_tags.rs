//! Renaming the open note (with its links and an undo) and editing its tags.

use std::time::Duration;

use cosmic::app::Task;
use cosmic::widget;
use cosmic::widget::toaster::Toast;

use super::extras::Untagged;
use super::{App, Message, Nav, log};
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
    /// The open note's file name without `.md`.
    pub fn open_stem(&self) -> Option<String> {
        let rel = self.open_rel()?;
        let name = rel.rsplit('/').next().unwrap_or(rel);
        Some(name.trim_end_matches(".md").to_string())
    }

    pub(super) fn rename_open(&mut self) -> Task<Message> {
        let (Some(stem), Some(rel)) = (self.open_stem(), self.open_rel().map(str::to_string))
        else {
            return Task::none();
        };
        self.popup = None;
        self.x.rename_of = rel;
        self.x.rename_input = Some(stem);
        self.x.rename_error = None;
        Task::batch([
            widget::text_input::focus(self.x.rename_id.clone()),
            widget::text_input::select_all(self.x.rename_id.clone()),
        ])
    }

    /// Takes the dialog down and gives the keyboard back to the note's text.
    pub(super) fn close_rename(&mut self) -> Task<Message> {
        self.x.rename_input = None;
        self.focus_editor()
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
        if self.vault.note(&rel).is_none() {
            return self.close_rename();
        }
        let showing = self.open_rel().map(str::to_string);
        match self.vault.rename(&rel, &name) {
            Ok(r) if r.old == r.new => self.close_rename(),
            Ok(r) => {
                let close = self.close_rename();
                let links = r.edits.len();
                log(&format!("note renamed, {links} notes rewritten"));
                self.refresh_list();
                match showing {
                    Some(s) if s != r.old => self.open_note(&s),
                    _ => self.open_note(&r.new),
                }
                self.x.rename_seq += 1;
                let n = self.x.rename_seq;
                // An older rename to this name no longer has a note of its own to move back.
                self.x.renames.retain(|(_, older)| older.new != r.new);
                self.x.renames.push((n, r));
                let toast = self
                    .toasts
                    .push(
                        Toast::new(fl!("renamed", count = links))
                            .action(fl!("trash-undo"), move |toast| {
                                Message::ToastUndo(toast, Box::new(Message::UndoRename(n)))
                            })
                            .duration(Duration::from_secs(8)),
                    )
                    .map(cosmic::Action::App);
                Task::batch([close, toast])
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.x.rename_error = Some(fl!("rename-taken"));
                Task::none()
            }
            Err(_) => {
                log("renaming failed");
                self.save_failed = true;
                self.close_rename()
            }
        }
    }

    pub(super) fn undo_rename(&mut self, n: u64) -> Task<Message> {
        let Some(i) = self.x.renames.iter().position(|(seq, _)| *seq == n) else {
            return Task::none();
        };
        let (_, r) = self.x.renames.remove(i);
        self.save_now();
        let showing = self.open_rel().map(str::to_string);
        match self.vault.undo_rename(&r) {
            Ok(skipped) => {
                log(&format!("rename undone, {skipped} notes left as they were"));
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
                log("undoing the rename failed");
                self.toasts
                    .push(Toast::new(fl!("rename-undo-failed")))
                    .map(cosmic::Action::App)
            }
        }
    }

    /// The open note's tags: those in its frontmatter (editable) and those only written as `#tag` in the text.
    pub fn open_tags(&self) -> (Vec<String>, Vec<String>) {
        let Some(o) = self.open.as_ref() else {
            return (Vec::new(), Vec::new());
        };
        let front = o.doc.tags();
        let inline = notes_core::markdown::inline_tags(&o.content.text())
            .into_iter()
            .filter(|t| !front.contains(t))
            .collect();
        (front, inline)
    }

    pub(super) fn toggle_tags(&mut self) -> Task<Message> {
        self.x.tags_open = !self.x.tags_open;
        if self.x.tags_open {
            widget::text_input::focus(self.x.tag_id.clone())
        } else {
            Task::none()
        }
    }

    fn set_tags(&mut self, tags: Vec<String>) {
        let Some(o) = self.open.as_mut() else { return };
        o.doc.set_tags(&tags);
        o.dirty = true;
        self.save_now();
    }

    pub(super) fn tag_add(&mut self) -> Task<Message> {
        let tag = clean_tag(&self.x.tag_input);
        self.x.tag_input.clear();
        if tag.is_empty() {
            return Task::none();
        }
        let mut tags = self.open_tags().0;
        if !tags.contains(&tag) {
            tags.push(tag);
            self.set_tags(tags);
        }
        Task::none()
    }

    pub(super) fn tag_remove(&mut self, tag: &str) -> Task<Message> {
        let mut tags = self.open_tags().0;
        let Some(at) = tags.iter().position(|t| t == tag) else {
            return Task::none();
        };
        tags.remove(at);
        let Some(o) = self.open.as_ref() else {
            return Task::none();
        };
        let (rel, before) = (o.rel.clone(), o.doc.front());
        self.set_tags(tags);
        let Some(after) = self.open.as_ref().map(|o| o.doc.front()) else {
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
        let Some(o) = self.open.as_mut() else {
            return self
                .toasts
                .push(Toast::new(fl!("tag-undo-failed")))
                .map(cosmic::Action::App);
        };
        // Put the lines back as they were written, unless the frontmatter has changed since.
        if o.doc.front() == u.after {
            o.doc.set_front(u.before);
            o.dirty = true;
            self.save_now();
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
        self.toasts
            .push(
                Toast::new(said)
                    .action(fl!("undo"), move |toast| {
                        Message::ToastUndo(toast, Box::new(undo.clone()))
                    })
                    .duration(Duration::from_secs(8)),
            )
            .map(cosmic::Action::App)
    }
}

#[cfg(test)]
mod tests {
    use super::clean_tag;

    #[test]
    fn a_typed_tag_loses_its_hash_spaces_and_brackets() {
        assert_eq!(clean_tag("  #Trip plans "), "Trip-plans");
        assert_eq!(clean_tag("[a,b]"), "ab");
        assert_eq!(clean_tag("##"), "");
        assert_eq!(clean_tag("-x-"), "x");
    }
}
