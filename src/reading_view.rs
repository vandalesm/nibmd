use gtk::{glib, graphene, prelude::*, subclass::prelude::*};

pub const QUOTE_INSET: i32 = 16;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ReadingView;

    #[glib::object_subclass]
    impl ObjectSubclass for ReadingView {
        const NAME: &'static str = "NibmdReadingView";
        type Type = super::ReadingView;
        type ParentType = gtk::TextView;
    }

    impl ObjectImpl for ReadingView {}
    impl WidgetImpl for ReadingView {}

    impl TextViewImpl for ReadingView {
        fn snapshot_layer(&self, layer: gtk::TextViewLayer, snapshot: gtk::Snapshot) {
            self.parent_snapshot_layer(layer, snapshot.clone());
            if layer != gtk::TextViewLayer::BelowText {
                return;
            }

            let view = self.obj();
            let tags = view.buffer().tag_table();
            let (Some(quote), Some(nested)) = (tags.lookup("quote"), tags.lookup("quote-nested"))
            else {
                return;
            };
            let color = view
                .style_context()
                .lookup_color("nibmd_quote_rule")
                .unwrap_or_else(|| view.style_context().color());
            let visible = view.visible_rect();
            let (mut line, _) = view.line_at_y(visible.y());
            loop {
                let (top, height) = view.line_yrange(&line);
                if top >= visible.y() + visible.height() {
                    break;
                }
                if line.has_tag(&quote) && height > 0 {
                    let x = view.left_margin() as f32;
                    snapshot.append_color(
                        &color,
                        &graphene::Rect::new(x, top as f32, 2., height as f32),
                    );
                    if line.has_tag(&nested) {
                        snapshot.append_color(
                            &color,
                            &graphene::Rect::new(
                                x + QUOTE_INSET as f32,
                                top as f32,
                                2.,
                                height as f32,
                            ),
                        );
                    }
                }
                if !line.forward_line() {
                    break;
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct ReadingView(ObjectSubclass<imp::ReadingView>)
        @extends gtk::TextView, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

impl ReadingView {
    pub fn new(buffer: &gtk::TextBuffer) -> Self {
        glib::Object::builder()
            .property("buffer", buffer)
            .property("editable", false)
            .property("cursor-visible", false)
            .property("focusable", false)
            .property("top-margin", 48i32)
            .property("bottom-margin", 48i32)
            .property("pixels-below-lines", 6i32)
            .property("wrap-mode", gtk::WrapMode::WordChar)
            .build()
    }
}

// GTK 4.24 can abort in gtk_text_iter_set_visible_line_index when its
// pointer hit test crosses invisible Markdown. Use the inverse mapping
// (buffer position to rectangle) and keep pointer events off the TextView.
pub fn enable_selection(scroll: &gtk::ScrolledWindow, view: &gtk::TextView) {
    view.set_can_target(false);
    scroll.set_cursor_from_name(Some("text"));
    let drag = gtk::GestureDrag::new();
    let page = view.clone();
    drag.connect_drag_begin(move |_, x, y| {
        page.buffer().place_cursor(&pointer_iter(&page, x, y));
    });
    let page = view.clone();
    drag.connect_drag_update(move |drag, dx, dy| {
        if let Some((x, y)) = drag.start_point() {
            let buf = page.buffer();
            let anchor = buf.iter_at_mark(&buf.selection_bound());
            let end = pointer_iter(&page, x + dx, y + dy);
            buf.select_range(&end, &anchor);
        }
    });
    scroll.add_controller(drag);
}

pub(crate) fn pointer_iter(view: &gtk::TextView, x: f64, y: f64) -> gtk::TextIter {
    let (x, y) = view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
    let (mut pos, _) = view.line_at_y(y);
    let hidden = view.buffer().tag_table().lookup("hide").unwrap();
    let mut best = pos;
    let mut distance = (i32::MAX, i32::MAX);
    loop {
        if !pos.ends_line() && pos.has_tag(&hidden) {
            let line = pos.line();
            pos.forward_to_tag_toggle(Some(&hidden));
            if pos.line() != line {
                break;
            }
            continue;
        }
        // Cursor locations account for hidden bytes before this position.
        // iter_location can instead return a rectangle shifted by those bytes.
        let (caret, _) = view.cursor_locations(Some(&pos));
        let vertical = (caret.y() - y)
            .max(y - caret.y() - caret.height() + 1)
            .max(0);
        if caret.y() > y && vertical > distance.0 {
            break;
        }
        let d = (vertical, (x - caret.x()).abs());
        if d < distance {
            best = pos;
            distance = d;
        }
        if distance == (0, 0) || pos.ends_line() {
            break;
        }
        pos.forward_cursor_position();
    }
    best
}
