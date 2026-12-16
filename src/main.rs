mod browser;
mod cli;
mod grid;
mod highlight;
mod markers;
mod page;
mod preview_objects;
mod reading_view;
mod table;
mod theme;
use gtk::{gdk, glib, prelude::*};
use rmpv::Value as V;
use std::{
    cell::RefCell,
    io::Write,
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    rc::Rc,
};

#[derive(Clone)]
struct Editor(Rc<RefCell<ChildStdin>>);
impl Editor {
    fn send(&self, name: &str, args: Vec<V>) {
        let mut w = self.0.borrow_mut();
        let msg = V::Array(vec![2.into(), name.into(), V::Array(args)]);
        if let Err(e) = rmpv::encode::write_value(&mut *w, &msg) {
            eprintln!("{e}")
        }
        let _ = w.flush();
    }
    fn input(&self, s: &str) {
        self.send("nvim_input", vec![s.into()])
    }
}

fn key(k: gdk::Key, m: gdk::ModifierType) -> Option<String> {
    use gdk::ModifierType as M;
    let ctrl = m.contains(M::CONTROL_MASK);
    let alt = m.contains(M::ALT_MASK);
    let shift = m.contains(M::SHIFT_MASK);
    let name = k.name()?;
    let mut special = true;
    let key = match name.as_str() {
        "Return" | "KP_Enter" => "CR".into(),
        "Escape" => "Esc".into(),
        "BackSpace" => "BS".into(),
        "ISO_Left_Tab" | "Tab" => "Tab".into(),
        "Delete" => "Del".into(),
        "Page_Up" => "PageUp".into(),
        "Page_Down" => "PageDown".into(),
        "Up" | "Down" | "Left" | "Right" | "Home" | "End" | "Insert" => name.to_string(),
        s if s.starts_with('F') && s[1..].parse::<u8>().is_ok() => s.into(),
        _ => {
            special = false;
            let c = k.to_unicode()?;
            if !ctrl && !alt {
                return Some(if c == '<' {
                    "<LT>".into()
                } else {
                    c.to_string()
                });
            }
            if c == ' ' {
                "Space".into()
            } else {
                c.to_string()
            }
        }
    };
    Some(format!(
        "<{}{}{}{}>",
        if ctrl { "C-" } else { "" },
        if alt { "A-" } else { "" },
        if special && shift { "S-" } else { "" },
        key
    ))
}

fn copy_text(clipboard: &gdk::Clipboard, text: &str) {
    clipboard.set_text(text);
    if std::env::var_os("NIBMD_TRACE").is_some() {
        eprintln!("copied {} bytes", text.len());
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let launch = cli::parse(std::env::args_os().skip(1))?;
    if matches!(launch, cli::Launch::Help) {
        print!("{}", cli::HELP);
        return Ok(());
    }

    gtk::init()?;
    let win = gtk::Window::builder()
        .title("NibMD")
        .default_width(960)
        .default_height(740)
        .build();
    let pages = gtk::Stack::new();
    win.set_child(Some(&pages));
    let (document, _theme_monitors) = DocumentView::new(&win);
    pages.add_named(&document.layout, Some("document"));

    let run = glib::MainLoop::new(None, false);
    let quit = run.clone();
    let close = document.clone();
    win.connect_close_request(move |_| {
        if !close.close() {
            quit.quit();
        }
        glib::Propagation::Stop
    });

    match launch {
        cli::Launch::File(path) => {
            let quit = run.clone();
            document.open(&path, false, move || quit.quit())?;
        }
        cli::Launch::Browse { root, depth, query } => {
            let browser = browser::Browser::new(&root, depth, &query)?;
            pages.add_named(&browser.layout, Some("browser"));
            pages.set_visible_child_name("browser");
            let list = browser.list.downgrade();
            let initial_focus = list.clone();
            glib::idle_add_local_once(move || {
                if let Some(list) = initial_focus.upgrade() {
                    browser::focus_results(&list);
                }
            });

            let pages = pages.downgrade();
            let status = browser.status.downgrade();
            browser.connect_open(move |path| {
                let Some(pages) = pages.upgrade() else { return };
                let return_pages = pages.clone();
                let list = list.clone();
                match document.open(path, true, move || {
                    return_pages.set_visible_child_name("browser");
                    if let Some(list) = list.upgrade() {
                        browser::focus_results(&list);
                    }
                }) {
                    Ok(()) => pages.set_visible_child_name("document"),
                    Err(error) => {
                        if let Some(status) = status.upgrade() {
                            status.set_text(&format!("Could not open {}: {error}", path.display()));
                        }
                    }
                }
            });
        }
        cli::Launch::Help => unreachable!(),
    }
    win.present();
    run.run();
    win.destroy();
    Ok(())
}

struct DocumentView {
    layout: gtk::Box,
    stack: gtk::Stack,
    footer: gtk::Label,
    buf: gtk::TextBuffer,
    view: gtk::TextView,
    label: gtk::Label,
    sizing: gtk::DrawingArea,
    preview: Rc<RefCell<page::Preview>>,
    editor: RefCell<Option<Editor>>,
    keymaps: PathBuf,
    px: i64,
}

impl DocumentView {
    fn new(win: &gtk::Window) -> (Rc<Self>, Vec<gtk::gio::FileMonitor>) {
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| glib::home_dir().join(".config"));
        let config_file = |name: &str| {
            let path = config_home.join("nibmd").join(name);
            let legacy = config_home.join("nib").join(name);
            if !path.exists() && legacy.is_file() {
                legacy
            } else {
                path
            }
        };
        let style = std::fs::read_to_string(config_file("style.toml"))
            .unwrap_or_default()
            .parse::<toml::Table>()
            .unwrap_or_else(|e| {
                eprintln!("{e}");
                Default::default()
            });
        let px = style
            .get("body_px")
            .and_then(|v| v.as_integer())
            .unwrap_or(18)
            .clamp(10, 60);
        let font = style
            .get("body_font")
            .and_then(|v| v.as_str())
            .filter(|s| s.chars().all(|c| c.is_alphanumeric() || " -".contains(c)))
            .unwrap_or("sans-serif");
        let css = gtk::CssProvider::new();
        css.load_from_data(&format!("textview {{font: {px}px {font};}} #grid {{font: 16px monospace; background:#191c20;}} #footer {{font: 12px monospace; padding: 10px 20px;}}"));
        gtk::style_context_add_provider_for_display(&gdk::Display::default().unwrap(), &css, 800);
        let stack = gtk::Stack::builder().vexpand(true).build();
        let footer = gtk::Label::builder().name("footer").xalign(0.).build();
        let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&stack));
        let sizing = gtk::DrawingArea::builder().can_target(false).build();
        overlay.add_overlay(&sizing);
        layout.append(&overlay);
        layout.append(&footer);
        let buf = page::make();
        let preview = Rc::new(RefCell::new(page::Preview::default()));
        let themed_preview = preview.clone();
        let theme_monitors = theme::install(style.clone(), buf.clone(), win, move |palette| {
            themed_preview.borrow_mut().set_diagram_palette(palette);
        });
        let view = reading_view::ReadingView::new(&buf).upcast::<gtk::TextView>();
        let scroll = gtk::ScrolledWindow::builder().child(&view).build();
        crate::reading_view::enable_selection(&scroll, &view);
        let label = gtk::Label::builder()
            .name("grid")
            .xalign(0.)
            .yalign(0.)
            .build();
        let grid_box = gtk::ScrolledWindow::builder()
            .child(&label)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::External)
            .build();
        stack.add_named(&grid_box, Some("source"));
        stack.add_named(&scroll, Some("page"));
        let document = Rc::new(Self {
            layout,
            stack,
            footer,
            buf,
            view,
            label,
            sizing,
            preview,
            editor: RefCell::new(None),
            keymaps: config_file("keymaps.lua"),
            px,
        });
        let keyboard = gtk::EventControllerKey::new();
        keyboard.set_propagation_phase(gtk::PropagationPhase::Capture);
        let input = Rc::downgrade(&document);
        keyboard.connect_key_pressed(move |_, k, _, m| {
            let Some(document) = input.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let editor = document.editor.borrow();
            let Some(editor) = editor.as_ref().filter(|_| document.layout.is_mapped()) else {
                return glib::Propagation::Proceed;
            };
            if let Some(s) = key(k, m) {
                if document.stack.visible_child_name().as_deref() == Some("page")
                    && let Some((start, end)) = document.buf.selection_bounds()
                {
                    if matches!(s.as_str(), "<C-c>" | "<C-C>") {
                        copy_text(
                            &document.view.clipboard(),
                            &document.buf.text(&start, &end, false),
                        );
                        return glib::Propagation::Stop;
                    }
                    document.buf.place_cursor(&end);
                }
                editor.input(&s)
            }
            glib::Propagation::Stop
        });
        win.add_controller(keyboard);
        let width = style
            .get("width_ch")
            .and_then(|v| v.as_integer())
            .unwrap_or(72)
            .clamp(20, 180) as i32;
        let resized = Rc::downgrade(&document);
        document.sizing.connect_resize(move |_, x, y| {
            let Some(document) = resized.upgrade() else {
                return;
            };
            let margin = ((x - width * px as i32 / 2) / 2).max(16);
            document.view.set_left_margin(margin);
            document.view.set_right_margin(margin);
            document.preview.borrow_mut().resize(x - 2 * margin);
            document.resize_editor(x, y);
        });
        (document, theme_monitors)
    }

    fn resize_editor(&self, width: i32, height: i32) {
        if let Some(editor) = self.editor.borrow().as_ref() {
            let (cw, ch) = self.label.create_pango_layout(Some("M")).pixel_size();
            editor.send(
                "nvim_ui_try_resize",
                vec![
                    (width / cw.max(1)).max(20).into(),
                    (height / ch.max(1)).max(4).into(),
                ],
            );
        }
    }

    fn close(&self) -> bool {
        if let Some(editor) = self.editor.borrow().as_ref() {
            editor.send("nvim_command", vec!["NibClose".into()]);
            true
        } else {
            false
        }
    }

    fn open(
        self: &Rc<Self>,
        path: &Path,
        from_browser: bool,
        on_close: impl FnOnce() + 'static,
    ) -> std::io::Result<()> {
        let mut child = Command::new("nvim")
            .args(["--embed", "--"])
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let ed = Editor(Rc::new(RefCell::new(child.stdin.take().unwrap())));
        let mut reader = std::io::BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = async_channel::bounded(64);
        std::thread::spawn(move || {
            while let Ok(v) = rmpv::decode::read_value(&mut reader) {
                if tx.send_blocking(v).is_err() {
                    break;
                }
            }
            if let Ok(status) = child.wait()
                && !status.success()
            {
                eprintln!("Neovim exited with {status}")
            }
        });
        ed.send(
            "nvim_ui_attach",
            vec![
                90.into(),
                32.into(),
                V::Map(vec![
                    ("ext_linegrid".into(), true.into()),
                    ("rgb".into(), true.into()),
                ]),
            ],
        );
        ed.send(
            "nvim_exec_lua",
            vec![
                include_str!("editor.lua").into(),
                V::Array(vec![
                    self.keymaps.to_string_lossy().as_ref().into(),
                    from_browser.into(),
                ]),
            ],
        );
        self.stack.set_visible_child_name("source");
        self.label.set_text("");
        self.footer.set_text("");
        self.editor.replace(Some(ed));
        if self.sizing.width() > 0 {
            self.resize_editor(self.sizing.width(), self.sizing.height());
        }
        let document = self.clone();
        glib::spawn_future_local(async move {
            document.read_messages(rx).await;
            document.editor.replace(None);
            on_close();
        });
        Ok(())
    }

    async fn read_messages(&self, rx: async_channel::Receiver<V>) {
        let Self {
            label,
            stack,
            footer,
            view,
            buf,
            preview,
            px,
            ..
        } = self;
        let mut grid = grid::Grid::default();
        let mut reading = false;
        while let Ok(msg) = rx.recv().await {
            let a = &msg[2];
            match msg[1].as_str() {
                Some("redraw") => {
                    if grid.update(a.as_array().unwrap()) && !reading {
                        label.set_markup(&grid.markup())
                    }
                }
                Some("nibmd_copy") => {
                    if let Some(text) = a[0].as_str() {
                        copy_text(&view.clipboard(), text);
                    }
                }
                Some("nibmd") => {
                    reading = a[0].as_bool() == Some(true);
                    let row = a[2].as_i64().unwrap() as i32 - 1;
                    let col = a[3].as_i64().unwrap() as i32;
                    if reading {
                        if let Some(text) = a[4].as_str() {
                            let path = std::path::Path::new(a[7].as_str().unwrap_or(""));
                            let directory =
                                path.parent().unwrap_or_else(|| std::path::Path::new("."));
                            preview
                                .borrow_mut()
                                .render(view, text, directory, *px as f64);
                        }
                        let mut preview = preview.borrow_mut();
                        buf.remove_tag_by_name("visual", &buf.start_iter(), &buf.end_iter());
                        if let Some(spans) = a[8].as_array() {
                            for span in spans {
                                let [line, first, last] =
                                    [0, 1, 2].map(|i: usize| span[i].as_i64().unwrap() as i32);
                                preview.highlight_selection(buf, line, first, last);
                            }
                        }
                        buf.remove_tag_by_name("cursor", &buf.start_iter(), &buf.end_iter());
                        if let Some((mut pos, show_text_cursor)) = preview.cursor(buf, row, col) {
                            if show_text_cursor {
                                let hidden = buf.tag_table().lookup("hide").unwrap();
                                if pos.has_tag(&hidden) {
                                    let start = pos;
                                    pos.forward_to_tag_toggle(Some(&hidden));
                                    if pos.ends_line() {
                                        pos = start;
                                        pos.backward_to_tag_toggle(Some(&hidden));
                                        pos.backward_char();
                                    }
                                }
                                let mut end = pos;
                                end.forward_char();
                                buf.apply_tag_by_name("cursor", &pos, &end);
                            }
                            view.scroll_to_iter(&mut pos, 0.15, false, 0., 0.);
                        }
                        stack.set_visible_child_name("page");
                    } else {
                        label.set_markup(&grid.markup());
                        stack.set_visible_child_name("source")
                    }
                    let mode = match a[1].as_str().unwrap_or("") {
                        "n" => "NORMAL",
                        "i" => "INSERT",
                        "v" | "V" | "\x16" => "VISUAL",
                        "c" => "COMMAND",
                        "R" => "REPLACE",
                        other => other,
                    };
                    if std::env::var_os("NIBMD_TRACE").is_some() {
                        eprintln!("{mode} preview={reading}");
                    }
                    footer.set_text(&format!(
                        "{}    {}{}    {}:{}",
                        if reading && mode == "VISUAL" {
                            "READ VISUAL"
                        } else if reading {
                            "READ"
                        } else {
                            mode
                        },
                        a[5].as_str().unwrap_or(""),
                        if a[6].as_bool() == Some(true) {
                            "  ●"
                        } else {
                            ""
                        },
                        row + 1,
                        col + 1
                    ));
                }
                _ => {}
            }
        }
    }
}

#[test]
fn keys() {
    use gdk::{Key as K, ModifierType as M};
    for (k, m, s) in [
        (K::Escape, M::empty(), "<Esc>"),
        (K::less, M::SHIFT_MASK, "<LT>"),
        (K::v, M::CONTROL_MASK, "<C-v>"),
        (K::j, M::ALT_MASK, "<A-j>"),
        (K::colon, M::SHIFT_MASK, ":"),
    ] {
        assert_eq!(key(k, m).as_deref(), Some(s))
    }
}
