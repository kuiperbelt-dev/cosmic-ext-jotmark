//! What several test programs need.

use markdown_text::{Document, Pos};

/// A document that shows the signs at the caret, which is before the first byte.
pub fn signs(mut d: Document) -> Document {
    d.set_signs_at_caret(true);
    d.move_to(Pos::default());
    d
}
