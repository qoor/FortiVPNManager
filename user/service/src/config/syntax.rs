use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use fvm_user_protocol::ui::{ContentError, ContentErrorKind, Position};
use saphyr_parser::{Event, Marker, Parser, ScalarStyle, ScanError};

/// The document of config.yaml as nodes, as the YAML parser read it.
pub(super) struct Tree<'a> {
    nodes: Vec<Node<'a>>,
    root: Option<usize>,
}

pub(super) struct Node<'a> {
    pub kind: Kind<'a>,
    /// Where the node starts, at its anchor or tag if it has one. An alias is placed at the node it
    /// refers to.
    pub position: Position,
    /// Whether it has an anchor or is an alias.
    pub anchored: bool,
    /// Its tag with the handle resolved, such as `tag:yaml.org,2002:str` for `!!str`.
    pub tag: Option<String>,
}

pub(super) enum Kind<'a> {
    Scalar {
        text: Cow<'a, str>,
        style: ScalarStyle,
    },
    /// The places of its items in the tree.
    Sequence(Vec<usize>),
    /// The places of its keys and values in the tree, in file order.
    Mapping(Vec<(usize, usize)>),
    Alias,
}

impl<'a> Tree<'a> {
    /// The document's node; none for a file without one.
    pub(super) fn root(&self) -> Option<&Node<'a>> {
        self.root.map(|index| &self.nodes[index])
    }

    /// The node at `index`, a place a sequence or a mapping holds.
    pub(super) fn node(&self, index: usize) -> &Node<'a> {
        &self.nodes[index]
    }
}

/// A collection whose end has not come yet.
struct Open {
    index: usize,
    /// A mapping's key waiting for its value.
    key: Option<usize>,
}

/// Reads config.yaml's bytes into nodes. The text is UTF-8, after a byte order mark if it has
/// one, and holds only the characters YAML 1.1 and 1.2 read the same way.
///
/// # Errors
///
/// Returns the first rule the text breaks, with its place: bytes that are not UTF-8, a character
/// the file may not hold, a syntax error, a second document, an alias to no anchor, or a key
/// written twice in one mapping.
pub(super) fn parse(bytes: &[u8]) -> Result<Tree<'_>, ContentError> {
    build(text(bytes)?)
}

/// The text of a scalar node; none for any other node.
pub(super) fn scalar_text<'n>(node: &'n Node<'_>) -> Option<&'n str> {
    match &node.kind {
        Kind::Scalar { text, .. } => Some(text),
        Kind::Sequence(_) | Kind::Mapping(_) | Kind::Alias => None,
    }
}

/// The first character a string value may not hold: a control character, a line or paragraph
/// separator, a byte order mark or a noncharacter.
pub(super) fn disallowed_in_value(value: &str) -> Option<char> {
    value.chars().find(|&character| {
        let scalar = u32::from(character);
        character.is_control()
            || matches!(character, '\u{2028}' | '\u{2029}' | '\u{FEFF}')
            || (0xFDD0..=0xFDEF).contains(&scalar)
            || scalar & 0xFFFE == 0xFFFE
    })
}

/// The text of `bytes` without a leading byte order mark.
///
/// # Errors
///
/// Returns the place of the first byte that is not UTF-8, or of the first character the file may
/// not hold.
fn text(bytes: &[u8]) -> Result<&str, ContentError> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        let valid = bytes.utf8_chunks().next().map_or("", |chunk| chunk.valid());
        let mut cursor = Cursor::default();
        without_bom(valid)
            .chars()
            .for_each(|character| cursor.advance(character));
        return Err(ContentError {
            position: cursor.position(),
            kind: ContentErrorKind::InvalidUtf8,
        });
    };
    let text = without_bom(text);
    let mut cursor = Cursor::default();
    for character in text.chars() {
        if !readable(character) {
            return Err(ContentError {
                position: cursor.position(),
                kind: ContentErrorKind::DisallowedCharacter {
                    scalar: u32::from(character),
                },
            });
        }
        cursor.advance(character);
    }
    Ok(text)
}

fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{FEFF}').unwrap_or(text)
}

/// The printable characters of YAML 1.1, less NEL, LS and PS: YAML 1.1 reads those as line breaks
/// and YAML 1.2 as text, so a file holding them raw could be read two ways.
fn readable(character: char) -> bool {
    matches!(
        u32::from(character),
        0x09 | 0x0A | 0x0D | 0x20..=0x7E | 0xA0..=0x2027 | 0x202A..=0xD7FF | 0xE000..=0xFFFD | 0x10000..
    )
}

/// Counts lines the way the parser does: CR, LF and CRLF each end a line. NEL, LS and PS end one
/// too, which matters only for a byte that is not UTF-8 after one of them.
#[derive(Default)]
struct Cursor {
    line: usize,
    column: usize,
    after_cr: bool,
}

impl Cursor {
    fn position(&self) -> Position {
        Position {
            line: self.line + 1,
            column: self.column + 1,
        }
    }

    fn advance(&mut self, character: char) {
        match character {
            '\n' if self.after_cr => {}
            '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                self.line += 1;
                self.column = 0;
            }
            _ => self.column += 1,
        }
        self.after_cr = character == '\r';
    }
}

/// The parser's events as nodes, built without recursion, so that nesting costs no stack.
///
/// # Errors
///
/// Returns what makes the text unreadable as one document: a syntax error, a second document, an
/// alias to no anchor or a key written twice in one mapping.
fn build(text: &str) -> Result<Tree<'_>, ContentError> {
    let mut nodes: Vec<Node<'_>> = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let mut anchors: HashMap<usize, Position> = HashMap::new();
    let mut root = None;
    let mut documents = 0;
    for item in Parser::new_from_str(text) {
        let (event, span) = item.map_err(|error| scan_problem(&error))?;
        let position = marker_position(&span.start);
        let node = match event {
            Event::Nothing | Event::StreamStart | Event::DocumentEnd => continue,
            Event::StreamEnd => break,
            Event::DocumentStart(_) => {
                documents += 1;
                if documents > 1 {
                    return Err(ContentError {
                        position,
                        kind: ContentErrorKind::MultipleDocuments,
                    });
                }
                continue;
            }
            Event::SequenceStart(anchor, ref tag) | Event::MappingStart(anchor, ref tag) => {
                let kind = if matches!(event, Event::SequenceStart(..)) {
                    Kind::Sequence(Vec::new())
                } else {
                    Kind::Mapping(Vec::new())
                };
                if anchor != 0 {
                    anchors.insert(anchor, position);
                }
                open.push(Open {
                    index: nodes.len(),
                    key: None,
                });
                nodes.push(Node {
                    kind,
                    position,
                    anchored: anchor != 0,
                    tag: tag
                        .as_ref()
                        .map(|tag| format!("{}{}", tag.handle, tag.suffix)),
                });
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let closed = open
                    .pop()
                    .expect("the parser ends only collections it started");
                if let Kind::Mapping(pairs) = &nodes[closed.index].kind {
                    check_repeated_keys(&nodes, pairs)?;
                }
                closed.index
            }
            Event::Alias(anchor) => {
                nodes.push(Node {
                    kind: Kind::Alias,
                    position: anchors[&anchor],
                    anchored: true,
                    tag: None,
                });
                nodes.len() - 1
            }
            Event::Scalar(text, style, anchor, tag) => {
                if anchor != 0 {
                    anchors.insert(anchor, position);
                }
                nodes.push(Node {
                    kind: Kind::Scalar { text, style },
                    position,
                    anchored: anchor != 0,
                    tag: tag.map(|tag| format!("{}{}", tag.handle, tag.suffix)),
                });
                nodes.len() - 1
            }
        };
        let Some(parent) = open.last_mut() else {
            root = Some(node);
            continue;
        };
        match &mut nodes[parent.index].kind {
            Kind::Sequence(items) => items.push(node),
            Kind::Mapping(pairs) => match parent.key.take() {
                None => parent.key = Some(node),
                Some(key) => pairs.push((key, node)),
            },
            Kind::Scalar { .. } | Kind::Alias => unreachable!("only collections are open"),
        }
    }
    Ok(Tree { nodes, root })
}

/// A key written twice in one mapping: the alphabetically first such key, at its first
/// appearance. Keys are compared by their text alone, so `1` and `"1"` are the same key.
fn check_repeated_keys(nodes: &[Node<'_>], pairs: &[(usize, usize)]) -> Result<(), ContentError> {
    let mut first_seen: HashMap<&str, Position> = HashMap::new();
    let mut reported: Option<(&str, Position)> = None;
    for &(key, _) in pairs {
        let Some(text) = scalar_text(&nodes[key]) else {
            continue;
        };
        match first_seen.entry(text) {
            Entry::Vacant(entry) => {
                entry.insert(nodes[key].position);
            }
            Entry::Occupied(entry) => {
                if reported.is_none_or(|(chosen, _)| text < chosen) {
                    reported = Some((text, *entry.get()));
                }
            }
        }
    }
    match reported {
        Some((key, position)) => Err(ContentError {
            position,
            kind: ContentErrorKind::DuplicateKey {
                key: key.to_owned(),
            },
        }),
        None => Ok(()),
    }
}

fn scan_problem(error: &ScanError) -> ContentError {
    let kind = match error.info() {
        "while parsing node, found unknown anchor" => ContentErrorKind::AnchorOrAlias,
        info => ContentErrorKind::Syntax {
            problem: info.to_owned(),
        },
    };
    ContentError {
        position: marker_position(error.marker()),
        kind,
    }
}

/// Counted from 1, in Unicode scalar values.
fn marker_position(marker: &Marker) -> Position {
    Position {
        line: marker.line(),
        column: marker.col() + 1,
    }
}

#[cfg(test)]
mod tests;
