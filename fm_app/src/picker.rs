//! File-chooser mode: `file-manager --picker=open|save|folder [FOLDER]`.
//!
//! The normal explorer with a bar under it. The chosen paths are written to stdout, each
//! followed by a NUL byte, and the exit status is 0. Cancelling (or closing the window)
//! writes nothing and exits with status 1. The desktop portal service
//! (`integration/windowstyle-dbus.py`) drives this mode.
//!
//! Options: `--title=TEXT`, `--accept-label=TEXT`, `--multiple`, `--current-name=NAME`,
//! `--filter=NAME|PATTERN;PATTERN` (repeatable; a pattern containing `/` is a MIME type,
//! anything else a file-name glob) and `--filter-index=N`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use egui_explorer::{Entry, ExplorerState, ViewMode};

/// Set once a choice has been written; `main` turns it into the exit status.
pub static ACCEPTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Open,
    Save,
    Folder,
}

struct Filter {
    name: String,
    patterns: Vec<String>,
}

pub struct Picker {
    pub mode: Mode,
    pub title: String,
    accept_label: String,
    multiple: bool,
    name: String,
    filters: Vec<Filter>,
    filter: usize,
    /// The single selected file last copied into the name field.
    last_selected: Option<PathBuf>,
    /// The save dialog starts with the cursor in the name field, so Enter saves (as in GTK).
    focus_given: bool,
    /// Escape in the name field closes the dialog, unlike in other text boxes.
    pub name_focused: bool,
    /// Where the name field's text was picked from. A search result lives below the open
    /// folder, so joining its name to that folder would point somewhere else.
    picked: Option<PathBuf>,
    /// An existing file the user was asked about; a second Save replaces it.
    confirm_replace: Option<PathBuf>,
    message: String,
}

/// What the host must do after drawing the bar or handling an activation.
pub enum Action {
    None,
    /// The filter changed: list the folder again.
    Reload,
    Navigate(PathBuf),
    NewFolder,
    Accept(Vec<PathBuf>),
    Cancel,
}

impl Picker {
    pub fn from_args(args: &[String]) -> Option<Self> {
        let value = |key: &str| args.iter().find_map(|a| a.strip_prefix(key));
        let mode = match value("--picker=")? {
            "save" => Mode::Save,
            "folder" => Mode::Folder,
            _ => Mode::Open,
        };
        let filters: Vec<Filter> = args
            .iter()
            .filter_map(|a| a.strip_prefix("--filter="))
            .filter_map(|spec| {
                let (name, patterns) = spec.split_once('|')?;
                Some(Filter {
                    name: name.to_owned(),
                    patterns: patterns
                        .split(';')
                        .filter(|p| !p.is_empty())
                        .map(str::to_owned)
                        .collect(),
                })
            })
            .collect();
        let filter = value("--filter-index=")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
            .min(filters.len().saturating_sub(1));
        let default_title = match mode {
            Mode::Open => "Open",
            Mode::Save => "Save As",
            Mode::Folder => "Select Folder",
        };
        let default_label = match mode {
            Mode::Open => "Open",
            Mode::Save => "Save",
            Mode::Folder => "Select Folder",
        };
        Some(Self {
            mode,
            title: value("--title=").unwrap_or(default_title).to_owned(),
            accept_label: value("--accept-label=")
                .unwrap_or(default_label)
                // GTK marks the keyboard mnemonic with an underscore.
                .replace('_', ""),
            multiple: args.iter().any(|a| a == "--multiple"),
            name: value("--current-name=").unwrap_or_default().to_owned(),
            filters,
            filter,
            last_selected: None,
            focus_given: false,
            name_focused: false,
            picked: None,
            confirm_replace: None,
            message: String::new(),
        })
    }

    fn matches(&self, entry: &Entry) -> bool {
        if entry.is_dir() {
            return true;
        }
        if self.mode == Mode::Folder {
            return false;
        }
        let Some(filter) = self.filters.get(self.filter) else {
            return true;
        };
        let mut mime = None;
        filter.patterns.iter().any(|pattern| {
            if pattern.contains('/') {
                let mime = mime.get_or_insert_with(|| fm_mime::guess(&entry.path).mime);
                match pattern.strip_suffix('*') {
                    Some(prefix) => mime.starts_with(prefix),
                    None => mime == pattern,
                }
            } else {
                let pattern: Vec<char> = pattern.chars().collect();
                let name: Vec<char> = entry.name.chars().collect();
                glob(&pattern, &name)
            }
        })
    }

    /// Hide entries the current filter excludes. Cheap when nothing needs removing.
    pub fn apply_filter(&self, state: &mut ExplorerState) {
        if state.entries.iter().all(|e| self.matches(e)) {
            return;
        }
        let kept: Vec<Entry> = state
            .entries
            .iter()
            .filter(|e| self.matches(e))
            .cloned()
            .collect();
        state.set_entries(kept);
    }

    /// Draw the bottom bar. Call before the explorer so it gets the outermost panel.
    pub fn bar(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut ExplorerState,
        status: &str,
    ) -> Action {
        self.follow_selection(state);
        let mut action = Action::None;
        egui::Panel::bottom(egui::Id::unique("fm_picker_bar")).show(ui, |ui| {
            ui.add_space(8.0);
            if self.mode != Mode::Folder {
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = egui_explorer::dialogs::FIELD_H;
                    ui.label(if self.mode == Mode::Save { "Save as:" } else { "File name:" });
                    let reserved = if self.filters.is_empty() { 8.0 } else { 228.0 };
                    let width = (ui.available_width() - reserved).max(120.0);
                    let (field, _) = egui_explorer::dialogs::text_field(
                        ui,
                        egui::Id::unique("fm_picker_name"),
                        &mut self.name,
                        "File name",
                        false,
                        width,
                        0.0,
                    );
                    if self.mode == Mode::Save && !self.focus_given {
                        field.request_focus();
                        self.focus_given = true;
                    }
                    self.name_focused = field.has_focus();
                    if field.changed() {
                        self.picked = None;
                        self.confirm_replace = None;
                        self.message.clear();
                    }
                    if field.lost_focus()
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                    {
                        action = self.accept(state);
                    }
                    if !self.filters.is_empty() {
                        let before = self.filter;
                        egui::ComboBox::from_id_salt("fm_picker_filter")
                            .selected_text(self.filters[self.filter].name.clone())
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for (index, filter) in self.filters.iter().enumerate() {
                                    ui.selectable_value(&mut self.filter, index, filter.name.clone());
                                }
                            });
                        if before != self.filter {
                            action = Action::Reload;
                        }
                    }
                });
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                egui_explorer::dialogs::style_controls(ui);
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.spacing_mut().interact_size.y = 28.0;
                if self.mode != Mode::Open && ui.button("New folder").clicked() {
                    action = Action::NewFolder;
                }
                let thumbnails = state.view == ViewMode::LargeIcons;
                if ui.button(if thumbnails { "List view" } else { "Thumbnail view" }).clicked() {
                    state.view = if thumbnails {
                        ViewMode::Details
                    } else {
                        ViewMode::LargeIcons
                    };
                }
                ui.checkbox(&mut state.show_hidden, "Hidden files");
                // Dialog buttons sit at the bottom right, the primary one outermost.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(self.accept_label.as_str()).clicked() {
                        action = self.accept(state);
                    }
                    if ui.button("Cancel").clicked() {
                        action = Action::Cancel;
                    }
                    // The explorer's status bar is hidden in a dialog, so errors from
                    // "New folder", rename and the like are shown here.
                    let note = if self.message.is_empty() {
                        status
                    } else {
                        self.message.as_str()
                    };
                    ui.add(egui::Label::new(note).truncate());
                });
            });
            ui.add_space(8.0);
        });
        action
    }

    fn follow_selection(&mut self, state: &ExplorerState) {
        let selected = state.selected_entries();
        let single = match selected.as_slice() {
            [entry] if !entry.is_dir() => Some((entry.path.clone(), entry.name.clone())),
            _ => None,
        };
        let path = single.as_ref().map(|(path, _)| path.clone());
        if path != self.last_selected {
            if let Some((path, name)) = single {
                self.name = name;
                self.picked = Some(path);
                self.confirm_replace = None;
                self.message.clear();
            }
            self.last_selected = path;
        }
    }

    /// A file was double-clicked or activated with Enter.
    pub fn activate(&mut self, path: &Path, state: &ExplorerState) -> Action {
        match self.mode {
            Mode::Folder => Action::None,
            Mode::Open => {
                let selected = state.selected_paths();
                if self.multiple && selected.len() > 1 && selected.iter().all(|p| !p.is_dir()) {
                    Action::Accept(selected)
                } else {
                    Action::Accept(vec![path.to_path_buf()])
                }
            }
            Mode::Save => {
                if let Some(name) = path.file_name() {
                    self.name = name.to_string_lossy().into_owned();
                    self.picked = Some(path.to_path_buf());
                }
                self.save_to(path.to_path_buf())
            }
        }
    }

    fn accept(&mut self, state: &ExplorerState) -> Action {
        let selected = state.selected_paths();
        match self.mode {
            Mode::Folder => {
                let folders: Vec<PathBuf> = selected.into_iter().filter(|p| p.is_dir()).collect();
                if !folders.is_empty() && (self.multiple || folders.len() == 1) {
                    Action::Accept(folders)
                } else if state.location.is_dir() {
                    Action::Accept(vec![state.location.clone()])
                } else {
                    self.fail("Open a folder first.")
                }
            }
            Mode::Open => {
                if self.multiple && selected.len() > 1 && selected.iter().all(|p| !p.is_dir()) {
                    return Action::Accept(selected);
                }
                if let [only] = selected.as_slice()
                    && only.is_dir()
                {
                    return Action::Navigate(only.clone());
                }
                // A selected file wins: in search results it is not inside `location`.
                if let [only] = selected.as_slice()
                    && only.file_name().is_some_and(|n| n.to_string_lossy() == self.name)
                {
                    return Action::Accept(vec![only.clone()]);
                }
                if self.name.is_empty() {
                    return self.fail("Choose a file.");
                }
                let path = state.location.join(expand_home(&self.name));
                if path.is_dir() {
                    self.name.clear();
                    Action::Navigate(tidy(path))
                } else if path.is_file() {
                    Action::Accept(vec![path])
                } else {
                    self.fail("That file does not exist.")
                }
            }
            Mode::Save => {
                if self.name.is_empty() {
                    if let [only] = selected.as_slice()
                        && only.is_dir()
                    {
                        return Action::Navigate(only.clone());
                    }
                    return self.fail("Type a file name.");
                }
                // The field still shows a picked file: save over that very file. This
                // covers search results and names that are not valid UTF-8.
                if let Some(picked) = self.picked.clone()
                    && picked
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy() == self.name)
                    && (state.search_active || picked.parent() == Some(state.location.as_path()))
                    && !picked.is_dir()
                {
                    return self.save_to(picked);
                }
                let typed = expand_home(&self.name);
                if !typed.is_absolute() && !state.location.is_dir() {
                    return self.fail("Open a folder to save into.");
                }
                let path = state.location.join(typed);
                if path.is_dir() {
                    self.name.clear();
                    return Action::Navigate(tidy(path));
                }
                // "name/" asks for a folder; do not silently save a file instead.
                if self.name.ends_with('/') {
                    return self.fail("That folder does not exist.");
                }
                if !path.parent().is_some_and(Path::is_dir) {
                    return self.fail("That folder does not exist.");
                }
                self.save_to(path)
            }
        }
    }

    fn save_to(&mut self, path: PathBuf) -> Action {
        // A dangling link also counts: writing to it would create its target elsewhere.
        if path.symlink_metadata().is_ok() && self.confirm_replace.as_ref() != Some(&path) {
            self.message = format!(
                "The file already exists. Press {} again to replace it.",
                self.accept_label
            );
            self.confirm_replace = Some(path);
            return Action::None;
        }
        Action::Accept(vec![path])
    }

    fn fail(&mut self, message: &str) -> Action {
        self.message = message.to_owned();
        Action::None
    }
}

/// `~` and `~/...` as typed into the name field.
fn expand_home(text: &str) -> PathBuf {
    if let Some(home) = dirs::home_dir() {
        if text == "~" {
            return home;
        }
        if let Some(rest) = text.strip_prefix("~/") {
            return home.join(rest);
        }
    }
    PathBuf::from(text)
}

/// Resolve `..` before showing a folder, so the address bar stays readable.
fn tidy(path: PathBuf) -> PathBuf {
    if path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        std::fs::canonicalize(&path).unwrap_or(path)
    } else {
        path
    }
}

/// Write the result for the caller.
pub fn emit(paths: &[PathBuf]) {
    let mut out = std::io::stdout().lock();
    for path in paths {
        let _ = out.write_all(path.as_os_str().as_encoded_bytes());
        let _ = out.write_all(b"\0");
    }
    if out.flush().is_ok() {
        ACCEPTED.store(true, Ordering::Release);
        // The caller is waiting for this process to end. Give the window a moment to
        // close normally, then end it even if shutting down has stalled.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(3));
            std::process::exit(0);
        });
    }
}

/// `*`, `?` and `[...]` matching (GTK sends patterns such as `*.[pP][nN][gG]`).
fn glob(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p, n));
            p += 1;
            continue;
        }
        if let Some(next) = match_one(pattern, p, name[n]) {
            p = next;
            n += 1;
        } else if let Some((star_p, star_n)) = star {
            p = star_p + 1;
            n = star_n + 1;
            star = Some((star_p, n));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// Match one character at `pattern[p]`; returns the next pattern position on success.
fn match_one(pattern: &[char], p: usize, c: char) -> Option<usize> {
    let same = |a: char| a.to_lowercase().eq(c.to_lowercase());
    match *pattern.get(p)? {
        '?' => Some(p + 1),
        '[' => {
            let end = p + 1 + pattern[p + 1..].iter().position(|x| *x == ']')?;
            let mut set = &pattern[p + 1..end];
            let negate = matches!(set.first(), Some(&('!' | '^')));
            if negate {
                set = &set[1..];
            }
            let mut found = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == '-' {
                    found |= (set[i]..=set[i + 2]).contains(&c);
                    i += 3;
                } else {
                    found |= set[i] == c;
                    i += 1;
                }
            }
            (found != negate).then_some(end + 1)
        }
        literal => same(literal).then_some(p + 1),
    }
}
