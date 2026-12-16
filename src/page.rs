use crate::{
    markers::Mark,
    preview_objects::{Object, Objects, Replacement},
    reading_view::QUOTE_INSET,
    table::{Table, Tables},
    theme::DiagramPalette,
};
use gtk::{TextBuffer, TextTag, prelude::*};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::{collections::HashMap, io::Read, ops::Range, path::Path};

type Span = (&'static str, Range<usize>);

struct Document {
    spans: Vec<Span>,
    tables: Vec<Table>,
    replacements: Vec<Replacement>,
    indented_blocks: Vec<IndentedBlock>,
}

struct IndentedBlock {
    source: Range<usize>,
    marker_lines: Vec<Range<usize>>,
    widest_number: Option<u64>,
}

fn parse(src: &str, highlight: bool) -> Document {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_MATH
        | Options::ENABLE_SUPERSCRIPT
        | Options::ENABLE_SUBSCRIPT
        | Options::ENABLE_DEFINITION_LIST;
    let mut result = vec![];
    let content_start = if let Some((language, body, end)) = frontmatter(src) {
        result.push(("hide", 0..body.start));
        result.push(("hide", body.end..end));
        if highlight {
            crate::highlight::spans(language, &src[body.clone()], body.start, &mut result);
        }
        panel_spans(src, 0..end, body, &mut result);
        end
    } else {
        0
    };
    let content = &src[content_start..];
    let parser = Parser::new_ext(content, options);
    let mut note_numbers = HashMap::new();
    if content.contains("[^") {
        for event in Parser::new_ext(content, options) {
            if let Event::FootnoteReference(label) = event {
                let number = note_numbers.len() + 1;
                note_numbers.entry(label.into_string()).or_insert(number);
            }
        }
    }
    result.extend(parser.reference_definitions().iter().map(|(_, link)| {
        (
            "hide",
            content_start + link.span.start..content_start + link.span.end,
        )
    }));
    let mut tables = vec![];
    let mut replacements = vec![];
    let mut indented_blocks = vec![];
    let mut lists = vec![];
    let mut quote_depth = 0;
    let mut events = parser.into_offset_iter().map(|(event, range)| {
        (
            event,
            content_start + range.start..content_start + range.end,
        )
    });
    while let Some((event, r)) = events.next() {
        let s = &src[r.clone()];
        let mut trim = |style, n| {
            if r.len() >= 2 * n {
                result.push((style, r.clone()));
                result.push(("hide", r.start..r.start + n));
                result.push(("hide", r.end - n..r.end));
            }
        };
        let mut replace = |source, object| replacements.push(Replacement { source, object });
        match event {
            Event::Start(Tag::Table(alignments)) => {
                let line_start = src[..r.start].rfind('\n').map_or(0, |i| i + 1);
                // The table row owns the line, including any list marker before the header.
                while replacements
                    .last()
                    .is_some_and(|replacement| replacement.source.start >= line_start)
                {
                    replacements.pop();
                }
                tables.push(Table::parse(line_start..r.end, alignments, &mut events));
            }
            Event::Start(Tag::List(start)) => {
                lists.push((indented_blocks.len(), start));
                indented_blocks.push(IndentedBlock {
                    source: r,
                    marker_lines: Vec::new(),
                    widest_number: None,
                });
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                if let Some((index, next)) = lists.last_mut() {
                    let marker = s.trim_start_matches([' ', '\t']);
                    let marker_end = s.len() - marker.len()
                        + marker.bytes().take_while(u8::is_ascii_digit).count()
                        + 1;
                    let end = r.start
                        + marker_end
                        + s[marker_end..]
                            .bytes()
                            .take_while(|&b| b == b' ' || b == b'\t')
                            .count();
                    let block = &mut indented_blocks[*index];
                    let line = source_line(src, r.start);
                    let start = if src[line.start..r.start]
                        .trim_matches([' ', '\t'])
                        .is_empty()
                    {
                        line.start
                    } else {
                        r.start
                    };
                    block.marker_lines.push(line);
                    let label = if let Some(n) = next {
                        let label = format!("{n}.");
                        block.widest_number = Some(*n);
                        *n = n.saturating_add(1);
                        label
                    } else {
                        "•".to_owned()
                    };
                    replace(start..end, Object::Marker(Mark::Text(label), Some(*index)));
                }
            }
            Event::TaskListMarker(checked) => {
                let after = &src[r.end..];
                let end = src.len() - after.trim_start_matches([' ', '\t']).len();
                if let Some(bullet) = replacements.last_mut()
                    && bullet.source.end == r.start
                    && let Object::Marker(mark, _) = &mut bullet.object
                {
                    bullet.source.end = end;
                    *mark = Mark::Task(checked);
                } else {
                    let index = lists.last().map(|(index, _)| *index);
                    replacements.push(Replacement {
                        source: r.start..end,
                        object: Object::Marker(Mark::Task(checked), index),
                    });
                }
            }
            Event::Rule => replace(r, Object::Rule),
            Event::SoftBreak => replace(r, Object::Text(" ".into())),
            Event::HardBreak => {
                let marker = s.trim_end_matches(['\r', '\n']).len();
                result.push(("hide", r.start..r.start + marker));
            }
            Event::InlineMath(latex) => replace(
                r,
                Object::Math {
                    latex: latex.into_string(),
                    display: false,
                },
            ),
            Event::DisplayMath(latex) => replace(
                r,
                Object::Math {
                    latex: latex.into_string(),
                    display: true,
                },
            ),
            Event::Start(Tag::Image { dest_url, .. }) => {
                let mut alt = String::new();
                for (event, _) in events.by_ref() {
                    match event {
                        Event::End(TagEnd::Image) => break,
                        Event::Text(text) | Event::Code(text) => alt.push_str(&text),
                        Event::SoftBreak | Event::HardBreak => alt.push(' '),
                        _ => {}
                    }
                }
                replace(
                    r,
                    Object::Image {
                        url: dest_url.into_string(),
                        alt,
                    },
                );
            }
            Event::Start(Tag::BlockQuote(_)) => {
                quote_depth += 1;
                result.push((
                    if quote_depth == 1 {
                        "quote"
                    } else {
                        "quote-nested"
                    },
                    source_line(src, r.start).start..r.end,
                ));
                let mut offset = r.start;
                for (index, line) in s.split_inclusive('\n').enumerate() {
                    let mut text = line;
                    // The parser's first line starts at this quote marker. Later lines
                    // start at the physical line, so they can include the outer markers.
                    for _ in 0..if index == 0 { 1 } else { quote_depth } {
                        let prefix = text.trim_start_matches([' ', '\t']);
                        let Some(rest) = prefix.strip_prefix('>') else {
                            break;
                        };
                        text = rest.strip_prefix([' ', '\t']).unwrap_or(rest);
                    }
                    if text.len() < line.len() {
                        result.push(("hide", offset..offset + line.len() - text.len()));
                    }
                    offset += line.len();
                }
            }
            Event::End(TagEnd::BlockQuote(_)) => quote_depth -= 1,
            Event::FootnoteReference(label) => {
                let number = note_numbers[label.as_ref()];
                replace(r, Object::Marker(Mark::Reference(number), None));
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let next = note_numbers.len() + 1;
                let number = *note_numbers.entry(label.into_string()).or_insert(next);
                if let Some(marker) = s.find("]:") {
                    let after = &s[marker + 2..];
                    let end = r.end - after.trim_start_matches([' ', '\t']).len();
                    let index = indented_blocks.len();
                    indented_blocks.push(IndentedBlock {
                        source: r.clone(),
                        marker_lines: vec![source_line(src, r.start)],
                        widest_number: Some(number as u64),
                    });
                    result.push(("footnote", r.clone()));
                    replace(
                        r.start..end,
                        Object::Marker(Mark::Footnote(number), Some(index)),
                    );
                }
            }
            Event::Start(Tag::DefinitionListTitle) => result.push(("bold", r)),
            Event::Start(Tag::DefinitionListDefinition) => {
                result.push(("definition", r.clone()));
                if s.starts_with(':') {
                    result.push(("hide", r.start..r.start + 1));
                }
            }
            Event::Start(Tag::Strikethrough) => {
                trim("strike", if s.starts_with("~~") { 2 } else { 1 })
            }
            Event::Start(Tag::Superscript) => trim("sup", 1),
            Event::Start(Tag::Subscript) => trim("sub", 1),
            Event::Start(Tag::Strong) => trim("bold", 2),
            Event::Start(Tag::Emphasis) => trim("italic", 1),
            Event::Code(_) => trim("mono", s.bytes().take_while(|&b| b == 96).count()),
            Event::Start(Tag::Heading { level, .. }) => {
                result.push((
                    ["h1", "h2", "h3", "h4", "h5", "h6"][level as usize - 1],
                    r.clone(),
                ));
                let heading = s.trim_end_matches(['\r', '\n']);
                if s.starts_with('#') {
                    let text = s.trim_start_matches('#').trim_start_matches([' ', '\t']);
                    result.push(("hide", r.start..r.end - text.len()));
                    let before_hashes = heading.trim_end().trim_end_matches('#');
                    if before_hashes.ends_with([' ', '\t']) {
                        result.push((
                            "hide",
                            r.start + before_hashes.trim_end().len()..r.start + heading.len(),
                        ));
                    }
                } else if let Some((text, _)) = heading.rsplit_once('\n') {
                    result.push((
                        "hide",
                        r.start + text.trim_end_matches('\r').len()..r.start + heading.len(),
                    ));
                }
            }
            Event::Start(Tag::Link { .. }) => {
                result.push(("link", r.clone()));
                if s.starts_with('[') {
                    let end = s
                        .find("](")
                        .or_else(|| s.rfind("]["))
                        .unwrap_or(s.len() - 1);
                    result.push(("hide", r.start..r.start + 1));
                    result.push(("hide", r.start + end..r.end));
                } else if s.starts_with('<') && s.ends_with('>') {
                    result.push(("hide", r.start..r.start + 1));
                    result.push(("hide", r.end - 1..r.end));
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let mut body = r.clone();
                if let CodeBlockKind::Fenced(info) = kind {
                    let Some((opening, rest)) = s.split_once('\n') else {
                        result.push(("panel", r.clone()));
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
                    let code = &src[body.clone()];
                    if info
                        .split_whitespace()
                        .next()
                        .is_some_and(|name| name.eq_ignore_ascii_case("mermaid"))
                    {
                        replace(r.clone(), Object::Mermaid(code.into()));
                    } else if highlight {
                        crate::highlight::spans(&info, code, body.start, &mut result);
                    }
                }
                panel_spans(src, r, body, &mut result);
            }
            _ => {}
        }
    }
    Document {
        spans: result,
        tables,
        replacements,
        indented_blocks,
    }
}

fn frontmatter(src: &str) -> Option<(&'static str, Range<usize>, usize)> {
    let (opening, rest) = src.split_once('\n')?;
    let delimiter = opening
        .trim_start_matches('\u{feff}')
        .trim_end_matches([' ', '\t', '\r']);
    let language = match delimiter {
        "---" => "yaml",
        "+++" => "toml",
        _ => return None,
    };
    // A leading thematic break followed by a blank line is ordinary Markdown.
    if language == "yaml" && rest.lines().next()?.trim().is_empty() {
        return None;
    }
    let start = opening.len() + 1;
    let mut offset = start;
    for line in rest.split_inclusive('\n') {
        let closing = line.trim_end_matches([' ', '\t', '\r', '\n']);
        if closing == delimiter || (language == "yaml" && closing == "...") {
            let body = src[start..offset].trim_end_matches(['\r', '\n']);
            if body.trim().is_empty() {
                return None;
            }
            let end = offset + line.trim_end_matches(['\r', '\n']).len();
            return Some((language, start..start + body.len(), end));
        }
        offset += line.len();
    }
    None
}

fn panel_spans(src: &str, range: Range<usize>, body: Range<usize>, spans: &mut Vec<Span>) {
    let content = &src[body.clone()];
    let first_end = body.start + content.find('\n').unwrap_or(content.len());
    let last_start = content
        .trim_end_matches('\n')
        .rfind('\n')
        .map_or(body.start, |i| body.start + i + 1);
    spans.push(("top", range.start..first_end));
    spans.push(("bottom", last_start..range.end));
    spans.push(("panel", range));
}

fn source_line(src: &str, byte: usize) -> Range<usize> {
    let start = src[..byte].rfind('\n').map_or(0, |i| i + 1);
    let end = src[byte..].find('\n').map_or(src.len(), |i| byte + i + 1);
    start..end
}

pub fn make() -> TextBuffer {
    let b = TextBuffer::new(None);
    for (name, scale) in [
        ("h1", 2.1),
        ("h2", 1.65),
        ("h3", 1.32),
        ("h4", 1.2),
        ("h5", 1.1),
        ("h6", 1.),
        ("bold", 1.),
    ] {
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
    b.create_tag(Some("strike"), &[("strikethrough", &true)]);
    b.create_tag(
        Some("sup"),
        &[("rise", &(7 * gtk::pango::SCALE)), ("scale", &0.75f64)],
    );
    b.create_tag(
        Some("sub"),
        &[("rise", &(-4 * gtk::pango::SCALE)), ("scale", &0.75f64)],
    );
    for tag in ["definition", "quote", "quote-nested"] {
        b.create_tag(
            Some(tag),
            &[
                ("left-margin", &QUOTE_INSET),
                ("accumulative-margin", &true),
            ],
        );
    }
    b.create_tag(Some("footnote"), &[]);
    b.create_tag(Some("table-row"), &[("pixels-below-lines", &0i32)]);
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
    for (name, _, _, _) in crate::highlight::COLORS {
        b.create_tag(Some(name), &[]);
    }
    b.create_tag(Some("visual"), &[]);
    b.create_tag(Some("cursor"), &[]);
    b
}

pub struct Prepared {
    document: Document,
    offsets: Option<Vec<i32>>,
    palette: Option<DiagramPalette>,
}

impl Prepared {
    pub fn new(src: &str, palette: Option<DiagramPalette>, font_px: f64) -> Self {
        let mut prepared = Self::parse(src, palette, true);
        prepared.document.replacements = prepared
            .document
            .replacements
            .into_iter()
            .filter_map(|Replacement { source, object }| {
                Some(Replacement {
                    source,
                    object: object.prepare(prepared.palette.as_ref(), font_px)?,
                })
            })
            .collect();
        prepared
    }

    fn opening(src: &str) -> Self {
        Self::parse(src, None, false)
    }

    pub fn show_opening(self, buffer: &TextBuffer, src: &str) {
        buffer.set_text(src);
        apply_spans(buffer, self.document.spans, &|byte| {
            char_offset(&self.offsets, byte)
        });
    }

    fn parse(src: &str, palette: Option<DiagramPalette>, highlight: bool) -> Self {
        let offsets = (!src.is_ascii()).then(|| {
            let mut offsets = vec![0; src.len() + 1];
            for (index, (byte, _)) in src.char_indices().enumerate() {
                offsets[byte] = index as i32;
            }
            offsets[src.len()] = src.chars().count() as i32;
            offsets
        });
        Self {
            document: parse(src, highlight),
            offsets,
            palette,
        }
    }
}

fn char_offset(offsets: &Option<Vec<i32>>, byte: usize) -> i32 {
    offsets
        .as_ref()
        .map_or(byte as i32, |offsets| offsets[byte])
}

fn apply_spans(buffer: &TextBuffer, spans: Vec<Span>, offset: &impl Fn(usize) -> i32) {
    let mut tags = HashMap::new();
    let table = buffer.tag_table();
    for (name, range) in spans {
        let tag = tags
            .entry(name)
            .or_insert_with(|| table.lookup(name).unwrap());
        buffer.apply_tag(
            tag,
            &buffer.iter_at_offset(offset(range.start)),
            &buffer.iter_at_offset(offset(range.end)),
        );
    }
}

pub struct Preload {
    pub opening: async_channel::Receiver<(String, Prepared)>,
    pub full: async_channel::Receiver<(String, Prepared)>,
}

impl Preload {
    pub fn start(path: &Path, palette: Option<DiagramPalette>, font_px: f64) -> Self {
        let (send_opening, opening) = async_channel::bounded(1);
        let (send_full, full) = async_channel::bounded(1);
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            if !path.is_file() {
                return;
            }
            let Ok(mut file) = std::fs::File::open(path) else {
                return;
            };
            let mut bytes = Vec::new();
            if (&mut file).take(16 * 1024).read_to_end(&mut bytes).is_err() {
                return;
            }
            let excerpt = match std::str::from_utf8(&bytes) {
                Ok(valid) => Some(valid),
                Err(error) if error.error_len().is_none() => {
                    std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()
                }
                Err(_) => None,
            };
            if let Some(excerpt) = excerpt.and_then(|text| normalize_file_text(text.to_owned())) {
                let end = excerpt
                    .match_indices('\n')
                    .nth(79)
                    .map_or(excerpt.len(), |(index, _)| index);
                let excerpt = excerpt[..end].to_owned();
                let prepared = Prepared::opening(&excerpt);
                let _ = send_opening.try_send((excerpt, prepared));
            }

            if send_full.is_closed() || file.read_to_end(&mut bytes).is_err() {
                return;
            }
            let Some(text) = String::from_utf8(bytes).ok().and_then(normalize_file_text) else {
                return;
            };
            let prepared = Prepared::new(&text, palette, font_px);
            let _ = send_full.try_send((text, prepared));
        });
        Self { opening, full }
    }
}

// Neovim sends UTF-8 buffer lines joined with LF, without a final line terminator.
fn normalize_file_text(mut text: String) -> Option<String> {
    if text.contains('\0') {
        return None;
    }
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    if text.contains("\r\n") {
        text = text.replace("\r\n", "\n");
    }
    if text.ends_with('\n') {
        text.pop();
    }
    Some(text)
}

pub async fn prepare(
    text: &str,
    palette: Option<DiagramPalette>,
    font_px: f64,
) -> Option<Prepared> {
    let text = text.to_owned();
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let prepared = Prepared::new(&text, palette, font_px);
        let _ = tx.try_send(prepared);
    });
    rx.recv().await.ok()
}

#[derive(Default)]
pub struct Preview {
    tables: Tables,
    objects: Objects,
    indentation_tags: Vec<TextTag>,
}

impl Preview {
    pub fn set_diagram_palette(&mut self, palette: crate::theme::DiagramPalette) {
        self.objects.set_diagram_palette(palette);
    }

    pub fn resize(&mut self, width: i32) {
        self.tables.resize(width);
        self.objects.resize(width);
    }

    pub fn palette(&self) -> Option<DiagramPalette> {
        self.objects.palette().cloned()
    }

    #[cfg(test)]
    pub fn render(&mut self, view: &gtk::TextView, src: &str, directory: &Path, font_px: f64) {
        self.apply(
            view,
            src,
            directory,
            font_px,
            Prepared::new(src, self.palette(), font_px),
        );
    }

    pub fn apply(
        &mut self,
        view: &gtk::TextView,
        src: &str,
        directory: &Path,
        font_px: f64,
        Prepared {
            mut document,
            offsets,
            palette,
        }: Prepared,
    ) {
        let b = view.buffer();
        b.set_text(src);
        for tag in self.indentation_tags.drain(..) {
            b.tag_table().remove(&tag);
        }
        let offset = |byte| char_offset(&offsets, byte);
        apply_spans(&b, document.spans, &offset);
        let apply_tag = |tag: &TextTag, range: Range<usize>| {
            b.apply_tag(
                tag,
                &b.iter_at_offset(offset(range.start)),
                &b.iter_at_offset(offset(range.end)),
            );
        };
        let min_gutter = (font_px * 1.45).ceil() as i32;
        let widths = document
            .indented_blocks
            .into_iter()
            .map(|block| {
                let gutter = block.widest_number.map_or(min_gutter, |number| {
                    let layout = view.create_pango_layout(Some(&format!("{number}.")));
                    let (width, _) = layout.pixel_size();
                    min_gutter.max(width + (font_px * 0.4).round() as i32)
                });
                let margin = b
                    .create_tag(
                        None,
                        &[("left-margin", &gutter), ("accumulative-margin", &true)],
                    )
                    .unwrap();
                let marker = b.create_tag(None, &[("indent", &-gutter)]).unwrap();
                let mut start = block.source.start;
                for line in block.marker_lines {
                    if start < line.start {
                        apply_tag(&margin, start..line.start);
                    }
                    start = line.end;
                    apply_tag(&marker, line);
                }
                if start < block.source.end {
                    apply_tag(&margin, start..block.source.end);
                }
                self.indentation_tags.extend([margin, marker]);
                gutter
            })
            .collect::<Vec<_>>();
        for table in &document.tables {
            let start = b.iter_at_offset(offset(table.source.start));
            let end = b.iter_at_offset(offset(table.source.end));
            for tag in &self.indentation_tags {
                b.remove_tag(tag, &start, &end);
            }
        }
        self.tables.render(view, document.tables, offset);
        self.objects
            .refresh_diagrams(&mut document.replacements, palette.as_ref());
        self.objects.render(
            view,
            src,
            directory,
            font_px,
            document.replacements,
            &widths,
        );
    }

    pub fn highlight_selection(&mut self, buffer: &TextBuffer, row: i32, first: i32, last: i32) {
        if let Some((start, _)) = self.cursor(buffer, row, first)
            && let Some((mut end, _)) = self.cursor(buffer, row, last)
        {
            end.forward_char();
            buffer.apply_tag_by_name("visual", &start, &end);
        }
    }

    pub fn cursor(
        &mut self,
        buffer: &TextBuffer,
        row: i32,
        col: i32,
    ) -> Option<(gtk::TextIter, bool)> {
        if let Some(iter) = self.tables.cursor(buffer, row) {
            self.objects.clear_cursor();
            Some((iter, false))
        } else {
            self.objects.cursor(buffer, row, col)
        }
    }
}

#[test]
fn delimiters() {
    let s = "## Café **字** and [map](url) with `x`";
    let mut shown = s.to_owned();
    let mut cuts: Vec<_> = parse(s, true)
        .spans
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
fn frontmatter_panels() {
    for (src, value) in [
        ("---\ntitle: \"Café\"\n---\n# Page", "Café"),
        ("\u{feff}---\r\ntitle: \"Café\"\r\n...\r\n# Page", "Café"),
        ("+++\ntitle = \"Café\"\n+++\n# Page", "Café"),
        (include_str!("../TEST.md"), "NibMD Markdown rendering test"),
    ] {
        let doc = parse(src, true);
        let value = src.find(value).unwrap();
        assert!(
            doc.spans
                .iter()
                .any(|(tag, r)| *tag == "panel" && r.contains(&value))
        );
        assert!(
            doc.spans
                .iter()
                .any(|(tag, r)| *tag == "code-string" && r.contains(&value))
        );
        let (_, body, end) = frontmatter(src).unwrap();
        assert!(doc.spans.contains(&("hide", 0..body.start)));
        assert!(doc.spans.contains(&("hide", body.end..end)));
        assert!(
            doc.spans
                .iter()
                .any(|(tag, r)| *tag == "h1" && r.start > end)
        );
    }

    for markdown in [
        "# Page\n\n---\nText\n---",
        "---\n\n# Page\n\n---",
        "---\ntitle: Unfinished\n# Page",
    ] {
        assert!(frontmatter(markdown).is_none());
        assert!(
            parse(markdown, true)
                .replacements
                .iter()
                .any(|r| matches!(r.object, Object::Rule))
        );
    }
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
        let tags = parse(source, true).spans;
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
fn fenced_code_highlighting() {
    let src = concat!(
        "~~~rust title=example\nlet name = \"字\"; /* many\nlines */\n~~~\n\n",
        "~~~sh\necho \"hello\"\n~~~\n\n",
        "~~~toml\ntheme = \"dark\"\n~~~\n\n",
        "~~~typescript\nconst number = 1;\n~~~\n\n",
        "~~~unrecognized-language\nlet plain = \"text\";\n~~~",
    );
    let tags = parse(src, true).spans;
    for (needle, style) in [
        ("let", "code-keyword"),
        ("字", "code-string"),
        ("lines", "code-comment"),
        ("hello", "code-string"),
        ("dark", "code-string"),
        ("const", "code-keyword"),
    ] {
        let start = src.find(needle).unwrap();
        assert!(
            tags.iter()
                .any(|(tag, r)| *tag == style && r.contains(&start)),
            "{needle} should use {style}",
        );
    }
    let unknown = src.find("let plain").unwrap();
    assert!(
        !tags
            .iter()
            .any(|(tag, r)| tag.starts_with("code-") && r.start >= unknown)
    );
}

#[test]
fn fixture_code_languages() {
    let src = include_str!("../TEST.md");
    let doc = parse(src, true);
    let languages = Parser::new(src)
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if !info.is_empty() && info.as_ref() != "mermaid" =>
            {
                assert!(
                    doc.spans.iter().any(|(tag, token)| {
                        tag.starts_with("code-") && range.contains(&token.start)
                    }),
                    "the {info} block should have syntax colors",
                );
                Some(info.into_string())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        languages,
        [
            "html",
            "json",
            "javascript",
            "toml",
            "rust",
            "sh",
            "xml",
            "python",
            "c",
            "cpp",
            "java"
        ]
    );
}

#[test]
#[ignore = "requires GTK display"]
fn guide_preview() {
    gtk::init().unwrap();
    gtk::Settings::default()
        .unwrap()
        .set_gtk_enable_animations(false);
    let css = gtk::CssProvider::new();
    css.load_from_data("textview {font: 18px sans-serif;}");
    gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css, 800);
    let src = include_str!("../docs/user-guide.md");
    let b = make();
    let [dark, light] = crate::theme::verify(&b);
    let view = crate::reading_view::ReadingView::new(&b).upcast::<gtk::TextView>();
    let window = gtk::Window::new();
    window.set_default_size(240, 300);
    window.set_child(Some(&view));
    window.present();
    let mut preview = Preview::default();
    crate::preview_objects::verify_diagram_palette(&dark);
    crate::preview_objects::verify_diagram_palette(&light);
    preview.set_diagram_palette(dark);
    preview.resize(640);
    preview.render(&view, src, Path::new("."), 18.);
    let (start, end) = b.bounds();
    assert_eq!(b.text(&start, &end, true).as_str(), src);
    let shown = b.text(&start, &end, false);
    assert!(!shown.contains("\x60\x60\x60"));
    for needle in ["nibmd notes.md", "theme = \"dark\"", "vim.keymap.set"] {
        assert!(shown.contains(needle));
        let before = &src[..src.find(needle).unwrap()];
        let line = before.bytes().filter(|&byte| byte == b'\n').count() as i32;
        let col = before.rsplit('\n').next().unwrap().len() as i32;
        let (pos, _) = preview.cursor(&b, line, col).unwrap();
        assert!(pos.has_tag(&b.tag_table().lookup("panel").unwrap()));
    }
    let line = src[..src.find("| From").unwrap()].lines().count() as i32;
    assert!(!shown.contains("| --- |"));
    let header = preview
        .tables
        .cursor(&b, line)
        .unwrap()
        .child_anchor()
        .unwrap();
    let separator = preview
        .tables
        .cursor(&b, line + 1)
        .unwrap()
        .child_anchor()
        .unwrap();
    assert_eq!(header, separator);
    let row = preview
        .tables
        .cursor(&b, line + 2)
        .unwrap()
        .child_anchor()
        .unwrap();
    assert_ne!(header, row);
    assert!(
        !b.iter_at_child_anchor(&row)
            .has_tag(&b.tag_table().lookup("hide").unwrap())
    );

    let sample = "Name | Value | Notes\r\n:--- | :---: | ---:\r\n**Café** | `a\\|b`\r\n\r\nAfter";
    preview.render(&view, sample, Path::new("."), 18.);
    let header = preview
        .tables
        .cursor(&b, 0)
        .unwrap()
        .child_anchor()
        .unwrap();
    assert!(header.widgets()[0].is_visible());
    let row = preview
        .tables
        .cursor(&b, 2)
        .unwrap()
        .child_anchor()
        .unwrap();
    let children = row.widgets()[0].observe_children();
    let mut cells = children
        .into_iter()
        .map(|child| child.unwrap().downcast::<gtk::Label>().unwrap());
    assert_eq!(cells.next().unwrap().text(), "Café");
    let value = cells.next().unwrap();
    assert_eq!(value.text(), "a|b");
    assert_eq!(value.xalign(), 0.5);
    let notes = cells.next().unwrap();
    assert_eq!(notes.text(), "");
    assert_eq!(notes.xalign(), 1.);
    assert_eq!(b.text(&b.start_iter(), &b.end_iter(), true), sample);
    assert_eq!(
        b.text(&b.start_iter(), &b.end_iter(), false),
        "\r\n\r\n\r\nAfter"
    );

    preview.resize(240);
    let layout = gtk::glib::MainLoop::new(None, false);
    let settle_layout = || {
        let complete = layout.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(75), move || {
            complete.quit()
        });
        layout.run();
    };
    settle_layout();
    let header_bounds = header.widgets()[0].compute_bounds(&view).unwrap();
    let row_bounds = row.widgets()[0].compute_bounds(&view).unwrap();
    assert_eq!(header_bounds.width(), 240.);
    assert_eq!(row_bounds.width(), 240.);
    assert_eq!(row_bounds.y(), header_bounds.y() + header_bounds.height());

    let src = include_str!("../TEST.md");
    window.set_child(None::<&gtk::Widget>);
    let scroll = gtk::ScrolledWindow::builder().child(&view).build();
    crate::reading_view::enable_selection(&scroll, &view);
    window.set_child(Some(&scroll));
    view.set_left_margin(16);
    view.set_right_margin(16);
    preview.resize(208);
    preview.render(&view, src, Path::new("."), 18.);
    assert_eq!(b.text(&b.start_iter(), &b.end_iter(), true), src);
    let table_row = src[..src.find("| **Bold** and").unwrap()].lines().count() as i32;
    let (mut position, _) = preview.cursor(&b, table_row, 0).unwrap();
    assert!(position.starts_line());
    let row_widget = position.child_anchor().unwrap().widgets()[0].clone();
    settle_layout();
    view.scroll_to_iter(&mut position, 0., true, 0., 0.4);
    settle_layout();
    let bounds = row_widget.compute_bounds(&view).unwrap();
    assert_eq!(bounds.x(), 16.);
    assert_eq!(bounds.width(), 208.);
    assert!(view.iter_location(&position).height() > 0);

    assert!(!view.can_target());
    assert_eq!(
        scroll.pick(100., 100., gtk::PickFlags::DEFAULT).unwrap(),
        scroll
    );
    for row in 0..b.line_count() {
        let (top, height) = view.line_yrange(&b.iter_at_line(row).unwrap());
        for y in (top..top + height).step_by(12) {
            for x in (0..240).step_by(20) {
                let (wx, wy) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, x, y);
                let iter = crate::reading_view::pointer_iter(&view, wx.into(), wy.into());
                b.select_range(&iter, &b.start_iter());
            }
        }
    }
    b.place_cursor(&b.start_iter());
    let mut cursor_at = |needle| {
        let before = &src[..src.find(needle).unwrap()];
        let row = before.bytes().filter(|&byte| byte == b'\n').count() as i32;
        let col = before.rsplit('\n').next().unwrap().len() as i32;
        preview.cursor(&b, row, col).unwrap()
    };
    for (needle, class) in [
        ("flowchart TD", "markdown-diagram"),
        ("sequenceDiagram", "markdown-diagram"),
        ("E = mc^2", "markdown-math"),
        ("x = \\frac", "markdown-display-math"),
        ("\\int_0^1", "markdown-display-math"),
        ("\\begin{pmatrix}", "markdown-display-math"),
    ] {
        let (pos, text_cursor) = cursor_at(needle);
        assert!(!text_cursor, "{needle} should be represented by a widget");
        let anchor = pos.child_anchor().unwrap();
        assert!(anchor.widgets()[0].has_css_class(class), "{needle}");
        assert!(!pos.has_tag(&b.tag_table().lookup("hide").unwrap()));
        let area = anchor.widgets()[0]
            .clone()
            .downcast::<gtk::DrawingArea>()
            .unwrap();
        assert!(area.content_width() > 1 && area.content_height() > 1);
    }
    let mut marker_at = |needle| {
        let (pos, _) = cursor_at(needle);
        pos.child_anchor().unwrap().widgets()[0]
            .clone()
            .downcast::<crate::markers::InlineMarker>()
            .unwrap()
    };
    assert!(matches!(marker_at("1. Second item").mark(), Mark::Text(label) if label == "2."));
    assert!(matches!(marker_at("- [x]").mark(), Mark::Task(true)));
    assert!(matches!(marker_at("- [ ]").mark(), Mark::Task(false)));
    assert!(matches!(marker_at("[^detail]").mark(), Mark::Reference(1)));
    assert!(matches!(marker_at("[^detail]:").mark(), Mark::Footnote(1)));
    let mut marker_end = |needle| {
        let (position, _) = cursor_at(needle);
        let bounds = view.iter_location(&position);
        bounds.x() + bounds.width()
    };
    let list_text_x = marker_end("- A bullet");
    assert_eq!(marker_end("1. First item"), list_text_x);
    assert_eq!(marker_end("1. Second item"), list_text_x);
    assert_eq!(marker_end("- [ ]"), list_text_x);
    let nested_x = marker_end("1. Nested numbered item");
    assert_eq!(marker_end("1. Another nested item"), nested_x);
    assert!(nested_x > list_text_x);
    let mut x_at = |needle| view.iter_location(&cursor_at(needle).0).x();
    let column = x_at("A statement with a footnote.");
    assert_eq!(x_at("- A bullet"), column);
    let (quote, _) = cursor_at("A block quotation");
    let (nested_quote, _) = cursor_at("A nested quotation");
    let outer_tag = b.tag_table().lookup("quote").unwrap();
    let nested_tag = b.tag_table().lookup("quote-nested").unwrap();
    assert!(quote.has_tag(&outer_tag) && !quote.has_tag(&nested_tag));
    assert!(nested_quote.has_tag(&outer_tag) && nested_quote.has_tag(&nested_tag));
    assert!(view.iter_location(&quote).x() >= column + QUOTE_INSET);
    assert!(view.iter_location(&nested_quote).x() >= column + 2 * QUOTE_INSET);
    let (pos, text_cursor) = cursor_at("a chemical formula");
    assert!(text_cursor);
    assert_eq!(pos.char(), 'a');
    let (pos, _) = cursor_at("![A small rising line chart]");
    assert!(pos.child_anchor().unwrap().widgets()[0].is::<gtk::DrawingArea>());
    let shown = b.text(&b.start_iter(), &b.end_iter(), false);
    assert!(shown.starts_with("title: \"NibMD Markdown rendering test\""));
    assert!(!shown.lines().any(|line| line == "---"));
    for syntax in [
        "===",
        "~~strikethrough~~",
        "\x60\x60\x60mermaid",
        "\\begin{pmatrix}",
        "[guide]:",
        "[chart]:",
    ] {
        assert!(!shown.contains(syntax), "{syntax} should be hidden");
    }

    let diagram_line = src[..src.find("flowchart TD").unwrap()].lines().count() as i32;
    let (diagram, _) = preview.cursor(&b, diagram_line, 0).unwrap();
    let anchor = diagram.child_anchor().unwrap();
    let widget = anchor.widgets()[0].clone();
    preview.set_diagram_palette(light);
    let (diagram, _) = preview.cursor(&b, diagram_line, 0).unwrap();
    assert_eq!(diagram.child_anchor().unwrap(), anchor);
    assert_eq!(anchor.widgets()[0], widget);

    preview.render(&view, "A **Café**!", Path::new("."), 18.);
    preview.highlight_selection(&b, 0, 4, 7);
    let visual = b.tag_table().lookup("visual").unwrap();
    for offset in 0..b.char_count() {
        assert_eq!(
            b.iter_at_offset(offset).has_tag(&visual),
            (4..8).contains(&offset)
        );
    }
    settle_layout();
    let hit = |offset| {
        let (rect, _) = view.cursor_locations(Some(&b.iter_at_offset(offset)));
        let (x, y) = view.buffer_to_window_coords(
            gtk::TextWindowType::Widget,
            rect.x(),
            rect.y() + rect.height() / 2,
        );
        crate::reading_view::pointer_iter(&view, x.into(), y.into())
    };
    b.select_range(&hit(4), &hit(10));
    let (start, end) = b.selection_bounds().unwrap();
    assert_eq!(b.text(&start, &end, false), "Café");
    b.select_range(&b.start_iter(), &b.end_iter());
    let (start, end) = b.selection_bounds().unwrap();
    view.clipboard().set_text(&b.text(&start, &end, false));
    let copied = gtk::glib::MainContext::default()
        .block_on(view.clipboard().read_text_future())
        .unwrap()
        .unwrap();
    assert_eq!(copied, "A Café!");

    preview.render(
        &view,
        "# Café\n\nBring **two** lenses.",
        Path::new("."),
        18.,
    );
    settle_layout();
    for line in [0, 2] {
        let start = b.iter_at_line(line).unwrap();
        let (top, h) = view.line_yrange(&start);
        let (x, y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 500, top + h / 2);
        let end = crate::reading_view::pointer_iter(&view, x.into(), y.into());
        assert!(end.ends_line(), "{:?}", b.text(&start, &end, false));
    }
    let nested = "- | Name | Value |\n  | --- | --- |\n  | Café | 1 |";
    preview.render(&view, nested, Path::new("."), 18.);
    let (header, _) = preview.cursor(&b, 0, 0).unwrap();
    assert!(header.starts_line());
    assert!(header.child_anchor().unwrap().widgets()[0].has_css_class("markdown-table-header"));
    assert_eq!(b.text(&b.start_iter(), &b.end_iter(), true), nested);
}
