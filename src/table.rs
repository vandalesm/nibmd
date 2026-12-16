use gtk::{glib, pango, prelude::*};
use pulldown_cmark::{Alignment, Event, Tag, TagEnd};
use std::{collections::HashMap, ops::Range};

pub struct Table {
    pub source: Range<usize>,
    alignments: Vec<Alignment>,
    rows: Vec<Row>,
}

struct Row {
    start: usize,
    cells: Vec<String>,
}

impl Table {
    pub fn parse<'a>(
        source: Range<usize>,
        alignments: Vec<Alignment>,
        events: &mut impl Iterator<Item = (Event<'a>, Range<usize>)>,
    ) -> Self {
        let mut rows = Vec::new();
        let mut cell = String::new();
        for (event, range) in events {
            match event {
                Event::Start(Tag::TableHead | Tag::TableRow) => rows.push(Row {
                    start: range.start,
                    cells: Vec::new(),
                }),
                Event::End(TagEnd::Table) => break,
                Event::End(TagEnd::TableCell) => {
                    rows.last_mut()
                        .unwrap()
                        .cells
                        .push(std::mem::take(&mut cell));
                }
                Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                    cell.push_str(&glib::markup_escape_text(&text));
                }
                Event::Code(text) => {
                    cell.push_str("<tt>");
                    cell.push_str(&glib::markup_escape_text(&text));
                    cell.push_str("</tt>");
                }
                Event::Start(Tag::Strong) => cell.push_str("<b>"),
                Event::End(TagEnd::Strong) => cell.push_str("</b>"),
                Event::Start(Tag::Emphasis) => cell.push_str("<i>"),
                Event::End(TagEnd::Emphasis) => cell.push_str("</i>"),
                Event::Start(Tag::Strikethrough) => cell.push_str("<s>"),
                Event::End(TagEnd::Strikethrough) => cell.push_str("</s>"),
                Event::Start(Tag::Superscript) => cell.push_str("<sup>"),
                Event::End(TagEnd::Superscript) => cell.push_str("</sup>"),
                Event::Start(Tag::Subscript) => cell.push_str("<sub>"),
                Event::End(TagEnd::Subscript) => cell.push_str("</sub>"),
                Event::InlineMath(latex) => cell.push_str(&glib::markup_escape_text(&latex)),
                Event::Start(Tag::Link { .. }) => cell.push_str("<u>"),
                Event::End(TagEnd::Link) => cell.push_str("</u>"),
                Event::SoftBreak | Event::HardBreak => cell.push(' '),
                _ => {}
            }
        }
        Self {
            source,
            alignments,
            rows,
        }
    }
}

#[derive(Default)]
pub struct Tables {
    rows: HashMap<i32, (gtk::Box, gtk::TextChildAnchor)>,
    separators: HashMap<i32, i32>,
    selected: Option<gtk::Box>,
    width: i32,
}

impl Tables {
    pub fn render(
        &mut self,
        view: &gtk::TextView,
        tables: Vec<Table>,
        offset: impl Fn(usize) -> i32,
    ) {
        self.rows.clear();
        self.separators.clear();
        self.selected = None;
        let buffer = view.buffer();

        // Inserting anchors from the end keeps the source offsets valid.
        for table in tables.into_iter().rev() {
            for (index, row) in table.rows.into_iter().enumerate().rev() {
                let mut start = buffer.iter_at_offset(offset(row.start));
                start.set_line_offset(0);
                let line = start.line();
                if index == 0 {
                    let mut separator = start;
                    let mut end = start;
                    separator.forward_line();
                    end.forward_lines(2);
                    buffer.apply_tag_by_name("hide", &separator, &end);
                    self.separators.insert(line + 1, line);
                }

                let mut end = start;
                end.forward_to_line_end();
                buffer.apply_tag_by_name("hide", &start, &end);
                // GTK needs the anchor before the invisible source to lay out the row.
                let anchor = buffer.create_child_anchor(&mut start);
                let anchor_start = buffer.iter_at_child_anchor(&anchor);
                buffer.remove_tag_by_name("hide", &anchor_start, &start);
                let mut row_end = start;
                row_end.forward_to_line_end();
                buffer.apply_tag_by_name("table-row", &anchor_start, &row_end);

                let widgets = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                widgets.set_homogeneous(true);
                widgets.set_width_request(self.width.max(1));
                widgets.add_css_class("markdown-table-row");
                if index == 0 {
                    widgets.add_css_class("markdown-table-header");
                }
                for (markup, alignment) in row.cells.iter().zip(&table.alignments) {
                    let (xalign, justification) = match alignment {
                        Alignment::Right => (1., gtk::Justification::Right),
                        Alignment::Center => (0.5, gtk::Justification::Center),
                        _ => (0., gtk::Justification::Left),
                    };
                    let cell = gtk::Label::builder()
                        .use_markup(true)
                        .label(markup)
                        .xalign(xalign)
                        .yalign(0.)
                        .justify(justification)
                        .wrap(true)
                        .wrap_mode(pango::WrapMode::WordChar)
                        .width_chars(1)
                        .max_width_chars(1)
                        .build();
                    widgets.append(&cell);
                }
                view.add_child_at_anchor(&widgets, &anchor);
                self.rows.insert(line, (widgets, anchor));
            }
        }
    }

    pub fn resize(&mut self, width: i32) {
        self.width = width.max(1);
        for (row, _) in self.rows.values() {
            row.set_width_request(self.width);
        }
    }

    pub fn cursor(&mut self, buffer: &gtk::TextBuffer, line: i32) -> Option<gtk::TextIter> {
        if let Some(previous) = self.selected.take() {
            previous.remove_css_class("markdown-table-cursor");
        }
        let line = self.separators.get(&line).copied().unwrap_or(line);
        let (row, anchor) = self.rows.get(&line)?;
        row.add_css_class("markdown-table-cursor");
        self.selected = Some(row.clone());

        Some(buffer.iter_at_child_anchor(anchor))
    }
}
