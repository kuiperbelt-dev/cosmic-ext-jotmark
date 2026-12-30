//! Coloring the open note, and the person's own colors.

use cosmic::app::Task;
use cosmic::iced::Color;
use cosmic::widget::color_picker::{ColorPickerModel, ColorPickerUpdate};
use notes_core::NoteColor;

use super::{App, Message, write_config};
use crate::colors::{ColorMsg, OWN};
use crate::fl;

impl App {
    pub(crate) fn open_color(&self) -> Option<NoteColor> {
        self.desk.get()?.doc.color()
    }

    /// The person's own colors, the first made first.
    pub(crate) fn own_colors(&self) -> Vec<NoteColor> {
        let own = self.config.own_colors.iter();
        own.filter_map(|c| NoteColor::read(c)).collect()
    }

    pub(super) fn on_color(&mut self, message: ColorMsg) -> Task<Message> {
        match message {
            ColorMsg::Strip => {
                self.x.tags_open = false;
                self.x.colors_open = !self.x.colors_open;
            }
            ColorMsg::Set(color) => self.set_color(color),
            ColorMsg::New => {
                let start = Color::from_rgb8(0x8a, 0x5c, 0xf0);
                self.x.picker = Some(ColorPickerModel::new(
                    fl!("color-hex"),
                    fl!("color-rgb"),
                    None,
                    Some(start),
                ));
                return super::dialogs::focus_dialog();
            }
            ColorMsg::Picker(u) => {
                if let Some(picker) = self.x.picker.as_mut() {
                    return picker.update(u);
                }
            }
            ColorMsg::Add => {
                let Some(mut picker) = self.x.picker.take() else {
                    return Task::none();
                };
                let _: Task<Message> = picker.update(ColorPickerUpdate::AppliedColor);
                if let Some(chosen) = picker.get_applied_color() {
                    let [r, g, b, _] = chosen.into_rgba8();
                    let color = NoteColor::Own([r, g, b]);
                    self.keep_own(color);
                    self.set_color(Some(color));
                }
            }
            ColorMsg::Cancel => self.x.picker = None,
        }
        Task::none()
    }

    fn set_color(&mut self, color: Option<NoteColor>) {
        self.x.colors_open = false;
        let Some(o) = self.desk.get_mut() else { return };
        o.read_front();
        if o.doc.color() != color {
            o.doc.set_color(color);
            o.dirty = true;
            self.save_now();
        }
    }

    /// Gives `color` a place among the person's own. When all are taken, the oldest goes; notes keep theirs.
    fn keep_own(&mut self, color: NoteColor) {
        let own = &mut self.config.own_colors;
        let text = color.to_string();
        if own.contains(&text) {
            return;
        }
        own.push(text);
        let over = own.len().saturating_sub(OWN);
        own.drain(..over);
        write_config(&self.config, self.config_handle.as_ref());
    }
}
