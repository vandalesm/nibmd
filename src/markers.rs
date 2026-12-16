use gtk::{glib, graphene, pango, prelude::*, subclass::prelude::*};

pub enum Mark {
    Text(String),
    Task(bool),
    Reference(usize),
    Footnote(usize),
}

struct Marker {
    mark: Mark,
    width: i32,
    gap: i32,
    lift: i32,
    square: i32,
}

mod imp {
    use super::*;
    use std::cell::OnceCell;

    #[derive(Default)]
    pub struct InlineMarker {
        pub(super) marker: OnceCell<Marker>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for InlineMarker {
        const NAME: &'static str = "NibmdInlineMarker";
        type Type = super::InlineMarker;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for InlineMarker {}

    impl WidgetImpl for InlineMarker {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let widget = self.obj();
            let marker = self.marker.get().unwrap();
            let (width, height) = match &marker.mark {
                Mark::Task(_) => (marker.width, marker.square + marker.lift),
                mark => {
                    let layout = layout(&widget, mark);
                    let (width, _) = layout.pixel_size();
                    (
                        marker.width.max(width + marker.gap),
                        baseline(&layout) + marker.lift,
                    )
                }
            };
            let size = if orientation == gtk::Orientation::Horizontal {
                width
            } else {
                height
            };
            (size, size, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let marker = self.marker.get().unwrap();
            let mark = &marker.mark;
            let color = widget.style_context().color();
            match mark {
                Mark::Task(checked) => {
                    let x = (widget.width() - marker.gap - marker.square) as f64;
                    let y = (widget.height() - marker.lift - marker.square) as f64;
                    let length = f64::from(marker.square);
                    let ctx = snapshot.append_cairo(&graphene::Rect::new(
                        0.,
                        0.,
                        widget.width() as f32,
                        widget.height() as f32,
                    ));
                    ctx.set_source_rgba(
                        color.red().into(),
                        color.green().into(),
                        color.blue().into(),
                        color.alpha().into(),
                    );
                    ctx.set_line_width(1.25);
                    let x0 = x + 0.75;
                    let y0 = y + 0.75;
                    let x1 = x + length - 0.75;
                    let y1 = y + length - 0.75;
                    let radius = 2.;
                    use std::f64::consts::{FRAC_PI_2, PI};
                    ctx.arc(x1 - radius, y0 + radius, radius, -FRAC_PI_2, 0.);
                    ctx.arc(x1 - radius, y1 - radius, radius, 0., FRAC_PI_2);
                    ctx.arc(x0 + radius, y1 - radius, radius, FRAC_PI_2, PI);
                    ctx.arc(x0 + radius, y0 + radius, radius, PI, 3. * FRAC_PI_2);
                    ctx.close_path();
                    let _ = ctx.stroke();
                    if *checked {
                        ctx.set_line_cap(gtk::cairo::LineCap::Round);
                        ctx.set_line_join(gtk::cairo::LineJoin::Round);
                        ctx.move_to(x + length * 0.27, y + length * 0.51);
                        ctx.line_to(x + length * 0.44, y + length * 0.68);
                        ctx.line_to(x + length * 0.74, y + length * 0.35);
                        let _ = ctx.stroke();
                    }
                }
                mark => {
                    let layout = layout(&widget, mark);
                    let (width, _) = layout.pixel_size();
                    snapshot.save();
                    snapshot.translate(&graphene::Point::new(
                        (widget.width() - width - marker.gap) as f32,
                        (widget.height() - baseline(&layout) - marker.lift) as f32,
                    ));
                    snapshot.append_layout(&layout, &color);
                    snapshot.restore();
                }
            }
        }
    }

    fn layout(widget: &super::InlineMarker, mark: &Mark) -> pango::Layout {
        match mark {
            Mark::Text(text) => widget.create_pango_layout(Some(text)),
            Mark::Reference(number) => widget.create_pango_layout(Some(&number.to_string())),
            Mark::Footnote(number) => widget.create_pango_layout(Some(&format!("{number}."))),
            Mark::Task(_) => unreachable!(),
        }
    }

    fn baseline(layout: &pango::Layout) -> i32 {
        (layout.baseline() + pango::SCALE - 1) / pango::SCALE
    }
}

glib::wrapper! {
    pub struct InlineMarker(ObjectSubclass<imp::InlineMarker>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl InlineMarker {
    #[cfg(test)]
    pub fn mark(&self) -> &Mark {
        &self.imp().marker.get().unwrap().mark
    }

    pub fn new(mark: Mark, width: i32, font_px: f64) -> Self {
        let widget: Self = glib::Object::builder()
            .property("can-target", false)
            .build();
        let (class, label, gap, lift) = match &mark {
            Mark::Text(text) => (
                "markdown-list-marker",
                text.clone(),
                (font_px * 0.4).round() as i32,
                0,
            ),
            Mark::Task(checked) => {
                if *checked {
                    widget.add_css_class("checked");
                }
                (
                    "markdown-task",
                    if *checked {
                        "Completed task"
                    } else {
                        "Open task"
                    }
                    .into(),
                    (font_px * 0.4).round() as i32,
                    1,
                )
            }
            Mark::Footnote(number) => (
                "markdown-footnote-marker",
                format!("Footnote {number}"),
                (font_px * 0.4).round() as i32,
                0,
            ),
            Mark::Reference(number) => (
                "markdown-footnote-reference",
                format!("Footnote {number}"),
                0,
                (font_px * 0.3).round() as i32,
            ),
        };
        widget.add_css_class(class);
        widget.update_property(&[gtk::accessible::Property::Label(&label)]);
        let marker = Marker {
            mark,
            width,
            gap,
            lift,
            square: (font_px * 0.72).round() as i32,
        };
        assert!(widget.imp().marker.set(marker).is_ok());
        widget
    }
}
