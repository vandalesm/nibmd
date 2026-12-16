use gtk::{gdk, gio, glib, prelude::*};
use std::{
    cell::RefCell,
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
};

struct MarkdownFile {
    path: PathBuf,
    relative: String,
    search_text: String,
}

fn markdown_files(root: &Path, max_depth: usize) -> io::Result<Vec<MarkdownFile>> {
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
                if kind.is_dir() && depth < max_depth {
                    directories.push((path, depth + 1));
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

pub struct Browser {
    pub layout: gtk::Box,
    pub list: gtk::ListView,
    pub status: gtk::Label,
    search: gtk::SearchEntry,
    selection: gtk::SingleSelection,
}

impl Browser {
    pub fn new(root: &Path, depth: usize, query: &str) -> io::Result<Self> {
        let root = root.canonicalize().map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("Could not open {}: {error}", root.display()),
            )
        })?;
        let files = markdown_files(&root, depth).map_err(|error| {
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
        layout.set_margin_top(12);
        layout.set_margin_bottom(12);
        layout.set_margin_start(12);
        layout.set_margin_end(12);
        let directory = root.to_string_lossy();
        let heading = gtk::Label::builder()
            .label(directory.as_ref())
            .tooltip_text(directory.as_ref())
            .ellipsize(gtk::pango::EllipsizeMode::Start)
            .xalign(0.)
            .build();
        layout.append(&heading);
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
        layout.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .vexpand(true)
                .build(),
        );
        let status = gtk::Label::builder().xalign(0.).build();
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
        let focus_list = list.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Down
                && let Some(list) = focus_list.upgrade()
                && focus_results(&list)
            {
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        search.add_controller(keys);
        search.set_key_capture_widget(Some(&layout));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let focus_search = search.downgrade();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            if key == gdk::Key::f
                && modifiers.contains(gdk::ModifierType::CONTROL_MASK)
                && let Some(search) = focus_search.upgrade()
            {
                search.grab_focus();
                search.select_region(0, -1);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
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
            fs::create_dir_all(root.join("a/b/c/d"))?;
            for file in [
                "z.md",
                "a/one.MD",
                "a/b/two.md",
                "a/b/c/three.md",
                "a/b/c/d/four.md",
                "ignore.txt",
            ] {
                fs::write(root.join(file), "")?;
            }
            std::os::unix::fs::symlink(root, root.join("a/loop"))?;
            let listed = |depth| -> io::Result<Vec<_>> {
                Ok(markdown_files(root, depth)?
                    .into_iter()
                    .map(|f| f.relative)
                    .collect())
            };
            assert_eq!(listed(0)?, ["z.md"]);
            assert_eq!(
                listed(3)?,
                ["a/b/c/three.md", "a/b/two.md", "a/one.MD", "z.md"]
            );
            Ok::<_, io::Error>(())
        })();
        fs::remove_dir_all(root)?;
        result
    }
}
