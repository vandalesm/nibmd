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
    path::PathBuf,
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
    let file = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "untitled.md".into());
    gtk::init()?;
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
    let win = gtk::Window::builder()
        .title("NibMD")
        .default_width(960)
        .default_height(740)
        .build();
    let stack = gtk::Stack::builder().vexpand(true).build();
    let footer = gtk::Label::builder().name("footer").xalign(0.).build();
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    let sizing = gtk::DrawingArea::builder().can_target(false).build();
    overlay.add_overlay(&sizing);
    layout.append(&overlay);
    layout.append(&footer);
    win.set_child(Some(&layout));
    let buf = page::make();
    let preview = Rc::new(RefCell::new(page::Preview::default()));
    let themed_preview = preview.clone();
    let _theme_monitors = theme::install(style.clone(), buf.clone(), &win, move |palette| {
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
    let mut child = Command::new("nvim")
        .args(["--embed", "--"])
        .arg(file)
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
                config_file("keymaps.lua").to_string_lossy().as_ref().into(),
            ]),
        ],
    );
    let keyboard = gtk::EventControllerKey::new();
    keyboard.set_propagation_phase(gtk::PropagationPhase::Capture);
    let input = ed.clone();
    let mouse = buf.clone();
    let pages = stack.clone();
    keyboard.connect_key_pressed(move |_, k, _, m| {
        if let Some(s) = key(k, m) {
            if pages.visible_child_name().as_deref() == Some("page")
                && let Some((start, end)) = mouse.selection_bounds()
            {
                if matches!(s.as_str(), "<C-c>" | "<C-C>") {
                    copy_text(&pages.clipboard(), &mouse.text(&start, &end, false));
                    return glib::Propagation::Stop;
                }
                mouse.place_cursor(&end);
            }
            input.input(&s)
        }
        glib::Propagation::Stop
    });
    win.add_controller(keyboard);
    let close = ed.clone();
    win.connect_close_request(move |_| {
        close.send("nvim_command", vec!["NibClose".into()]);
        glib::Propagation::Stop
    });
    let width = style
        .get("width_ch")
        .and_then(|v| v.as_integer())
        .unwrap_or(72)
        .clamp(20, 180) as i32;
    let resize_preview = preview.clone();
    let page = view.clone();
    let measure = label.clone();
    sizing.connect_resize(move |_, x, y| {
        let now = (x, y);
        let margin = ((now.0 - width * px as i32 / 2) / 2).max(16);
        page.set_left_margin(margin);
        page.set_right_margin(margin);
        resize_preview.borrow_mut().resize(now.0 - 2 * margin);
        let (cw, ch) = measure.create_pango_layout(Some("M")).pixel_size();
        ed.send(
            "nvim_ui_try_resize",
            vec![
                (now.0 / cw.max(1)).max(20).into(),
                (now.1 / ch.max(1)).max(4).into(),
            ],
        );
    });
    let run = glib::MainLoop::new(None, false);
    let done = run.clone();
    glib::spawn_future_local(async move {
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
                                .render(&view, text, directory, px as f64);
                        }
                        let mut preview = preview.borrow_mut();
                        buf.remove_tag_by_name("visual", &buf.start_iter(), &buf.end_iter());
                        if let Some(spans) = a[8].as_array() {
                            for span in spans {
                                let [line, first, last] =
                                    [0, 1, 2].map(|i: usize| span[i].as_i64().unwrap() as i32);
                                preview.highlight_selection(&buf, line, first, last);
                            }
                        }
                        buf.remove_tag_by_name("cursor", &buf.start_iter(), &buf.end_iter());
                        if let Some((mut pos, show_text_cursor)) = preview.cursor(&buf, row, col) {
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
        done.quit()
    });
    win.present();
    run.run();
    Ok(())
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
