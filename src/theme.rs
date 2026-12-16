use gtk::{gdk, gio, glib, prelude::*};
use std::{path::Path, rc::Rc};

fn read_palette(path: &Path) -> toml::Table {
    let mut colors = toml::Table::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(['"', '\'']);
            colors.insert(key.trim().to_owned(), value.into());
        }
    }
    colors
}

fn apply(
    style: &toml::Table,
    system: &toml::Table,
    buf: &gtk::TextBuffer,
    css: &gtk::CssProvider,
    context: &gtk::StyleContext,
) {
    let choice = style.get("theme").and_then(|s| s.as_str());
    let auto = !matches!(choice, Some("light" | "dark"));
    let system_value = |key: &str| system.get(key).and_then(|s| s.as_str());
    let gtk_color = |name: &str| context.lookup_color(name).map(|v| v.to_string());
    let dark = match if auto { system_value("mode") } else { choice } {
        Some("dark") => true,
        Some("light") => false,
        _ => gtk::Settings::default().is_some_and(|s| {
            s.is_gtk_application_prefer_dark_theme()
                || s.gtk_theme_name()
                    .is_some_and(|n| n.to_lowercase().contains("dark"))
        }),
    };
    let palette = if dark { "dark" } else { "light" };
    let color = |key: &str, omarchy: &str, gtk_name: &str, default: &str| {
        style
            .get(palette)
            .and_then(|v| v.get(key))
            .and_then(|v| v.as_str())
            .filter(|s| gdk::RGBA::parse(*s).is_ok())
            .map(str::to_owned)
            .or_else(|| {
                if auto {
                    system_value(omarchy)
                        .filter(|s| gdk::RGBA::parse(*s).is_ok())
                        .map(str::to_owned)
                } else {
                    None
                }
            })
            .or_else(|| {
                if auto && system.is_empty() {
                    gtk_color(gtk_name)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| default.to_owned())
    };
    let bg = color(
        "background",
        "background",
        "theme_base_color",
        if dark { "#09090b" } else { "#ffffff" },
    );
    let fg = color(
        "foreground",
        "foreground",
        "theme_text_color",
        if dark { "#fafafa" } else { "#09090b" },
    );
    let link = color("link", "accent", "theme_selected_bg_color", &fg);
    let muted = color(
        "muted",
        if dark {
            "lighter_background"
        } else {
            "dark_background"
        },
        "theme_bg_color",
        if dark { "#27272a" } else { "#f4f4f5" },
    );
    let border = color("border", "selection", "borders", &muted);
    let secondary = color(
        "muted_foreground",
        "light_foreground",
        "theme_fg_color",
        &fg,
    );
    for (tag, prop, value) in [
        ("mono", "background", &muted),
        ("panel", "paragraph-background", &muted),
        ("link", "foreground", &link),
        ("cursor", "background", &fg),
        ("cursor", "foreground", &bg),
    ] {
        buf.tag_table()
            .lookup(tag)
            .unwrap()
            .set_property(prop, value);
    }
    css.load_from_data(&format!("window, textview, textview text, #footer {{background:{bg}; color:{fg};}} #footer {{color:{secondary}; border-top:1px solid {border};}}"));
}

pub fn install(
    style: toml::Table,
    buf: gtk::TextBuffer,
    win: &gtk::Window,
) -> Vec<gio::FileMonitor> {
    let css = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(&gdk::Display::default().unwrap(), &css, 801);
    let current = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| glib::home_dir().join(".local/state"))
        .join("omarchy/current");
    let file = current.join("theme/colors.toml");
    let context = win.style_context();
    let reload = Rc::new(move || apply(&style, &read_palette(&file), &buf, &css, &context));
    reload();
    if let Some(settings) = gtk::Settings::default() {
        for prop in ["gtk-theme-name", "gtk-application-prefer-dark-theme"] {
            let reload = reload.clone();
            settings.connect_notify_local(Some(prop), move |_, _| reload());
        }
    }
    // Omarchy replaces the entire theme directory on a switch.
    [current.clone(), current.join("theme")]
        .into_iter()
        .filter_map(|path| {
            let monitor = gio::File::for_path(path)
                .monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
                .ok()?;
            let reload = reload.clone();
            monitor.connect_changed(move |_, _, _, _| reload());
            Some(monitor)
        })
        .collect()
}

#[cfg(test)]
pub fn verify(buf: &gtk::TextBuffer) {
    let win = gtk::Window::new();
    let css = gtk::CssProvider::new();
    let context = win.style_context();
    let system: toml::Table = r##"mode="dark"
 background="#282828"
 foreground="#d4be98"
 lighter_background="#3c3836"
 accent="#7daea3""##
        .parse()
        .unwrap();
    let tag = |s| buf.tag_table().lookup(s).unwrap();
    apply(&toml::Table::new(), &system, buf, &css, &context);
    assert!(css.to_string().contains("rgb(40,40,40)"));
    assert_eq!(
        tag("link").foreground_rgba().unwrap(),
        gdk::RGBA::parse("#7daea3").unwrap()
    );
    assert_eq!(
        tag("panel").paragraph_background_rgba().unwrap(),
        gdk::RGBA::parse("#3c3836").unwrap()
    );
    let custom: toml::Table = r##"theme="light"
 [light]
 link="#112233""##
        .parse()
        .unwrap();
    apply(&custom, &system, buf, &css, &context);
    assert_eq!(
        tag("link").foreground_rgba().unwrap(),
        gdk::RGBA::parse("#112233").unwrap()
    );
}
