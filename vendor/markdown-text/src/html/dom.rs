//! The tree that html5ever makes of a text, as plain nodes in one list.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};

use html5ever::interface::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{Attribute, LocalName, Namespace, ParseOpts, QualName, ns, parse_document};

use crate::limit::Limit;

/// The parser gets the text in parts of this many bytes, with a look at the limits after each.
const PART: usize = 256;
const MOST_NODES: usize = 400_000;
/// Text within more elements than this is not from a page that someone reads.
const DEEPEST: usize = 400;

pub(crate) type Id = usize;

#[derive(Debug)]
pub(crate) enum Node {
    Element {
        name: QualName,
        attributes: Vec<Attribute>,
    },
    Text(String),
    /// The document, comments and the like.
    Other,
}

#[derive(Debug)]
struct Place {
    node: Node,
    parent: Option<Id>,
    children: Vec<Id>,
    depth: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Dom {
    all: Vec<Place>,
}

impl Dom {
    /// `None` when the text goes over a limit.
    pub fn read(html: &str, limit: &Limit) -> Option<Self> {
        let sink = Sink::default();
        sink.make(Node::Other);
        let mut parser = parse_document(sink, ParseOpts::default());
        let mut rest = html;
        while !rest.is_empty() {
            let (part, after) = rest.split_at(rest.ceil_char_boundary(PART.min(rest.len())));
            parser.process(StrTendril::from(part));
            rest = after;
            let sink = &parser.tokenizer.sink.sink;
            let many = sink.dom.borrow().all.len() > MOST_NODES;
            if many || sink.too_deep.get() || limit.is_over() {
                return None;
            }
        }
        Some(parser.finish())
    }

    pub const ROOT: Id = 0;

    pub fn node(&self, id: Id) -> &Node {
        &self.all[id].node
    }

    pub fn children(&self, id: Id) -> &[Id] {
        &self.all[id].children
    }

    /// The name of an element.
    pub fn name(&self, id: Id) -> &str {
        match self.node(id) {
            Node::Element { name, .. } => &name.local,
            _ => "",
        }
    }

    pub fn attribute(&self, id: Id, name: &str) -> Option<&str> {
        let Node::Element { attributes, .. } = self.node(id) else {
            return None;
        };
        let found = attributes.iter().find(|a| &*a.name.local == name)?;
        Some(&found.value)
    }

    /// The value of a property in an element's own `style`.
    pub fn style(&self, id: Id, property: &str) -> Option<&str> {
        let all = self.attribute(id, "style")?.split(';');
        let mut found = all.filter_map(|p| p.split_once(':'));
        found
            .rfind(|(name, _)| name.trim().eq_ignore_ascii_case(property))
            .map(|(_, value)| value.trim())
    }

    /// Whether an element with one of these names is anywhere below.
    pub fn holds(&self, id: Id, names: &[&str], limit: &Limit) -> bool {
        let below = |c: &Id| {
            limit.count() || names.contains(&self.name(*c)) || self.holds(*c, names, limit)
        };
        self.children(id).iter().any(below)
    }
}

#[derive(Default)]
struct Sink {
    dom: RefCell<Dom>,
    too_deep: Cell<bool>,
}

impl Sink {
    fn make(&self, node: Node) -> Id {
        let all = &mut self.dom.borrow_mut().all;
        all.push(Place {
            node,
            parent: None,
            children: Vec::new(),
            depth: 0,
        });
        all.len() - 1
    }

    fn put(&self, parent: Id, before: Option<Id>, child: NodeOrText<Id>) {
        let child = match child {
            NodeOrText::AppendNode(id) => id,
            NodeOrText::AppendText(text) => {
                let last = {
                    let all = &self.dom.borrow().all;
                    let list = &all[parent].children;
                    let end = before.and_then(|b| list.iter().rposition(|c| *c == b));
                    let end = end.unwrap_or(list.len());
                    end.checked_sub(1).map(|i| list[i])
                };
                if let Some(id) = last
                    && let Node::Text(t) = &mut self.dom.borrow_mut().all[id].node
                {
                    t.push_str(&text);
                    return;
                }
                self.make(Node::Text(text.to_string()))
            }
        };
        self.remove_from_parent(&child);
        let all = &mut self.dom.borrow_mut().all;
        let depth = all[parent].depth + 1;
        self.too_deep.set(self.too_deep.get() || depth > DEEPEST);
        all[child].parent = Some(parent);
        all[child].depth = depth;
        let list = &mut all[parent].children;
        let at = before.and_then(|b| list.iter().rposition(|c| *c == b));
        list.insert(at.unwrap_or(list.len()), child);
    }
}

/// The name of an element, apart from the list that it is in.
#[derive(Debug)]
struct Name(Namespace, LocalName);

impl html5ever::interface::ElemName for Name {
    fn ns(&self) -> &Namespace {
        &self.0
    }

    fn local_name(&self) -> &LocalName {
        &self.1
    }
}

impl TreeSink for Sink {
    type Handle = Id;
    type Output = Dom;
    type ElemName<'a> = Name;

    fn finish(self) -> Dom {
        self.dom.into_inner()
    }

    fn parse_error(&self, _: Cow<'static, str>) {}

    fn get_document(&self) -> Id {
        Dom::ROOT
    }

    fn elem_name(&self, id: &Id) -> Name {
        match &self.dom.borrow().all[*id].node {
            Node::Element { name, .. } => Name(name.ns.clone(), name.local.clone()),
            _ => Name(ns!(), LocalName::from("")),
        }
    }

    fn create_element(&self, name: QualName, attributes: Vec<Attribute>, _: ElementFlags) -> Id {
        self.make(Node::Element { name, attributes })
    }

    fn create_comment(&self, _: StrTendril) -> Id {
        self.make(Node::Other)
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Id {
        self.make(Node::Other)
    }

    fn append(&self, parent: &Id, child: NodeOrText<Id>) {
        self.put(*parent, None, child);
    }

    fn append_based_on_parent_node(&self, element: &Id, previous: &Id, child: NodeOrText<Id>) {
        let parent = self.dom.borrow().all[*element].parent;
        match parent {
            Some(p) => self.put(p, Some(*element), child),
            None => self.put(*previous, None, child),
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    /// What is in a template is not on the page. It is put into a node of its own.
    fn get_template_contents(&self, _: &Id) -> Id {
        self.make(Node::Other)
    }

    fn same_node(&self, a: &Id, b: &Id) -> bool {
        a == b
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Id, child: NodeOrText<Id>) {
        let parent = self.dom.borrow().all[*sibling].parent;
        if let Some(p) = parent {
            self.put(p, Some(*sibling), child);
        }
    }

    fn add_attrs_if_missing(&self, id: &Id, more: Vec<Attribute>) {
        if let Node::Element { attributes, .. } = &mut self.dom.borrow_mut().all[*id].node {
            for a in more {
                if attributes.iter().all(|b| b.name != a.name) {
                    attributes.push(a);
                }
            }
        }
    }

    fn remove_from_parent(&self, id: &Id) {
        let all = &mut self.dom.borrow_mut().all;
        if let Some(p) = all[*id].parent.take() {
            all[p].children.retain(|c| c != id);
        }
    }

    fn reparent_children(&self, from: &Id, to: &Id) {
        let children = std::mem::take(&mut self.dom.borrow_mut().all[*from].children);
        for c in children {
            self.dom.borrow_mut().all[c].parent = None;
            self.put(*to, None, NodeOrText::AppendNode(c));
        }
    }
}
