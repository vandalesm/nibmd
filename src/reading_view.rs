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
