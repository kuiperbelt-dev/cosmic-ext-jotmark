//! HTML from other programs as Markdown. The text comes from anywhere, so nothing in it is fetched or run, and there is a
//! limit to its size, to the time it may take and to what may come of it.

mod blocks;
mod dom;
mod write;

use crate::limit::Limit;
use crate::read::Syntax;

/// More than this is not read. A long page from a browser, which writes the look of each part into it, has about a tenth.
const MOST: usize = 4 << 20;

/// Markdown made from HTML.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FromHtml {
    pub markdown: String,
    /// It is more than words in a line, so it goes on lines of its own.
    pub lines: bool,
}

/// Reads headings, bold, slanted, struck and marked text, code, links, lists, quotes and tables. `None` where the HTML
/// says nothing that its plain text does not, where it is code from an editor, and where it is too large or takes too
/// long: then the plain text is the better one.
pub fn from_html(html: &[u8], syntax: &Syntax) -> Option<FromHtml> {
    read(html, syntax, &Limit::of_paste(std::time::Instant::now))
}

pub(crate) fn read(html: &[u8], syntax: &Syntax, limit: &Limit) -> Option<FromHtml> {
    if html.len() > MOST {
        return None;
    }
    let text = decoded(html);
    let dom = dom::Dom::read(&text, limit)?;
    let blocks = blocks::read(&dom, limit)?;
    write::write(blocks, syntax, limit)
}

/// Browsers write UTF-8; some programs write UTF-16 with a mark at its start.
fn decoded(html: &[u8]) -> String {
    let wide = |of: fn([u8; 2]) -> u16| {
        let all = html[2..].chunks_exact(2).map(|c| of([c[0], c[1]]));
        char::decode_utf16(all)
            .map(|c| c.unwrap_or('\u{fffd}'))
            .collect()
    };
    match html {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8_lossy(html).into_owned(),
    }
}

#[cfg(test)]
mod tests;
