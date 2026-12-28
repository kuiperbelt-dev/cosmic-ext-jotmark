//! What a person sees of a page, as a list of blocks with their letters.

use super::dom::{Dom, Id, Node};
use crate::inline::{BOLD, CODE, HIGHLIGHT, ITALIC, Letter, Letters, Looks, STRUCK};
use crate::limit::Limit;
use crate::links::{turns_direction, written_address};
use crate::read::{Align, Item};

/// The deepest level of a list, and the most columns that a table is taken for.
const LEVELS: usize = 9;
const COLUMNS: usize = 60;
const LONGEST_ADDRESS: usize = 4000;
/// The bytes that an empty cell is written with.
const CELL: usize = 3;

#[derive(Clone, Debug, Default)]
pub(crate) struct Block {
    pub kind: Kind,
    pub letters: Letters,
    /// The quote that it is in.
    pub quote: Option<Id>,
    /// There is room between this and the block before.
    pub apart: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) enum Kind {
    #[default]
    Text,
    Heading(u8),
    Item(Item),
    /// Another line of the item before.
    More(usize),
    /// The language and the text.
    Code(String, String),
    Rule,
    Table(Table),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Table {
    pub rows: Vec<Vec<Letters>>,
    pub alignments: Vec<Align>,
}

/// What holds for the text in an element, from it and all around it.
#[derive(Clone, Copy, Debug, Default)]
struct Around {
    looks: Looks,
    link: Option<usize>,
    /// Spaces and new lines count.
    pre: bool,
    quote: Option<Id>,
    /// How many lists there are around.
    lists: usize,
    /// The number of the element `a` around, for the text of a picture in it.
    in_link: bool,
    /// The letters have no size. An element farther in can give them one again.
    no_size: bool,
}

struct Reader<'a> {
    dom: &'a Dom,
    limit: &'a Limit,
    out: Vec<Block>,
    /// The block that text goes into now, if one was begun.
    now: Option<Block>,
    /// The addresses that `Around::link` counts.
    links: Vec<String>,
    /// What the next block is.
    next: Kind,
    apart: bool,
    /// A space that counts only if a letter follows.
    space: bool,
    /// That space is one that stays beside others.
    hard: bool,
}

/// `None` for code out of an editor, whose colors say nothing and whose plain text is exact, and beyond the limit.
pub(crate) fn read(dom: &Dom, limit: &Limit) -> Option<Vec<Block>> {
    if is_code_of_editor(dom, Dom::ROOT) {
        return None;
    }
    let mut reader = Reader {
        dom,
        limit,
        out: Vec::new(),
        now: None,
        links: Vec::new(),
        next: Kind::Text,
        apart: false,
        space: false,
        hard: false,
    };
    reader.inside(Dom::ROOT, Around::default());
    reader.end_block();
    (!limit.is_over()).then_some(reader.out)
}

/// The first element that has text has it in a font of one width with its spaces kept.
fn is_code_of_editor(dom: &Dom, id: Id) -> bool {
    let font = dom.style(id, "font-family").unwrap_or_default();
    let spaces = dom.style(id, "white-space").unwrap_or_default();
    let mono = font.to_ascii_lowercase().contains("mono");
    if dom.name(id) != "pre" && mono && spaces.starts_with("pre") {
        return true;
    }
    let children = dom.children(id).iter().filter(|c| match dom.node(**c) {
        Node::Text(t) => !t.trim().is_empty(),
        Node::Element { .. } => !is_never_seen(dom, **c),
        Node::Other => false,
    });
    let mut children = children.copied();
    match (children.next(), children.next()) {
        (Some(only), None) => is_code_of_editor(dom, only),
        _ => false,
    }
}

fn is_never_seen(dom: &Dom, id: Id) -> bool {
    const NAMES: [&str; 26] = [
        "head", "title", "meta", "link", "style", "script", "noscript", "template", "svg",
        "iframe", "object", "embed", "video", "audio", "canvas", "map", "select", "button",
        "input", "progress", "meter", "datalist", "comment", "colgroup", "col", "dialog",
    ];
    NAMES.contains(&dom.name(id))
        || dom.attribute(id, "hidden").is_some()
        || dom.attribute(id, "aria-hidden") == Some("true")
        || dom
            .style(id, "display")
            .is_some_and(|d| d.starts_with("none"))
        || dom
            .style(id, "visibility")
            .is_some_and(|d| d.starts_with("hidden"))
        || is_ignored_by_word(dom, id)
        || dom.style(id, "opacity").is_some_and(is_zero)
        || ["left", "top", "text-indent"].iter().any(|side| {
            let place = dom.style(id, side).and_then(number);
            place.is_some_and(|p| p <= OFF_THE_PAGE)
        })
}

/// Word's own bullet or number, which stands beside the style that says the same.
fn is_ignored_by_word(dom: &Dom, id: Id) -> bool {
    let style = dom.style(id, "mso-list");
    style.is_some_and(|s| s.eq_ignore_ascii_case("ignore"))
}

/// A place that is farther to the left or up than this is not on the page.
const OFF_THE_PAGE: f32 = -900.0;

/// The number that a value begins with.
fn number(value: &str) -> Option<f32> {
    let is_part = |c: char| c.is_ascii_digit() || c == '.' || c == '-';
    let number = value.trim_start().split(|c| !is_part(c)).next();
    number.and_then(|n| n.parse().ok())
}

fn is_zero(value: &str) -> bool {
    number(value) == Some(0.0)
}

/// What the words of a picture of a formula begin with in Wikipedia.
const DISPLAY: &str = "{\\displaystyle";

/// A formula as someone would type it: its own TeX where the page has that, or else its signs with `^`, `_` and `/`
/// where they are above, below and over each other.
fn formula(dom: &Dom, id: Id) -> String {
    fn tex(dom: &Dom, id: Id) -> Option<String> {
        if dom.name(id) == "annotation" {
            let known = dom.attribute(id, "encoding");
            return known
                .is_none_or(|e| e.contains("tex"))
                .then(|| signs(dom, id));
        }
        dom.children(id).iter().find_map(|c| tex(dom, *c))
    }
    fn signs(dom: &Dom, id: Id) -> String {
        let all = |between: &[&str]| {
            let parts = dom.children(id).iter().filter(|c| match dom.node(**c) {
                Node::Text(t) => !t.trim().is_empty(),
                _ => true,
            });
            let mut out = String::new();
            for (i, c) in parts.enumerate() {
                let part = signs(dom, *c);
                if i > 0 {
                    out.push_str(between.get(i - 1).unwrap_or(&""));
                }
                let long = !between.is_empty() && part.chars().count() > 1;
                let plain = part.chars().all(char::is_alphanumeric);
                let group = long && !plain && !(part.starts_with('(') && part.ends_with(')'));
                out.push_str(&if group { format!("({part})") } else { part });
            }
            out
        };
        match dom.node(id) {
            Node::Text(t) => t.trim().to_string(),
            Node::Other => all(&[]),
            Node::Element { .. } => match dom.name(id) {
                "annotation-xml" => String::new(),
                "msup" | "mover" => all(&["^"]),
                "msub" | "munder" => all(&["_"]),
                "msubsup" | "munderover" => all(&["_", "^"]),
                "mfrac" => all(&["/"]),
                "msqrt" => format!("√({})", all(&[])),
                _ => all(&[]),
            },
        }
    }
    let own = tex(dom, id).or_else(|| dom.attribute(id, "alttext").map(str::to_string));
    let text = own.filter(|t| !t.trim().is_empty());
    text.unwrap_or_else(|| signs(dom, id)).trim().to_string()
}

/// Whether an element says that there is no room below it, or above it.
fn is_tight(dom: &Dom, id: Id, side: &str) -> bool {
    let room = dom.style(id, side).or(dom.style(id, "margin"));
    room.is_some_and(is_zero)
}

impl Reader<'_> {
    fn inside(&mut self, id: Id, around: Around) {
        for i in 0..self.dom.children(id).len() {
            self.node(self.dom.children(id)[i], around);
        }
    }

    fn node(&mut self, id: Id, mut around: Around) {
        if self.limit.count() {
            return;
        }
        match self.dom.node(id) {
            Node::Text(text) => return self.text(text, around),
            Node::Other => return self.inside(id, around),
            Node::Element { .. } => {}
        }
        let name = self.dom.name(id);
        if name == "input" && self.dom.attribute(id, "type") == Some("checkbox") {
            return self.check(self.dom.attribute(id, "checked").is_some());
        }
        if is_never_seen(self.dom, id) {
            return;
        }
        around.looks = self.looks(id, around.looks);
        if let Some(spaces) = self.dom.style(id, "white-space") {
            around.pre = spaces.starts_with("pre") && spaces != "pre-line";
        }
        if let Some(size) = self.dom.style(id, "font-size") {
            around.no_size = is_zero(size);
        }
        match name {
            "br" => self.new_line(around),
            "math" => self.text(&formula(self.dom, id), around),
            "img" => self.picture(id, around),
            "a" => self.link(id, around),
            "hr" => self.alone(Kind::Rule, around),
            "pre" => self.code(id, around),
            "table" => self.table(id, around),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                // Text in a heading is bold by itself.
                let bold = around.looks & !BOLD;
                let level = name.as_bytes()[1] - b'0';
                self.block(
                    id,
                    Kind::Heading(level),
                    true,
                    Around {
                        looks: bold,
                        ..around
                    },
                );
                self.apart = true;
            }
            "ul" | "ol" => self.list(id, name == "ol", around),
            // One without a list around it.
            "li" => self.item(
                id,
                None,
                Around {
                    lists: around.lists.max(1),
                    ..around
                },
            ),
            "blockquote" => {
                around.quote = around.quote.or(Some(id));
                self.block(id, Kind::Text, true, around);
                self.apart = true;
            }
            "p" if self.word_item(id, around) => {}
            "p" => {
                let apart = !is_tight(self.dom, id, "margin-bottom");
                self.block(id, Kind::Text, apart && around.lists == 0, around);
                self.apart |= apart && around.lists == 0;
            }
            "address" | "article" | "aside" | "body" | "center" | "dd" | "details" | "div"
            | "dl" | "dt" | "fieldset" | "figcaption" | "figure" | "footer" | "form" | "header"
            | "html" | "legend" | "main" | "nav" | "section" | "summary" | "caption" | "tr"
            | "thead" | "tbody" | "tfoot" => self.block(id, Kind::Text, false, around),
            "td" | "th" => {
                self.inside(id, around);
                self.space = true;
            }
            _ => self.inside(id, around),
        }
    }

    fn looks(&self, id: Id, mut looks: Looks) -> Looks {
        looks |= match self.dom.name(id) {
            "b" | "strong" => BOLD,
            "i" | "em" => ITALIC,
            "s" | "strike" | "del" => STRUCK,
            "mark" => HIGHLIGHT,
            "code" | "kbd" | "samp" | "tt" => CODE,
            _ => 0,
        };
        let mut set = |look: Looks, on: bool| {
            looks = if on { looks | look } else { looks & !look };
        };
        if let Some(weight) = self.dom.style(id, "font-weight") {
            let number = weight.parse().unwrap_or(400);
            set(BOLD, weight.starts_with("bold") || number >= 600);
        }
        if let Some(style) = self.dom.style(id, "font-style") {
            set(
                ITALIC,
                style.starts_with("italic") || style.starts_with("oblique"),
            );
        }
        for property in ["text-decoration", "text-decoration-line"] {
            let line = self.dom.style(id, property);
            if line.is_some_and(|l| l.contains("line-through")) {
                set(STRUCK, true);
            }
        }
        looks
    }

    // Letters

    /// The block that text goes into, begun if there is none.
    fn open(&mut self, around: Around) -> &mut Block {
        let (next, apart) = (&mut self.next, &mut self.apart);
        self.now.get_or_insert_with(|| Block {
            kind: std::mem::take(next),
            letters: Letters::default(),
            quote: around.quote,
            apart: std::mem::take(apart),
        })
    }

    fn letter(&mut self, c: char, around: Around) {
        self.limit.takes(c.len_utf8());
        let space = std::mem::take(&mut self.space);
        let block = self.open(around);
        if space && !block.letters.all.is_empty() {
            // It has the looks that are on both of its sides.
            let last = block
                .letters
                .all
                .last()
                .map_or((0, None), |l| (l.looks, l.link));
            let link = around.link.filter(|l| last.1 == Some(*l));
            let space = Letter::new(' ', last.0 & around.looks, link);
            block.letters.all.push(space);
        }
        block
            .letters
            .all
            .push(Letter::new(c, around.looks, around.link));
    }

    fn text(&mut self, text: &str, around: Around) {
        if around.no_size {
            return;
        }
        for c in text.chars() {
            if self.limit.count() {
                return;
            }
            match c {
                '\n' if around.pre => self.new_line(around),
                '\r' | '\u{200b}' | '\u{feff}' | '\u{ad}' | '\0' => {}
                c if turns_direction(c) => {}
                c if c.is_whitespace() => {
                    let stays = around.pre || c == '\u{a0}' || self.hard;
                    if stays && self.now.is_some() && self.space {
                        self.space = false;
                        self.open(around)
                            .letters
                            .all
                            .push(Letter::new(' ', 0, None));
                    }
                    (self.space, self.hard) = (true, c == '\u{a0}');
                }
                c if c.is_control() => {}
                '☐' | '☑' | '☒' if self.at_start_of_item() => self.check(c != '☐'),
                c => self.letter(c, around),
            }
        }
    }

    fn picture(&mut self, id: Id, around: Around) {
        let alt = self.dom.attribute(id, "alt").unwrap_or_default().trim();
        // A sign such as a smiley is a letter. Of other pictures nothing is taken, but for the words of one that is a link.
        let sign =
            !alt.is_empty() && alt.chars().count() <= 4 && alt.chars().all(|c| !c.is_ascii());
        let class = self.dom.attribute(id, "class").unwrap_or_default();
        let mut names = class.split_whitespace();
        let is_formula = names.any(|n| n == "latex" || n == "tex" || n.contains("math"));
        if is_formula || alt.starts_with(DISPLAY) {
            // Its words are the formula.
            let inner = alt.strip_prefix(DISPLAY).and_then(|a| a.strip_suffix('}'));
            self.text(inner.unwrap_or(alt).trim(), around);
        } else if sign || (around.in_link && !alt.is_empty()) {
            self.text(alt, around);
        }
    }

    fn link(&mut self, id: Id, mut around: Around) {
        let address = self.dom.attribute(id, "href").unwrap_or_default().trim();
        let scheme = address.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
        let known =
            scheme.is_some_and(|s| ["http", "https", "mailto", "tel"].contains(&s.as_str()));
        if known && address.len() <= LONGEST_ADDRESS {
            self.links.push(written_address(address));
            around.link = Some(self.links.len() - 1);
        }
        // The words of a picture count where there are no others.
        around.in_link = !self.has_text(id);
        self.inside(id, around);
    }

    fn has_text(&self, id: Id) -> bool {
        match self.dom.node(id) {
            Node::Text(t) => !t.trim().is_empty(),
            Node::Element { .. } if is_never_seen(self.dom, id) => false,
            _ => self.dom.children(id).iter().any(|c| self.has_text(*c)),
        }
    }

    // Blocks

    fn end_block(&mut self) {
        self.space = false;
        let Some(mut block) = self.now.take() else {
            return;
        };
        self.give_links(&mut block.letters);
        self.out.push(block);
    }

    /// The addresses that are in the letters, counted from the first one there. All letters of a link are together.
    fn give_links(&self, letters: &mut Letters) {
        let mut known: Vec<usize> = Vec::new();
        for l in &mut letters.all {
            if let Some(link) = &mut l.link {
                if known.last() != Some(link) {
                    known.push(*link);
                }
                *link = known.len() - 1;
            }
        }
        // A link over many lines has its address on each of them.
        let known = known.into_iter().map(|k| &self.links[k]);
        let short = known.take_while(|l| !self.limit.takes(l.len()));
        letters.links = short.cloned().collect();
    }

    fn block(&mut self, id: Id, kind: Kind, apart: bool, around: Around) {
        self.end_block();
        self.apart |= apart;
        // The first line of an item is in the element that comes first in it.
        let waits = matches!(self.next, Kind::Item(_));
        if !waits {
            self.next = kind.clone();
            if around.lists > 0 && matches!(kind, Kind::Text) {
                self.next = Kind::More(around.lists - 1);
            }
        }
        self.inside(id, around);
        self.end_block();
        if !waits || !matches!(self.next, Kind::Item(_)) {
            self.next = self.after(around);
        }
    }

    /// What text is that comes behind an element.
    fn after(&self, around: Around) -> Kind {
        match around.lists {
            0 => Kind::Text,
            n => Kind::More(n - 1),
        }
    }

    fn new_line(&mut self, around: Around) {
        if self.now.is_none() {
            // An empty line. One in an item that has no text yet is nothing.
            if !matches!(self.next, Kind::Item(_)) && !self.out.is_empty() {
                self.apart = true;
            }
            return;
        }
        if matches!(self.now.as_ref().map(|b| &b.kind), Some(Kind::Heading(_))) {
            self.space = true;
            return;
        }
        self.end_block();
        self.next = self.after(around);
    }

    fn alone(&mut self, kind: Kind, around: Around) {
        self.end_block();
        self.out.push(Block {
            kind,
            quote: around.quote,
            apart: true,
            ..Block::default()
        });
        self.apart = true;
        self.next = self.after(around);
    }

    fn list(&mut self, id: Id, numbered: bool, mut around: Around) {
        self.end_block();
        if around.lists == 0 {
            self.apart = true;
        }
        around.lists = (around.lists + 1).min(LEVELS + 1);
        // A list in a list, without an item between, belongs to the item before.
        let waiting = std::mem::take(&mut self.next);
        let start = self.dom.attribute(id, "start").and_then(|s| s.parse().ok());
        let mut number: u32 = start.unwrap_or(1);
        for c in self.dom.children(id) {
            if self.dom.name(*c) == "li" {
                if let Some(n) = self.dom.attribute(*c, "value").and_then(|v| v.parse().ok()) {
                    number = n;
                }
                self.item(*c, numbered.then_some(number), around);
                number = number.saturating_add(1);
            } else {
                self.node(*c, around);
            }
        }
        self.end_block();
        around.lists -= 1;
        self.next = if matches!(waiting, Kind::Item(_)) {
            waiting
        } else {
            self.after(around)
        };
        if around.lists == 0 {
            self.apart = true;
        }
    }

    fn item(&mut self, id: Id, number: Option<u32>, around: Around) {
        self.end_block();
        let checked = self.dom.attribute(id, "aria-checked").map(|c| c == "true");
        self.next = Kind::Item(Item {
            depth: around.lists - 1,
            number,
            check: checked,
        });
        self.inside(id, around);
        self.end_block();
        self.next = self.after(around);
    }

    /// A paragraph that Word means as an item of a list: its style names the level, and the bullet or number is text
    /// that is marked to be ignored.
    fn word_item(&mut self, id: Id, mut around: Around) -> bool {
        fn sign(dom: &Dom, id: Id) -> Option<String> {
            fn text(dom: &Dom, id: Id) -> String {
                match dom.node(id) {
                    Node::Text(t) => t.trim().to_string(),
                    _ => dom.children(id).iter().map(|c| text(dom, *c)).collect(),
                }
            }
            if is_ignored_by_word(dom, id) {
                return Some(text(dom, id));
            }
            dom.children(id).iter().find_map(|c| sign(dom, *c))
        }
        let style = self.dom.style(id, "mso-list").unwrap_or_default();
        let level = style
            .split_whitespace()
            .find_map(|w| w.strip_prefix("level"));
        let level = level.and_then(|l| l.parse::<usize>().ok());
        let Some(level) = level.filter(|_| around.lists == 0) else {
            return false;
        };
        let sign = sign(self.dom, id).unwrap_or_default();
        let number = sign.trim_end_matches(['.', ')']).parse().ok();
        around.lists = level.clamp(1, LEVELS + 1);
        self.item(id, number, around);
        self.next = Kind::Text;
        true
    }

    fn at_start_of_item(&self) -> bool {
        self.now.is_none() && matches!(self.next, Kind::Item(_))
    }

    fn check(&mut self, on: bool) {
        if self.now.is_none()
            && let Kind::Item(item) = &mut self.next
        {
            item.check = Some(on);
        }
    }

    fn code(&mut self, id: Id, around: Around) {
        fn gather(dom: &Dom, id: Id, out: &mut String) {
            match dom.node(id) {
                Node::Text(t) => out.push_str(t),
                Node::Element { .. } if dom.name(id) == "br" => out.push('\n'),
                Node::Element { .. } if is_never_seen(dom, id) => {}
                _ => dom.children(id).iter().for_each(|c| gather(dom, *c, out)),
            }
        }
        let mut text = String::new();
        gather(self.dom, id, &mut text);
        let text = text
            .replace("\r\n", "\n")
            .replace(['\r', '\u{a0}'], " ")
            .replace('\0', "");
        let text = text.trim_end().trim_start_matches('\n');
        let inner = self
            .dom
            .children(id)
            .iter()
            .find(|c| self.dom.name(**c) == "code");
        let classes = [Some(id), inner.copied()].into_iter().flatten();
        let mut classes = classes.filter_map(|i| self.dom.attribute(i, "class"));
        let language = classes.find_map(|c| {
            let name = c
                .split_whitespace()
                .find_map(|c| c.strip_prefix("language-").or(c.strip_prefix("lang-")));
            name.filter(|n| {
                n.len() < 20
                    && n.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+-#_".contains(c))
            })
        });
        let language = language.unwrap_or_default();
        self.end_block();
        // Some programs give each line a block of its own, without room between them.
        if is_tight(self.dom, id, "margin-top")
            && let Some(Block {
                kind: Kind::Code(known, before),
                ..
            }) = self.out.last_mut()
            && known == language
        {
            before.push('\n');
            before.push_str(text);
            return;
        }
        if text.is_empty() {
            return;
        }
        self.alone(Kind::Code(language.to_string(), text.to_string()), around);
    }

    // Tables

    fn table(&mut self, id: Id, around: Around) {
        let rows = self.rows(id);
        let columns = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let layout = self
            .dom
            .attribute(id, "role")
            .is_some_and(|r| r == "presentation" || r == "none")
            || self.dom.holds(
                id,
                &["table", "h1", "h2", "h3", "ul", "ol", "pre", "blockquote"],
                self.limit,
            )
            || columns > COLUMNS;
        if layout || columns < 2 {
            return self.block(id, Kind::Text, false, around);
        }
        let mut right = vec![(0, 0); columns];
        let mut center = vec![0; columns];
        let mut out: Vec<Vec<Letters>> = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            let mut cells = Vec::with_capacity(columns);
            for (c, cell) in row.iter().enumerate() {
                let Some(cell) = cell else {
                    cells.push(Letters::default());
                    continue;
                };
                let letters = self.cell(*cell, around);
                if i > 0 && !letters.all.is_empty() {
                    let align = self
                        .dom
                        .style(*cell, "text-align")
                        .or(self.dom.attribute(*cell, "align"));
                    right[c].1 += 1;
                    right[c].0 += usize::from(align == Some("right"));
                    center[c] += usize::from(align == Some("center"));
                }
                cells.push(letters);
            }
            out.push(cells);
        }
        let empty = |r: &Vec<Letters>| r.iter().all(|c| c.all.is_empty());
        let end = out.iter().rposition(|r| !empty(r)).map_or(0, |i| i + 1);
        out.truncate(end);
        let start = out.iter().position(|r| !empty(r)).unwrap_or(0);
        out.drain(..start);
        let last = out
            .iter()
            .filter_map(|r| r.iter().rposition(|c| !c.all.is_empty()))
            .max();
        let columns = last.map_or(0, |c| c + 1);
        out.iter_mut().for_each(|r| r.truncate(columns));
        // Only the first row says how many columns there are. The others end where their own cells do.
        let Some(head) = out.first_mut().filter(|_| columns > 0) else {
            return;
        };
        head.resize_with(columns, Letters::default);
        let alignments = (0..columns)
            .map(|c| match right[c] {
                (r, all) if all > 0 && r == all => Align::Right,
                (_, all) if all > 0 && center[c] == all => Align::Center,
                _ => Align::Left,
            })
            .collect();
        self.alone(
            Kind::Table(Table {
                rows: out,
                alignments,
            }),
            around,
        );
    }

    /// The cells of each row up to its last own one. One over several columns or rows has its text in the first and
    /// leaves the others empty. A row without a cell is not seen.
    fn rows(&self, table: Id) -> Vec<Vec<Option<Id>>> {
        fn gather(dom: &Dom, id: Id, out: &mut Vec<Id>) {
            for c in dom.children(id) {
                match dom.name(*c) {
                    "tr" => out.push(*c),
                    "thead" | "tbody" | "tfoot" => gather(dom, *c, out),
                    _ => {}
                }
            }
        }
        let mut rows = Vec::new();
        gather(self.dom, table, &mut rows);
        // How many rows each column is taken for by a cell farther up.
        let mut taken: Vec<usize> = Vec::new();
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            if self.limit.count() {
                break;
            }
            let mut cells: Vec<Option<Id>> = Vec::new();
            let pass = |cells: &mut Vec<Option<Id>>, taken: &mut Vec<usize>| {
                while taken.get(cells.len()).is_some_and(|t| *t > 0) {
                    taken[cells.len()] -= 1;
                    cells.push(None);
                    self.limit.takes(CELL);
                }
            };
            for cell in self.dom.children(row) {
                if !matches!(self.dom.name(*cell), "td" | "th") {
                    continue;
                }
                pass(&mut cells, &mut taken);
                // One more than a table may have is enough to know.
                if cells.len() > COLUMNS {
                    break;
                }
                let span = |name| {
                    let n = self
                        .dom
                        .attribute(*cell, name)
                        .and_then(|v| v.parse::<usize>().ok());
                    n.unwrap_or(1).clamp(1, 1000)
                };
                let (wide, tall) = (span("colspan").min(COLUMNS + 1), span("rowspan"));
                for i in 0..wide {
                    if taken.len() <= cells.len() {
                        taken.resize(cells.len() + 1, 0);
                    }
                    taken[cells.len()] = tall - 1;
                    cells.push((i == 0).then_some(*cell));
                    self.limit.takes(CELL);
                }
            }
            let own = cells.len();
            pass(&mut cells, &mut taken);
            cells.truncate(own);
            if own > 0 {
                out.push(cells);
            }
        }
        out
    }

    /// All text of a cell in one line.
    fn cell(&mut self, id: Id, around: Around) -> Letters {
        let mut inner = Reader {
            dom: self.dom,
            limit: self.limit,
            out: Vec::new(),
            now: None,
            links: std::mem::take(&mut self.links),
            next: Kind::Text,
            apart: false,
            space: false,
            hard: false,
        };
        let mut looks = inner.looks(id, around.looks);
        if self.dom.name(id) == "th" {
            looks = around.looks & !BOLD;
        }
        if !is_never_seen(self.dom, id) {
            inner.inside(
                id,
                Around {
                    looks,
                    lists: 0,
                    ..around
                },
            );
        }
        inner.end_block();
        self.links = std::mem::take(&mut inner.links);
        let mut all = Letters::default();
        for block in inner.out {
            if !all.all.is_empty() && !block.letters.all.is_empty() {
                all.all.push(Letter::new(' ', 0, None));
            }
            let before = all.links.len();
            all.links.extend(block.letters.links);
            all.all.extend(block.letters.all.into_iter().map(|mut l| {
                l.link = l.link.map(|n| n + before);
                l
            }));
        }
        all
    }
}
