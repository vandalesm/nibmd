use crate::{
    markers::{InlineMarker, Mark},
    theme::DiagramPalette,
};
use gtk::{cairo, gdk, glib, prelude::*};
use ratex_layout::{LayoutOptions, layout, to_display_list};
use ratex_svg::{SvgColorSyntax, SvgOptions, render_to_svg_with_color_syntax};
use ratex_types::math_style::MathStyle;
use resvg::{tiny_skia, usvg};
use std::{
    ops::Range,
    path::Path,
    sync::{Arc, LazyLock},
};

pub enum Object {
    Text(String),
    Marker(Mark, Option<usize>),
    Rule,
    Math { latex: String, display: bool },
    Mermaid(String),
    Graphic(Graphic),
    Image { url: String, alt: String },
}

pub struct Graphic {
    raster: (tiny_skia::Pixmap, f64, f64),
    kind: GraphicKind,
}

enum GraphicKind {
    Math { latex: String, display: bool },
    Mermaid(String),
}

impl Object {
    pub fn prepare(self, palette: Option<&DiagramPalette>, font_px: f64) -> Option<Self> {
        let graphic = match self {
            Self::Math { latex, display } => Graphic {
                raster: rasterize(&math_svg(&latex, display, font_px)?, 2.)?,
                kind: GraphicKind::Math { latex, display },
            },
            Self::Mermaid(source) => Graphic {
                raster: render_diagram(&source, &diagram_theme(palette))?,
                kind: GraphicKind::Mermaid(source),
            },
            object => return Some(object),
        };
        Some(Self::Graphic(graphic))
    }
}

pub struct Replacement {
    pub source: Range<usize>,
    pub object: Object,
}

enum Size {
    Natural,
    Fill,
    Graphic {
        area: gtk::DrawingArea,
        dimensions: (f64, f64),
        diagram: Option<String>,
    },
}

struct RenderedObject {
    source: Range<usize>,
    anchor: gtk::TextChildAnchor,
    widget: gtk::Widget,
    size: Size,
}

impl RenderedObject {
    fn resize(&self, width: i32) {
        match &self.size {
            Size::Natural => {}
            Size::Fill => self.widget.set_width_request(width),
            Size::Graphic {
                area,
                dimensions: (natural_width, natural_height),
                ..
            } => {
                let scale = (f64::from(width) / natural_width).min(1.);
                area.set_content_width((natural_width * scale).ceil() as i32);
                area.set_content_height((natural_height * scale).ceil() as i32);
            }
        }
    }
}

#[derive(Default)]
pub struct Objects {
    lines: Vec<usize>,
    entries: Vec<RenderedObject>,
    selected: Option<usize>,
    width: i32,
    diagram_palette: Option<DiagramPalette>,
}

impl Objects {
    pub fn palette(&self) -> Option<&DiagramPalette> {
        self.diagram_palette.as_ref()
    }

    pub fn set_diagram_palette(&mut self, palette: DiagramPalette) {
        if self.diagram_palette.as_ref() == Some(&palette) {
            return;
        }
        let theme = diagram_theme(Some(&palette));
        self.diagram_palette = Some(palette);
        for entry in &mut self.entries {
            if let Size::Graphic {
                area,
                dimensions,
                diagram: Some(source),
            } = &mut entry.size
                && let Some((pixmap, width, height)) = render_diagram(source, &theme)
                && set_graphic(area, pixmap, false).is_some()
            {
                *dimensions = (width, height);
                entry.resize(self.width.max(1));
            }
        }
    }

    pub fn refresh_diagrams(
        &self,
        replacements: &mut [Replacement],
        prepared: Option<&DiagramPalette>,
    ) {
        if prepared == self.palette() || replacements.is_empty() {
            return;
        }
        let theme = diagram_theme(self.palette());
        for replacement in replacements {
            if let Object::Graphic(Graphic {
                raster,
                kind: GraphicKind::Mermaid(source),
            }) = &mut replacement.object
                && let Some(rendered) = render_diagram(source, &theme)
            {
                *raster = rendered;
            }
        }
    }

    pub fn render(
        &mut self,
        view: &gtk::TextView,
        src: &str,
        directory: &Path,
        font_px: f64,
        mut replacements: Vec<Replacement>,
        marker_widths: &[i32],
    ) {
        self.entries.clear();
        self.selected = None;
        self.lines = std::iter::once(0)
            .chain(src.match_indices('\n').map(|(byte, _)| byte + 1))
            .collect();
        replacements.sort_by_key(|replacement| replacement.source.start);
        let buffer = view.buffer();

        // Anchors inserted later in the document leave earlier source positions intact.
        for Replacement { mut source, object } in replacements.into_iter().rev() {
            if !matches!(object, Object::Text(_)) {
                source.end =
                    source.start + src[source.clone()].trim_end_matches(['\r', '\n']).len();
            }
            if source.is_empty() {
                continue;
            }
            let diagram = matches!(
                object,
                Object::Graphic(Graphic {
                    kind: GraphicKind::Mermaid(_),
                    ..
                })
            );
            let marker = matches!(object, Object::Marker(_, _));
            let Some((widget, size)) = make_widget(object, directory, font_px, marker_widths)
            else {
                continue;
            };
            let (start_line, start_col) = self.location(source.start);
            let (end_line, end_col) = self.location(source.end);
            let Some(start) = buffer.iter_at_line_index(start_line, start_col) else {
                continue;
            };
            let Some(mut end) = buffer.iter_at_line_index(end_line, end_col) else {
                continue;
            };
            if diagram {
                for tag in ["panel", "top", "bottom"] {
                    buffer.remove_tag_by_name(tag, &start, &end);
                }
            }
            buffer.apply_tag_by_name("hide", &start, &end);
            let tags = if marker { start.tags() } else { Vec::new() };
            let mut insertion = start;
            let anchor = buffer.create_child_anchor(&mut insertion);
            end = buffer.iter_at_child_anchor(&anchor);
            for tag in tags {
                buffer.apply_tag(&tag, &end, &insertion);
            }
            buffer.remove_tag_by_name("hide", &end, &insertion);
            view.add_child_at_anchor(&widget, &anchor);
            let entry = RenderedObject {
                source,
                anchor,
                widget,
                size,
            };
            entry.resize(self.width.max(1));
            self.entries.push(entry);
        }
        self.entries.reverse();
    }

    fn location(&self, byte: usize) -> (i32, i32) {
        let line = self.lines.partition_point(|&start| start <= byte) - 1;
        (line as i32, (byte - self.lines[line]) as i32)
    }

    pub fn resize(&mut self, width: i32) {
        self.width = width.max(1);
        for entry in &self.entries {
            entry.resize(self.width);
        }
    }

    pub fn clear_cursor(&mut self) {
        if let Some(previous) = self.selected.take() {
            self.entries[previous]
                .widget
                .remove_css_class("markdown-object-cursor");
        }
    }

    pub fn cursor(
        &mut self,
        buffer: &gtk::TextBuffer,
        row: i32,
        col: i32,
    ) -> Option<(gtk::TextIter, bool)> {
        self.clear_cursor();
        let line_start = *self.lines.get(row as usize)?;
        let byte = line_start + usize::try_from(col).ok()?;
        let next = self
            .entries
            .partition_point(|entry| entry.source.start <= byte);
        if let Some(index) = next.checked_sub(1)
            && self.entries[index].source.contains(&byte)
        {
            let entry = &self.entries[index];
            entry.widget.add_css_class("markdown-object-cursor");
            self.selected = Some(index);
            return Some((buffer.iter_at_child_anchor(&entry.anchor), false));
        }
        let first = self
            .entries
            .partition_point(|entry| entry.source.start < line_start);
        // GTK measures the object replacement character as three UTF-8 bytes.
        let col = col + (next - first) as i32 * '\u{fffc}'.len_utf8() as i32;
        buffer.iter_at_line_index(row, col).map(|iter| (iter, true))
    }
}

fn make_widget(
    object: Object,
    directory: &Path,
    font_px: f64,
    marker_widths: &[i32],
) -> Option<(gtk::Widget, Size)> {
    match object {
        Object::Text(text) => Some((gtk::Label::new(Some(&text)).upcast(), Size::Natural)),
        Object::Marker(mark, block) => {
            let width = block.map_or(0, |index| marker_widths[index]);
            Some((
                InlineMarker::new(mark, width, font_px).upcast(),
                Size::Natural,
            ))
        }
        Object::Rule => {
            let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
            rule.add_css_class("markdown-rule");
            Some((rule.upcast(), Size::Fill))
        }
        Object::Math { .. } | Object::Mermaid(_) => None,
        Object::Graphic(Graphic { raster, kind }) => {
            let area = gtk::DrawingArea::new();
            let (pixmap, width, height, diagram) = match kind {
                GraphicKind::Math { latex, display } => {
                    let (pixmap, width, height) = raster;
                    area.add_css_class("markdown-math");
                    area.set_tooltip_text(Some(latex.trim()));
                    if display {
                        area.add_css_class("markdown-display-math");
                    }
                    (pixmap, width, height, None)
                }
                GraphicKind::Mermaid(source) => {
                    let (pixmap, width, height) = raster;
                    area.add_css_class("markdown-diagram");
                    (pixmap, width, height, Some(source))
                }
            };
            set_graphic(&area, pixmap, diagram.is_none())?;
            Some((
                area.clone().upcast(),
                Size::Graphic {
                    area,
                    dimensions: (width, height),
                    diagram,
                },
            ))
        }
        Object::Image { url, alt } => {
            let texture = load_image(&url, directory);
            if let Some(texture) = texture {
                let width = f64::from(texture.width());
                let height = f64::from(texture.height());
                let area = gtk::DrawingArea::new();
                area.set_tooltip_text(Some(&alt));
                let surface = cairo_surface_from_texture(&texture)?;
                area.set_draw_func(move |_, ctx, width, height| {
                    ctx.scale(
                        f64::from(width) / f64::from(surface.width()),
                        f64::from(height) / f64::from(surface.height()),
                    );
                    if ctx.set_source_surface(&surface, 0., 0.).is_ok() {
                        let _ = ctx.paint();
                    }
                });
                Some((
                    area.clone().upcast(),
                    Size::Graphic {
                        area,
                        dimensions: (width, height),
                        diagram: None,
                    },
                ))
            } else {
                Some((gtk::Label::new(Some(&alt)).upcast(), Size::Natural))
            }
        }
    }
}

fn diagram_theme(palette: Option<&DiagramPalette>) -> mermaid_rs_renderer::Theme {
    let Some(palette) = palette else {
        return mermaid_rs_renderer::Theme::modern();
    };
    let DiagramPalette {
        background,
        foreground,
        muted,
        border,
        accent,
        secondary,
    } = palette;
    mermaid_rs_renderer::Theme {
        background: background.clone(),
        primary_color: muted.clone(),
        primary_text_color: foreground.clone(),
        primary_border_color: secondary.clone(),
        line_color: secondary.clone(),
        secondary_color: muted.clone(),
        tertiary_color: background.clone(),
        edge_label_background: background.clone(),
        cluster_background: muted.clone(),
        cluster_border: border.clone(),
        sequence_actor_fill: muted.clone(),
        sequence_actor_border: secondary.clone(),
        sequence_actor_line: secondary.clone(),
        sequence_note_fill: background.clone(),
        sequence_note_border: accent.clone(),
        sequence_activation_fill: muted.clone(),
        sequence_activation_border: secondary.clone(),
        text_color: foreground.clone(),
        git_commit_label_color: foreground.clone(),
        git_commit_label_background: muted.clone(),
        git_tag_label_color: foreground.clone(),
        git_tag_label_background: muted.clone(),
        git_tag_label_border: accent.clone(),
        pie_title_text_color: foreground.clone(),
        pie_section_text_color: foreground.clone(),
        pie_legend_text_color: foreground.clone(),
        pie_stroke_color: border.clone(),
        pie_outer_stroke_color: border.clone(),
        ..mermaid_rs_renderer::Theme::modern()
    }
}

fn render_diagram(
    source: &str,
    theme: &mermaid_rs_renderer::Theme,
) -> Option<(tiny_skia::Pixmap, f64, f64)> {
    let options = mermaid_rs_renderer::RenderOptions {
        theme: theme.clone(),
        ..Default::default()
    };
    let svg = mermaid_rs_renderer::render_strict(source, options).ok()?;
    rasterize(&svg, 2.)
}

#[cfg(test)]
pub fn verify_diagram_palette(palette: &DiagramPalette) {
    let theme = diagram_theme(Some(palette));
    for source in [
        "flowchart LR\nA[Start] --> B[Finish]",
        "sequenceDiagram\nparticipant A\nparticipant B\nA->>B: Hello",
    ] {
        let (pixels, _, _) = render_diagram(source, &theme).unwrap();
        let background = gdk::RGBA::parse(&palette.background).unwrap();
        assert!(pixels.pixels().iter().any(|pixel| {
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
                == [
                    background.red(),
                    background.green(),
                    background.blue(),
                    background.alpha(),
                ]
                .map(|channel| (channel * 255.).round() as u8)
        }));
    }
}

fn math_svg(latex: &str, display: bool, font_px: f64) -> Option<String> {
    let nodes = ratex_parser::parse(latex.trim()).ok()?;
    if nodes.is_empty() {
        return None;
    }
    let options = LayoutOptions {
        style: if display {
            MathStyle::Display
        } else {
            MathStyle::Text
        },
        ..Default::default()
    };
    let formula = to_display_list(&layout(&nodes, &options));
    Some(render_to_svg_with_color_syntax(
        &formula,
        &SvgOptions {
            // RaTeX declares the SVG's dimensions in points.
            font_size: font_px * 0.75,
            padding: if display { 6. } else { 1. },
            embed_glyphs: true,
            ..Default::default()
        },
        SvgColorSyntax::Rgb,
    ))
}

static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

fn rasterize(svg: &str, scale: f32) -> Option<(tiny_skia::Pixmap, f64, f64)> {
    let options = usvg::Options {
        fontdb: FONTS.clone(),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            ..Default::default()
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).ok()?;
    let size = tree.size();
    let scale = scale.min(4096. / size.width().max(size.height()));
    let width = (size.width() * scale).ceil() as u32;
    let height = (size.height() * scale).ceil() as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    if pixmap.pixels().iter().all(|pixel| pixel.alpha() == 0) {
        return None;
    }
    Some((pixmap, f64::from(size.width()), f64::from(size.height())))
}

fn set_graphic(area: &gtk::DrawingArea, pixmap: tiny_skia::Pixmap, math: bool) -> Option<()> {
    let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
    let mut pixels = pixmap.take();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let argb = u32::from_be_bytes([pixel[3], pixel[0], pixel[1], pixel[2]]);
        pixel.copy_from_slice(&argb.to_ne_bytes());
    }
    let surface = cairo::ImageSurface::create_for_data(
        pixels,
        cairo::Format::ARgb32,
        width,
        height,
        width * 4,
    )
    .ok()?;
    area.set_draw_func(move |widget, ctx, width, height| {
        ctx.scale(
            f64::from(width) / f64::from(surface.width()),
            f64::from(height) / f64::from(surface.height()),
        );
        if math {
            let color = widget.style_context().color();
            ctx.set_source_rgba(
                color.red().into(),
                color.green().into(),
                color.blue().into(),
                color.alpha().into(),
            );
            let _ = ctx.mask_surface(&surface, 0., 0.);
        } else if ctx.set_source_surface(&surface, 0., 0.).is_ok() {
            let _ = ctx.paint();
        }
    });
    area.queue_draw();
    Some(())
}

fn load_image(url: &str, directory: &Path) -> Option<gdk::Texture> {
    if let Some(encoded) = url.strip_prefix("data:image/png;base64,") {
        let loader = gtk::gdk_pixbuf::PixbufLoader::with_type("png").ok()?;
        loader.write(&glib::base64_decode(encoded)).ok()?;
        loader.close().ok()?;
        return loader
            .pixbuf()
            .map(|pixbuf| gdk::Texture::for_pixbuf(&pixbuf));
    }
    if url.contains(':') || url.starts_with("//") {
        return None;
    }
    let path = glib::uri_unescape_string(url, None::<&str>)?;
    let file = gtk::gio::File::for_path(directory.join(path.as_str()));
    let info = file
        .query_info(
            "standard::type",
            gtk::gio::FileQueryInfoFlags::NONE,
            gtk::gio::Cancellable::NONE,
        )
        .ok()?;
    if info.file_type() != gtk::gio::FileType::Regular {
        return None;
    }
    gdk::Texture::from_file(&file).ok()
}

fn cairo_surface_from_texture(texture: &gdk::Texture) -> Option<cairo::ImageSurface> {
    let (width, height) = (texture.width(), texture.height());
    let stride = cairo::Format::ARgb32.stride_for_width(width as u32).ok()?;
    let mut data = vec![0; (stride as usize).checked_mul(height as usize)?];
    texture.download(&mut data, stride as usize);
    cairo::ImageSurface::create_for_data(data, cairo::Format::ARgb32, width, height, stride).ok()
}
