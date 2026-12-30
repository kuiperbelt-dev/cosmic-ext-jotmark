//! The person's own order of notes: the choice in the View menu, a drop, and the keys that move a note. The order
//! itself is a file in the notes folder ([`notes_core::order`]).

use std::path::PathBuf;

use cosmic::app::Task;
use cosmic::iced::widget::scrollable::AbsoluteOffset;
use cosmic_ext_log::warning;
use notes_core::{Note, Order};

use super::{App, Message, Nav, NoteDrag, write_config};

/// How far the page scrolls in one step of the edge's timer.
const SCROLL_STEP: f32 = 12.0;

impl App {
    /// Whether the notes on show can be put in another order: not in search results, Recently deleted or Conflicts.
    pub(crate) fn sortable(&self) -> bool {
        self.query.trim().is_empty() && !matches!(self.nav, Nav::Trash | Nav::Conflicts)
    }

    /// The order of the whole notes folder, with every note in it. A note that has none yet goes on top, newest
    /// first, and a folder without an order file starts from the order of Newest first.
    fn order(&mut self) -> Option<Order> {
        if !self.vault.is_there() || self.vault.is_empty() {
            return None;
        }
        let stored = Order::load(self.vault.root());
        let missing = stored.is_none();
        let mut order = stored.unwrap_or_default();
        let all = self.vault.list(&notes_core::Scope::All);
        if order.add_new(all.iter().map(|n| n.rel.as_str())) || missing {
            self.save_order(&order);
        }
        Some(order)
    }

    fn save_order(&self, order: &Order) {
        let _lock = notes_core::write_lock();
        if order.save(self.vault.root()).is_err() {
            warning!(
                "order-not-saved",
                "the order of the notes could not be saved"
            );
        }
    }

    /// The order to show `notes` in, when the person's own is chosen: pinned ones first, each group as it was put.
    pub(super) fn sort_listed(&mut self, scope: &notes_core::Scope) -> Option<Vec<String>> {
        if !self.config.my_order {
            return None;
        }
        let order = self.order()?;
        let places = order.places();
        let mut notes: Vec<&Note> = self.vault.list(scope);
        notes.sort_by_key(|n| (!n.pinned, places.get(n.rel.as_str()).copied()));
        Some(notes.into_iter().map(|n| n.rel.clone()).collect())
    }

    /// The path and text of each note at or below `paths`, when the order has places to keep.
    pub(super) fn bodies_at(&self, paths: &[PathBuf]) -> Vec<(String, String)> {
        if !self.vault.root().join(notes_core::order::FILE).exists() {
            return Vec::new();
        }
        let at: Vec<String> = paths.iter().filter_map(|p| self.vault.rel_of(p)).collect();
        let all = self.vault.list(&notes_core::Scope::All);
        all.into_iter()
            .filter(|n| {
                let below = |a: &String| n.rel.strip_prefix(a.as_str());
                at.iter()
                    .any(|a| below(a).is_some_and(|r| r.is_empty() || r.starts_with('/')))
            })
            .map(|n| (n.rel.clone(), n.body().to_string()))
            .collect()
    }

    /// A note that another program renamed or moved keeps its place: one that is gone and one that is new with
    /// the same text are one note.
    pub(super) fn follow_moves(&self, were: &[(String, String)], changed: &[String]) {
        let new = changed
            .iter()
            .filter(|rel| !were.iter().any(|(was, _)| was == *rel));
        let mut new: Vec<&Note> = new.filter_map(|rel| self.vault.note(rel)).collect();
        for (was, body) in were {
            if self.vault.note(was).is_some() || body.trim().is_empty() {
                continue;
            }
            if let Some(i) = new.iter().position(|n| n.body() == body) {
                self.vault.keep_place(was, &new.swap_remove(i).rel);
            }
        }
    }

    /// Chooses Newest first or My order, and remembers it.
    pub(super) fn set_order(&mut self, mine: bool) -> Task<Message> {
        if self.config.my_order == mine {
            return Task::none();
        }
        self.config.my_order = mine;
        write_config(&self.config, self.config_handle.as_ref());
        self.refresh_list();
        Task::batch([super::reveal_soon(), self.schedule_sync()])
    }

    /// Puts `rel` beside `target`, which switches to My order.
    fn move_beside(&mut self, rel: &str, target: &str, after: bool) -> Task<Message> {
        let Some(mut order) = self.order() else {
            return Task::none();
        };
        order.place(rel, target, after);
        self.save_order(&order);
        if !self.config.my_order {
            self.config.my_order = true;
            write_config(&self.config, self.config_handle.as_ref());
        }
        self.refresh_list();
        self.schedule_sync()
    }

    pub(super) fn drag_began(&mut self, rel: &str) {
        let pinned = self.vault.note(rel).map(|n| n.pinned);
        let dragged = pinned
            .filter(|_| self.sortable())
            .map(|p| (rel.to_string(), p));
        self.x.sort.borrow_mut().start(dragged);
    }

    pub(super) fn drag_ended(&mut self) {
        self.x.sort.borrow_mut().start(None);
        self.x.sort_edge = 0;
    }

    pub(super) fn sort_drop(&mut self, note: Option<NoteDrag>) -> Task<Message> {
        let at = self.x.sort.borrow().at.clone();
        self.drag_ended();
        match (note, at) {
            (Some(NoteDrag(rel)), Some((target, after))) => self.move_beside(&rel, &target, after),
            _ => Task::none(),
        }
    }

    /// Moves the selected note one place up or down among those on show, in My order.
    pub(super) fn move_selected(&mut self, down: bool) -> Task<Message> {
        if !self.config.my_order || !self.sortable() {
            return Task::none();
        }
        let Some(rel) = self.open_rel().map(str::to_string) else {
            return Task::none();
        };
        let pinned = |n: &str| self.vault.note(n).map(|n| n.pinned);
        let mut group = self.listed();
        let own = pinned(&rel);
        group.retain(|n| pinned(n) == own);
        let next = group.iter().position(|n| *n == rel).and_then(|i| {
            let j = if down { i + 1 } else { i.checked_sub(1)? };
            group.get(j).cloned()
        });
        let Some(target) = next else {
            return Task::none();
        };
        let save = self.move_beside(&rel, &target, down);
        Task::batch([save, super::reveal_soon()])
    }

    /// One step of scrolling while a dragged note is held at an edge of the page.
    pub(super) fn sort_scroll(&mut self) -> Task<Message> {
        let y = f32::from(self.x.sort_edge) * SCROLL_STEP;
        cosmic::iced::widget::operation::scroll_by(
            self.list_id.clone(),
            AbsoluteOffset { x: 0.0, y },
        )
    }
}

#[cfg(test)]
mod tests {
    use cosmic::Application;
    use cosmic::iced::{Point, Rectangle, Size};

    use super::super::tests::app;
    use super::super::{FolderMsg, Message, NoteDrag};

    #[test]
    fn a_dropped_note_lands_where_the_line_was_shown() {
        let (dir, mut app) = app();
        app.config.my_order = false;
        let rel = "Home/Paint colors.md";
        let _ = app.update(Message::Folder(FolderMsg::Dragged(rel.into())));
        let page = Rectangle::new(Point::ORIGIN, Size::new(300.0, 600.0));
        let row = |y| Rectangle::new(Point::new(0.0, y), Size::new(300.0, 60.0));
        // The lower half of the last row, and then the pinned note, which a drag does not cross into.
        let mut drag = app.x.sort.borrow_mut();
        drag.point = Point::new(10.0, 250.0);
        drag.claim("Garden/Plan.md", false, row(200.0), page);
        assert_eq!(drag.at, Some(("Garden/Plan.md".to_string(), true)));
        drop(drag);
        let _ = app.update(Message::SortDrop(Some(NoteDrag(rel.into()))));
        assert!(app.config.my_order);
        let listed = ["Home/Kitchen.md", "Garden/Plan.md", rel];
        assert_eq!(app.listed(), listed);
        let stored = std::fs::read_to_string(dir.path().join(".jotmark-order")).unwrap();
        assert_eq!(
            stored,
            "Home/Kitchen.md\nGarden/Plan.md\nHome/Paint colors.md\n"
        );

        let _ = app.update(Message::Folder(FolderMsg::Dragged(rel.into())));
        let mut drag = app.x.sort.borrow_mut();
        drag.point = Point::new(10.0, 10.0);
        drag.claim("Home/Kitchen.md", true, row(0.0), page);
        assert_eq!(drag.at, None);
        drop(drag);
        let _ = app.update(Message::SortDrop(Some(NoteDrag(rel.into()))));
        assert_eq!(app.listed(), listed);
    }
}
