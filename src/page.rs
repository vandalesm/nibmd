use gtk::{TextBuffer, TextTag, prelude::*};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};
use std::ops::Range;

fn spans(src: &str) -> Vec<(&'static str, Range<usize>)> {
    let mut result = vec![];
    for (event, r) in Parser::new(src).into_offset_iter() {
        let s = &src[r.clone()];
        let mut trim = |style, n| {
            if r.len() >= 2 * n {
                result.push((style, r.clone()));
                result.push(("hide", r.start..r.start + n));
                result.push(("hide", r.end - n..r.end));
            }
        };
        match event {
            Event::Start(Tag::Strong) => trim("bold", 2),
            Event::Start(Tag::Emphasis) => trim("italic", 1),
            Event::Code(_) => trim("mono", s.bytes().take_while(|&b| b == 96).count()),
            Event::Start(Tag::Heading { level, .. }) => {
                result.push((
                    match level as u8 {
                        1 => "h1",
                        2 => "h2",
                        _ => "h3",
                    },
                    r.clone(),
                ));
                let n = s.len()
                    - s.trim_start_matches('#')
                        .trim_start_matches([' ', '\t'])
                        .len();
                result.push(("hide", r.start..r.start + n));
            }
            Event::Start(Tag::Link { .. }) if s.starts_with('[') => {
                if let Some(end) = s.rfind("](") {
                    result.push(("link", r.clone()));
                    result.push(("hide", r.start..r.start + 1));
                    result.push(("hide", r.start + end..r.end));
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                result.push(("panel", r.clone()));
                let mut body = r.clone();
                if matches!(kind, CodeBlockKind::Fenced(_)) {
                    let Some((opening, rest)) = s.split_once('\n') else {
                        result.push(("hide", r));
                        continue;
                    };
                    let fence = opening.trim_start().chars().next().unwrap();
                    let width = opening
                        .trim_start()
                        .chars()
                        .take_while(|&c| c == fence)
                        .count();
                    body.start += opening.len() + 1;
                    result.push(("hide", r.start..body.start));
                    let last = rest.rsplit('\n').next().unwrap();
                    let marker = last.trim();
                    if marker.len() >= width && marker.chars().all(|c| c == fence) {
                        let content = &rest[..rest.len() - last.len()];
                        let content = content.strip_suffix('\n').unwrap_or(content);
                        body.end = body.start + content.strip_suffix('\r').unwrap_or(content).len();
                        result.push(("hide", body.end..r.end));
                    }
                }
                let content = &src[body.clone()];
                let first_end = body.start + content.find('\n').unwrap_or(content.len());
                let last_start = content
                    .trim_end_matches('\n')
                    .rfind('\n')
                    .map_or(body.start, |i| body.start + i + 1);
                result.push(("top", r.start..first_end));
                result.push(("bottom", last_start..r.end));
            }
            _ => {}
        }
    }
    result
}

pub fn make() -> TextBuffer {
    let b = TextBuffer::new(None);
    for (name, scale) in [("h1", 2.1), ("h2", 1.65), ("h3", 1.32), ("bold", 1.)] {
        b.tag_table().add(
            &TextTag::builder()
                .name(name)
                .scale(scale)
                .weight(if name == "h1" { 800 } else { 600 })
                .pixels_above_lines(if name == "bold" { 0 } else { 10 })
                .build(),
        );
    }
    b.create_tag(Some("hide"), &[("invisible", &true)]);
    b.create_tag(
        Some("mono"),
        &[
            ("family", &"monospace"),
            ("scale", &0.9f64),
            ("weight", &600i32),
        ],
    );
    b.create_tag(
        Some("panel"),
        &[
            ("family", &"monospace"),
            ("scale", &0.88f64),
            ("indent", &16i32),
            ("pixels-below-lines", &3i32),
        ],
    );
    b.create_tag(Some("top"), &[("pixels-above-lines", &14i32)]);
    b.create_tag(Some("bottom"), &[("pixels-below-lines", &14i32)]);
    b.create_tag(Some("italic"), &[("style", &gtk::pango::Style::Italic)]);
    b.create_tag(
        Some("link"),
        &[("underline", &gtk::pango::Underline::Single)],
    );
    b.create_tag(Some("cursor"), &[]);
    b
}

pub fn render(b: &TextBuffer, src: &str) {
    b.set_text(src);
    let mut offsets = vec![0; src.len() + 1];
    for (i, (byte, _)) in src.char_indices().enumerate() {
        offsets[byte] = i as i32
    }
    offsets[src.len()] = src.chars().count() as i32;
    for (name, r) in spans(src) {
        b.apply_tag_by_name(
            name,
            &b.iter_at_offset(offsets[r.start]),
            &b.iter_at_offset(offsets[r.end]),
        );
    }
}

#[test]
fn delimiters() {
    let s = "## Café **字** and [map](url) with `x`";
    let mut shown = s.to_owned();
    let mut cuts: Vec<_> = spans(s)
        .into_iter()
        .filter(|a| a.0 == "hide")
        .map(|a| a.1)
        .collect();
    cuts.sort_by_key(|r| r.start);
    for r in cuts.into_iter().rev() {
        shown.replace_range(r, "")
    }
    assert_eq!(shown, "Café 字 and map with x");
}

#[test]
fn code_panels() {
    for (source, expected) in [
        (
            "\x60\x60\x60rust\nlet x = \"字\";\n**literal**\n\x60\x60\x60\nAfter",
            "let x = \"字\";\n**literal**\nAfter",
        ),
        ("~~~~sh\r\na\r\n~~~\r\n~~~~", "a\r\n~~~"),
        ("~~~\nunfinished", "unfinished"),
        ("~~~\n~~~", ""),
    ] {
        let mut visible = source.to_owned();
        let tags = spans(source);
        assert!(tags.iter().any(|(tag, _)| *tag == "panel"));
        for (tag, r) in tags.into_iter().rev() {
            if tag == "hide" {
                visible.replace_range(r, "")
            }
        }
        assert_eq!(visible, expected);
    }
}

#[test]
#[ignore = "requires GTK display"]
fn guide_preview() {
    gtk::init().unwrap();
    let src = include_str!("../docs/user-guide.md");
    let b = make();
    crate::theme::verify(&b);
    render(&b, src);
    let (start, end) = b.bounds();
    assert_eq!(b.text(&start, &end, true).as_str(), src);
    let shown = b.text(&start, &end, false);
    assert!(!shown.contains("\x60\x60\x60"));
    for needle in ["nibmd notes.md", "theme = \"dark\"", "vim.keymap.set"] {
        assert!(shown.contains(needle));
        let pos = b.iter_at_offset(src[..src.find(needle).unwrap()].chars().count() as i32);
        assert!(pos.has_tag(&b.tag_table().lookup("panel").unwrap()));
    }
}
