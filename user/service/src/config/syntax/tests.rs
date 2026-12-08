use super::*;

fn at(line: usize, column: usize) -> Position {
    Position { line, column }
}

fn tree(text: &str) -> Tree<'_> {
    match parse(text.as_bytes()) {
        Ok(tree) => tree,
        Err(error) => panic!("{text:?} did not parse: {error:?}"),
    }
}

fn error(bytes: &[u8]) -> ContentError {
    match parse(bytes) {
        Ok(_) => panic!("{bytes:?} parsed"),
        Err(error) => error,
    }
}

/// The value of `path` in the mappings from the root down.
fn value<'t, 'a>(tree: &'t Tree<'a>, path: &[&str]) -> &'t Node<'a> {
    let mut node = tree.root().expect("a document");
    for name in path {
        let Kind::Mapping(pairs) = &node.kind else {
            panic!("{name} is not in a mapping");
        };
        let &(_, value) = pairs
            .iter()
            .find(|&&(key, _)| scalar_text(tree.node(key)) == Some(*name))
            .unwrap_or_else(|| panic!("no {name}"));
        node = tree.node(value);
    }
    node
}

#[test]
fn a_document_becomes_nodes_with_their_positions() {
    let tree = tree("vpn:\n  host: gw\n  pins: [a, 'b']\n");
    let host = value(&tree, &["vpn", "host"]);
    assert_eq!(scalar_text(host), Some("gw"));
    assert_eq!(host.position, at(2, 9));
    assert!(!host.anchored);
    assert_eq!(host.tag, None);
    let pins = value(&tree, &["vpn", "pins"]);
    let Kind::Sequence(items) = &pins.kind else {
        panic!("pins are not a sequence");
    };
    let items: Vec<_> = items
        .iter()
        .map(|&item| {
            let item = tree.node(item);
            let Kind::Scalar { style, .. } = item.kind else {
                panic!("an item is not a scalar");
            };
            (scalar_text(item), style, item.position)
        })
        .collect();
    assert_eq!(
        items,
        [
            (Some("a"), ScalarStyle::Plain, at(3, 10)),
            (Some("b"), ScalarStyle::SingleQuoted, at(3, 13)),
        ]
    );
    assert_eq!(scalar_text(pins), None);
}

#[test]
fn a_file_without_a_document_has_no_root() {
    for text in ["", "\n\n", "# only a comment\n"] {
        assert!(tree(text).root().is_none(), "{text:?}");
    }
}

#[test]
fn a_leading_bom_and_crlf_line_ends_do_not_move_positions() {
    let tree_after_bom = tree("\u{FEFF}vpn:\n  port: 0443\n");
    assert_eq!(value(&tree_after_bom, &["vpn", "port"]).position, at(2, 9));
    let tree_with_crlf = tree("vpn:\r\n  host: gw\r\n  port: 0443\r\n");
    assert_eq!(value(&tree_with_crlf, &["vpn", "port"]).position, at(3, 9));
}

#[test]
fn an_alias_is_placed_at_its_anchor() {
    let tree = tree("base: &p 8443\nvpn:\n  port: *p\n");
    let base = value(&tree, &["base"]);
    assert!(base.anchored);
    assert_eq!(base.position, at(1, 7));
    let port = value(&tree, &["vpn", "port"]);
    assert!(matches!(port.kind, Kind::Alias));
    assert!(port.anchored);
    assert_eq!(port.position, at(1, 7));
}

#[test]
fn a_tag_is_kept_with_its_handle_resolved() {
    let tree = tree("vpn:\n  host: !!str gw\n  port: !custom 1\n");
    let host = value(&tree, &["vpn", "host"]);
    assert_eq!(host.tag.as_deref(), Some("tag:yaml.org,2002:str"));
    assert_eq!(host.position, at(2, 9));
    assert_eq!(
        value(&tree, &["vpn", "port"]).tag.as_deref(),
        Some("!custom")
    );
}

#[test]
fn deep_block_nesting_reads() {
    let text = format!("notes:\n{}x\n", "- ".repeat(1_200));
    assert!(tree(&text).root().is_some());
}

#[test]
fn bytes_that_are_not_utf8_are_located() {
    let mut bytes = b"vpn:\n  host: \"a".to_vec();
    bytes.push(0xFF);
    bytes.extend(b"b\"\n");
    assert_eq!(
        error(&bytes),
        ContentError {
            position: at(2, 11),
            kind: ContentErrorKind::InvalidUtf8,
        }
    );
    let mut truncated = "# \u{D55C}\u{AE00}".as_bytes().to_vec();
    truncated.extend([0xED, 0x95]);
    assert_eq!(error(&truncated).position, at(1, 5));
    let mut after_bom = "\u{FEFF}a".as_bytes().to_vec();
    after_bom.push(0xFF);
    assert_eq!(error(&after_bom).position, at(1, 2));
    assert_eq!(
        error(&[0x61, 0x3A, 0x20, 0xED, 0xA0, 0x80]).kind,
        ContentErrorKind::InvalidUtf8
    );
}

#[test]
fn raw_characters_the_file_may_not_hold_are_located() {
    for (text, scalar, position) in [
        ("vpn:\n  host: a\u{01}b\n", 0x01, at(2, 10)),
        ("# comment\u{7F}\nvpn: {}\n", 0x7F, at(1, 10)),
        ("# \u{D55C}\u{AE00}\u{01}\n", 0x01, at(1, 5)),
        ("vpn: {}\r\n# \u{00}\r\n", 0x00, at(2, 3)),
        ("vpn:\n  host: \"a\u{80}\"\n", 0x80, at(2, 11)),
        ("vpn:\n  username: x\u{FFFE}\n", 0xFFFE, at(2, 14)),
        ("vpn:\n  username: e\u{301}\u{1B}\n", 0x1B, at(2, 15)),
    ] {
        assert_eq!(
            error(text.as_bytes()),
            ContentError {
                position,
                kind: ContentErrorKind::DisallowedCharacter { scalar },
            },
            "{text:?}"
        );
    }
}

#[test]
fn raw_next_line_and_separators_are_refused() {
    for (raw, scalar) in [("\u{85}", 0x85), ("\u{2028}", 0x2028), ("\u{2029}", 0x2029)] {
        assert_eq!(
            error(format!("vpn:\n  username: a{raw}b\n").as_bytes()),
            ContentError {
                position: at(2, 14),
                kind: ContentErrorKind::DisallowedCharacter { scalar },
            }
        );
    }
}

#[test]
fn syntax_errors_carry_line_and_column() {
    for (text, position) in [
        ("vpn:\n  port: [1, 2\n", at(3, 1)),
        ("vpn:\n\tport: 1\n", at(2, 2)),
        ("vpn:\n  host: \"unterminated\n", at(2, 9)),
        ("vpn:\n  host: a\n port: 1\n", at(3, 2)),
        ("vpn: {host: a\n", at(2, 1)),
        ("vpn:\n  host: a: b\n", at(2, 10)),
    ] {
        let error = error(text.as_bytes());
        assert!(
            matches!(error.kind, ContentErrorKind::Syntax { .. }),
            "{text:?}: {:?}",
            error.kind
        );
        assert_eq!(error.position, position, "{text:?}");
    }
}

#[test]
fn flow_nesting_past_the_parsers_limit_is_a_syntax_error() {
    let depth = 300;
    let text = format!("vpn:\n  x: {}{}\n", "[".repeat(depth), "]".repeat(depth));
    let error = error(text.as_bytes());
    assert_eq!(
        error.kind,
        ContentErrorKind::Syntax {
            problem: "recursion limit exceeded".to_owned(),
        }
    );
    assert_eq!(error.position.line, 2);
}

#[test]
fn a_second_document_is_refused_at_its_start() {
    assert_eq!(
        error(b"vpn: {}\n---\notp: {}\n"),
        ContentError {
            position: at(2, 1),
            kind: ContentErrorKind::MultipleDocuments,
        }
    );
}

#[test]
fn an_alias_to_no_anchor_is_refused_as_an_alias() {
    assert_eq!(
        error(b"vpn:\n  port: *nope\n"),
        ContentError {
            position: at(2, 9),
            kind: ContentErrorKind::AnchorOrAlias,
        }
    );
}

#[test]
fn a_key_written_twice_is_refused_at_its_first_appearance() {
    for (text, key, position) in [
        ("vpn:\n  port: 1\n  port: 2\n", "port", at(2, 3)),
        ("vpn: {}\notp: {}\nvpn: {}\n", "vpn", at(1, 1)),
        ("vpn:\n  port: 1\n  \"port\": 2\n", "port", at(2, 3)),
        ("b: 1\na: 1\nb: 2\na: 2\n", "a", at(2, 1)),
    ] {
        assert_eq!(
            error(text.as_bytes()),
            ContentError {
                position,
                kind: ContentErrorKind::DuplicateKey {
                    key: key.to_owned(),
                },
            },
            "{text:?}"
        );
    }
}

#[test]
fn values_may_not_hold_control_separator_bom_or_noncharacter_code_points() {
    for (value, character) in [
        ("a\tb", '\t'),
        ("a\nb", '\n'),
        ("a\u{85}b", '\u{85}'),
        ("a\u{9F}b", '\u{9F}'),
        ("a\u{2028}b", '\u{2028}'),
        ("a\u{2029}b", '\u{2029}'),
        ("a\u{FEFF}b", '\u{FEFF}'),
        ("\u{FDD0}", '\u{FDD0}'),
        ("\u{FFFF}", '\u{FFFF}'),
        ("\u{1FFFE}", '\u{1FFFE}'),
    ] {
        assert_eq!(disallowed_in_value(value), Some(character), "{value:?}");
    }
    assert_eq!(
        disallowed_in_value("\u{C601}\u{C5C5}\u{BD80} \u{1F680} \u{A0}x"),
        None
    );
}
