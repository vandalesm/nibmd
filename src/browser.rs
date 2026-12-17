use gtk::{gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
};

struct MarkdownFile {
    path: PathBuf,
    relative: String,
    search_text: String,
}

fn markdown_files(
    root: &Path,
    max_depth: usize,
    include_hidden: bool,
) -> io::Result<Vec<MarkdownFile>> {
    let mut files = Vec::new();
    let mut directories = vec![(root.to_path_buf(), 0)];
    while let Some((directory, depth)) = directories.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if depth == 0 => return Err(error),
            Err(error) => {
                eprintln!("Could not scan {}: {error}", directory.display());
                continue;
            }
        };
        for entry in entries {
            let result = (|| {
                let entry = entry?;
                let path = entry.path();
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    if depth < max_depth
                        && (include_hidden
                            || !entry.file_name().as_encoded_bytes().starts_with(b"."))
                    {
                        directories.push((path, depth + 1));
                    }
                } else if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                    && (kind.is_file() || (kind.is_symlink() && path.is_file()))
                {
                    let relative = path
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    let search_text = relative.to_lowercase();
                    files.push(MarkdownFile {
                        path,
                        relative,
                        search_text,
                    });
                }
                Ok::<_, io::Error>(())
            })();
            if let Err(error) = result {
                eprintln!(
                    "Could not scan an entry in {}: {error}",
                    directory.display()
                );
            }
        }
    }
    files.sort_unstable_by(|a, b| a.relative.cmp(&b.relative).then(a.path.cmp(&b.path)));
    Ok(files)
}

pub fn focus_results(list: &gtk::ListView) -> bool {
    if !list.grab_focus() {
        return false;
    }
    // Move focus into a row when GTK only focused the list container.
    if list.has_focus() {
        list.child_focus(gtk::DirectionType::Down);
    }
    true
}

#[derive(Clone, Copy)]
enum KeyPrefix {
    Top,
    Leader,
    Quit,
}

pub struct Browser {
    pub layout: gtk::Box,
    pub list: gtk::ListView,
    pub status: gtk::Label,
    search: gtk::SearchEntry,
    selection: gtk::SingleSelection,
}

impl Browser {
    pub fn new(root: &Path, depth: usize, query: &str, include_hidden: bool) -> io::Result<Self> {
        let root = root.canonicalize().map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("Could not open {}: {error}", root.display()),
            )
        })?;
        let files = markdown_files(&root, depth, include_hidden).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("Could not scan {}: {error}", root.display()),
            )
        })?;
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let has_files = !files.is_empty();
        let files: Vec<_> = files.into_iter().map(glib::BoxedAnyObject::new).collect();
        store.extend_from_slice(&files);

        let layout = gtk::Box::new(gtk::Orientation::Vertical, 8);
        layout.add_css_class("markdown-browser");
        layout.set_margin_top(12);
        layout.set_margin_bottom(12);
        layout.set_margin_start(12);
        layout.set_margin_end(12);
        let directory = root.to_string_lossy();
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let heading = gtk::Label::builder()
            .label(directory.as_ref())
            .tooltip_text(directory.as_ref())
            .ellipsize(gtk::pango::EllipsizeMode::Start)
            .hexpand(true)
            .xalign(0.)
            .build();
        heading.add_css_class("browser-detail");
        header.append(&heading);
        let depth_label = gtk::Label::new(Some(&format!("Depth {depth}")));
        depth_label.add_css_class("browser-detail");
        header.append(&depth_label);
        layout.append(&header);
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search Markdown paths")
            .build();
        search.set_text(query);
        layout.append(&search);

        let query = Rc::new(RefCell::new(query.to_lowercase()));
        let filter = gtk::CustomFilter::new({
            let query = query.clone();
            move |item| {
                let file = item.downcast_ref::<glib::BoxedAnyObject>().unwrap();
                file.borrow::<MarkdownFile>()
                    .search_text
                    .contains(query.borrow().as_str())
            }
        });
        let results = gtk::FilterListModel::new(Some(store), Some(filter.clone()));
        let selection = gtk::SingleSelection::new(Some(results.clone()));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, row| {
            let label = gtk::Label::builder()
                .xalign(0.)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .margin_top(6)
                .margin_bottom(6)
                .margin_start(8)
                .margin_end(8)
                .build();
            row.set_child(Some(&label));
        });
        factory.connect_bind(|_, row| {
            let label = row.child().and_downcast::<gtk::Label>().unwrap();
            let file = row.item().and_downcast::<glib::BoxedAnyObject>().unwrap();
            label.set_text(&file.borrow::<MarkdownFile>().relative);
        });
        let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .build();
        layout.append(&scroll);
        let status = gtk::Label::builder().xalign(0.).build();
        status.add_css_class("browser-detail");
        layout.append(&status);
        let update_status = move |results: &gtk::FilterListModel, status: &gtk::Label| {
            let message = match results.n_items() {
                0 if !has_files => "No Markdown files found".into(),
                0 => "No matching Markdown files".into(),
                1 => "1 Markdown file".into(),
                count => format!("{count} Markdown files"),
            };
            status.set_text(&message);
        };
        update_status(&results, &status);
        search.connect_changed({
            let status = status.clone();
            move |search| {
                query.replace(search.text().to_lowercase());
                filter.changed(gtk::FilterChange::Different);
                update_status(&results, &status);
            }
        });

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let search_widget = search.downgrade();
        let results_widget = list.downgrade();
        let selected = selection.clone();
        let scroll_position = scroll.vadjustment();
        let prefix = Rc::new(Cell::new(None));
        let reset_prefix = prefix.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            use gdk::{Key as K, ModifierType as M};
            use glib::Propagation::{Proceed, Stop};

            let (Some(search), Some(list)) = (search_widget.upgrade(), results_widget.upgrade())
            else {
                return Proceed;
            };
            let Some(root) = list.root() else {
                return Proceed;
            };
            let Some(focus) = root.focus() else {
                return Proceed;
            };
            let searching = focus == search || focus.is_ancestor(&search);
            let command =
                modifiers & (M::CONTROL_MASK | M::ALT_MASK | M::SUPER_MASK | M::META_MASK);
            let plain = command.is_empty();
            let ctrl = command == M::CONTROL_MASK;
            let previous = prefix.take();

            if plain && !searching {
                match (key, previous) {
                    (K::space, _) => {
                        prefix.set(Some(KeyPrefix::Leader));
                        return Stop;
                    }
                    (K::q, Some(KeyPrefix::Leader)) => {
                        prefix.set(Some(KeyPrefix::Quit));
                        return Stop;
                    }
                    (K::q, Some(KeyPrefix::Quit)) => {
                        if let Ok(window) = root.downcast::<gtk::Window>() {
                            window.close();
                        }
                        return Stop;
                    }
                    _ => {}
                }
            }

            if (ctrl && key == K::f) || (plain && !searching && key == K::slash) {
                search.grab_focus();
                search.select_region(0, -1);
                return Stop;
            }
            if plain && searching && matches!(key, K::Escape | K::Down) {
                focus_results(&list);
                return Stop;
            }
            if !searching && plain && key == K::i {
                search.grab_focus();
                let end = search.text().chars().count() as i32;
                search.set_position(end);
                return Stop;
            }

            let count = selected.n_items();
            if count == 0 {
                return Proceed;
            }
            let current = selected.selected().min(count - 1);
            let page = || {
                let fraction = scroll_position.page_size() / scroll_position.upper().max(1.);
                ((fraction * f64::from(count)).floor() as u32).max(1)
            };
            let next = match key {
                K::j | K::n if ctrl => current.saturating_add(1),
                K::k | K::p if ctrl => current.saturating_sub(1),
                K::d if ctrl => current.saturating_add((page() / 2).max(1)),
                K::u if ctrl => current.saturating_sub((page() / 2).max(1)),
                K::j | K::Down if plain && !searching => current.saturating_add(1),
                K::k | K::Up if plain && !searching => current.saturating_sub(1),
                K::Page_Down if plain && !searching => current.saturating_add(page()),
                K::Page_Up if plain && !searching => current.saturating_sub(page()),
                K::Home if plain && !searching => 0,
                K::G | K::End if plain && !searching => count - 1,
                K::g if plain && !searching && matches!(previous, Some(KeyPrefix::Top)) => 0,
                K::g if plain && !searching => {
                    prefix.set(Some(KeyPrefix::Top));
                    return Stop;
                }
                K::Return | K::KP_Enter if plain && !searching => {
                    list.emit_by_name::<()>("activate", &[&current]);
                    return Stop;
                }
                _ => return Proceed,
            };
            let next = next.min(count - 1);
            selected.set_selected(next);
            let _ = list.activate_action("list.scroll-to-item", Some(&next.to_variant()));
            Stop
        });
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(move |_| reset_prefix.set(None));
        layout.add_controller(focus);
        layout.add_controller(keys);
        Ok(Self {
            layout,
            list,
            status,
            search,
            selection,
        })
    }

    pub fn connect_open(&self, open: impl Fn(&Path) + 'static) {
        let selection = self.selection.clone();
        let activate = Rc::new(move |index| {
            if let Some(file) = selection.item(index).and_downcast::<glib::BoxedAnyObject>() {
                open(&file.borrow::<MarkdownFile>().path);
            }
        });
        let open_row = activate.clone();
        self.list.connect_activate(move |_, index| open_row(index));
        let selection = self.selection.clone();
        self.search
            .connect_activate(move |_| activate(selection.selected()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_to_the_requested_depth_in_path_order() -> io::Result<()> {
        let temp = glib::mkdtemp(std::env::temp_dir().join("nibmd-browser-XXXXXX"))
            .ok_or_else(io::Error::last_os_error)?;
        let root = temp.as_path();
        let result = (|| {
            fs::create_dir_all(root.join("a/b/c/d/e/f"))?;
            fs::create_dir_all(root.join(".archive"))?;
            fs::create_dir_all(root.join("a/.drafts"))?;
            for file in [
                "z.md",
                ".local.md",
                ".archive/old.md",
                "a/.drafts/plan.md",
                "a/one.MD",
                "a/b/two.md",
                "a/b/c/three.md",
                "a/b/c/d/four.md",
                "a/b/c/d/e/five.md",
                "a/b/c/d/e/f/six.md",
                "ignore.txt",
            ] {
                fs::write(root.join(file), "")?;
            }
            std::os::unix::fs::symlink(root, root.join("a/loop"))?;
            let listed = |root: &Path, depth, include_hidden| -> io::Result<Vec<_>> {
                Ok(markdown_files(root, depth, include_hidden)?
                    .into_iter()
                    .map(|f| f.relative)
                    .collect())
            };
            assert_eq!(listed(root, 0, true)?, [".local.md", "z.md"]);
            assert_eq!(listed(&root.join(".archive"), 5, false)?, ["old.md"]);
            assert_eq!(
                listed(root, 2, true)?,
                [
                    ".archive/old.md",
                    ".local.md",
                    "a/.drafts/plan.md",
                    "a/b/two.md",
                    "a/one.MD",
                    "z.md"
                ]
            );
            assert_eq!(
                listed(root, 5, false)?,
                [
                    ".local.md",
                    "a/b/c/d/e/five.md",
                    "a/b/c/d/four.md",
                    "a/b/c/three.md",
                    "a/b/two.md",
                    "a/one.MD",
                    "z.md"
                ]
            );
            Ok::<_, io::Error>(())
        })();
        fs::remove_dir_all(root)?;
        result
    }
}
