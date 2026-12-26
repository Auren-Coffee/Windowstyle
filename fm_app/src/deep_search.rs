//! Recursive name search below a folder.
//!
//! Two sources are combined, so that results are both quick and complete:
//!
//! * the `plocate` index answers at once, but knows nothing about files created since the
//!   last `updatedb`;
//! * a live walk of the folder tree reads what is on disk right now. It goes level by level
//!   (nearest matches first) on several threads.
//!
//! Results are published while the search is still running. The walk only gives up early
//! once at least `SEARCH_MIN_RESULTS` matches are on the list **and** `GRACE` has passed;
//! with fewer matches it reads the whole tree.

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use egui_explorer::{Entry, NamePattern};

use super::{
    RAW_SEARCH_LIMIT, SEARCH_LIMIT, SEARCH_MIN_RESULTS, SearchFilter, is_ram_filesystem,
    search_entry,
};

/// How long the walk carries on looking for more once it has enough results.
const GRACE: Duration = Duration::from_secs(4);
/// Shortest time between two updates of the list while searching.
const PUBLISH_EVERY: Duration = Duration::from_millis(350);
/// Upper bound on walker threads: more only makes a spinning disk seek.
const MAX_WORKERS: usize = 8;

pub(super) struct Request {
    pub root: PathBuf,
    /// The text as typed, trimmed.
    pub query: String,
    pub show_hidden: bool,
    pub filter: SearchFilter,
    /// Set by the UI when nobody is waiting for this search any more.
    pub cancel: Arc<AtomicBool>,
}

/// The list as it stands, for the UI.
pub(super) struct Update {
    pub entries: Vec<Entry>,
    pub message: String,
    pub done: bool,
}

/// Matches gathered so far, without duplicates.
struct Hits {
    found: Vec<Entry>,
    seen: HashSet<PathBuf>,
    show_hidden: bool,
    /// Matches left out because hidden items are not being shown.
    hidden: usize,
    /// `RAW_SEARCH_LIMIT` was reached.
    full: bool,
    /// Something was added since the last update.
    changed: bool,
}

impl Hits {
    fn add(&mut self, entry: Entry) {
        if self.full || !self.seen.insert(entry.path.clone()) {
            return;
        }
        // Only count what the list will show, so "enough results" means visible ones.
        if entry.hidden && !self.show_hidden {
            self.hidden += 1;
            return;
        }
        self.found.push(entry);
        self.changed = true;
        self.full = self.found.len() >= RAW_SEARCH_LIMIT;
    }

    /// Best matches first: the exact name, then names starting with the text, then names
    /// containing it as typed, then the rest; within each, folders first and nearest first.
    fn ranked(&mut self, root: &Path, query_lc: &str, pattern: &NamePattern) -> Vec<Entry> {
        let base = root.components().count();
        let first = pattern.first().to_owned();
        self.found.sort_by_cached_key(|e| {
            let name = e.name_lc.as_str();
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            let tier: u8 = if name == query_lc || stem == query_lc {
                0
            } else if name.starts_with(first.as_str()) {
                1
            } else if name.contains(query_lc) {
                2
            } else {
                3
            };
            (
                tier,
                !e.is_dir(),
                e.path.components().count().saturating_sub(base),
                e.name_lc.clone(),
                e.path.clone(),
            )
        });
        self.found.iter().take(SEARCH_LIMIT).cloned().collect()
    }
}

/// Read one folder: its matching entries and the sub-folders still to be searched.
fn read_folder(dir: &Path, request: &Request, pattern: &NamePattern) -> Listing {
    let mut listing = Listing {
        matches: Vec::new(),
        folders: Vec::new(),
    };
    let Ok(read) = fs::read_dir(dir) else {
        return listing;
    };
    for item in read.flatten() {
        if request.cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(file_type) = item.file_type() else {
            continue;
        };
        let path = item.path();
        let name = item.file_name().to_string_lossy().to_lowercase();
        if pattern.matches(&name)
            && !request.filter.skips(&path, &request.root)
            && let Some(entry) = search_entry(&path)
        {
            listing.matches.push(entry);
        }
        // `file_type` does not follow links, so link loops cannot occur.
        if file_type.is_dir() && !request.filter.prunes(&path, &request.root) {
            listing.folders.push(path);
        }
    }
    listing
}

struct Search<'a> {
    request: &'a Request,
    pattern: NamePattern,
    query_lc: String,
    hits: Hits,
    published: Instant,
}

/// What one walker thread read from one folder.
struct Listing {
    matches: Vec<Entry>,
    folders: Vec<PathBuf>,
}

impl Search<'_> {
    fn cancelled(&self) -> bool {
        self.request.cancel.load(Ordering::Relaxed)
    }

    fn publish(&mut self, done: bool, message: String, send: &mut dyn FnMut(Update)) {
        let entries = self
            .hits
            .ranked(&self.request.root, &self.query_lc, &self.pattern);
        self.hits.changed = false;
        self.published = Instant::now();
        send(Update {
            entries,
            message,
            done,
        });
    }

    fn publish_progress(&mut self, send: &mut dyn FnMut(Update)) {
        let message = format!(
            "{} found for '{}', still searching…",
            self.hits.found.len(),
            self.request.query
        );
        self.publish(false, message, send);
    }

    /// Ask the plocate index. Missing program or database is not an error: the walk finds
    /// everything without it.
    fn from_index(&mut self) {
        let request = self.request;
        let root = &request.root;
        // The index is asked for the longest literal piece; the full pattern is then applied
        // to each name.
        let Some(term) = self.pattern.index_term() else {
            return;
        };
        if is_ram_filesystem(root) {
            return;
        }
        // The index knows real paths only. Ask with those and map the answers back below
        // the folder as it was opened, so a symlinked folder does not list things twice.
        let real = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        let Ok(mut child) = Command::new("plocate")
            .args(["-i", "-b", "-e", "-0", "--"])
            .arg(term)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).split(0).map_while(Result::ok) {
                if self.cancelled() || self.hits.full {
                    let _ = child.kill();
                    break;
                }
                let indexed = Path::new(std::ffi::OsStr::from_bytes(&line));
                let Ok(relative) = indexed.strip_prefix(&real) else {
                    continue;
                };
                if relative.as_os_str().is_empty() {
                    continue;
                }
                let path = root.join(relative);
                let matches = path
                    .file_name()
                    .is_some_and(|n| self.pattern.matches(&n.to_string_lossy().to_lowercase()));
                if matches
                    && !request.filter.skips(&path, root)
                    && let Some(entry) = search_entry(&path)
                {
                    self.hits.add(entry);
                }
            }
        }
        let _ = child.wait();
    }

    /// Read every folder of one level on several threads; returns the next level. `stop`
    /// is raised once there are enough results and the grace period is over.
    fn walk_level(
        &mut self,
        level: &[PathBuf],
        workers: usize,
        started: Instant,
        stop: &AtomicBool,
        send: &mut dyn FnMut(Update),
    ) -> Vec<PathBuf> {
        let next = AtomicUsize::new(0);
        let mut below = Vec::new();
        let (tx, rx) = mpsc::channel::<Listing>();
        // The threads get their own pattern and only read; the hits stay on this thread.
        let pattern = NamePattern::parse(&self.query_lc);
        let request = self.request;
        thread::scope(|scope| {
            for _ in 0..workers.min(level.len()) {
                let tx = tx.clone();
                let (next, pattern) = (&next, &pattern);
                scope.spawn(move || {
                    while !stop.load(Ordering::Relaxed) && !request.cancel.load(Ordering::Relaxed) {
                        let Some(dir) = level.get(next.fetch_add(1, Ordering::Relaxed)) else {
                            break;
                        };
                        if tx.send(read_folder(dir, request, pattern)).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            for listing in rx {
                for entry in listing.matches {
                    self.hits.add(entry);
                }
                below.extend(listing.folders);
                let enough = self.hits.found.len() >= SEARCH_MIN_RESULTS;
                if self.hits.full || (enough && started.elapsed() >= GRACE) {
                    stop.store(true, Ordering::Relaxed);
                }
                if self.hits.changed && self.published.elapsed() >= PUBLISH_EVERY {
                    self.publish_progress(send);
                }
            }
        });
        below
    }
}

/// Run one search to the end, calling `send` with each new state of the list. Blocking:
/// call off the UI thread. Sends nothing more once cancelled.
pub(super) fn run(request: Request, mut send: impl FnMut(Update)) {
    let query_lc = request.query.to_lowercase();
    let pattern = NamePattern::parse(&query_lc);
    let show_hidden = request.show_hidden || query_lc.starts_with('.');
    let started = Instant::now();
    let mut search = Search {
        request: &request,
        pattern,
        query_lc,
        hits: Hits {
            found: Vec::new(),
            seen: HashSet::new(),
            show_hidden,
            hidden: 0,
            full: false,
            changed: false,
        },
        published: started,
    };
    let workers = thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(2, MAX_WORKERS);
    let stop = AtomicBool::new(false);

    // 1. The folder itself, live: instant and always up to date.
    let top = read_folder(&request.root, &request, &search.pattern);
    for entry in top.matches {
        search.hits.add(entry);
    }
    let mut level = top.folders;
    if search.hits.changed {
        search.publish_progress(&mut send);
    }

    // 2. The index, for quick matches deep down.
    search.from_index();
    // `allowed` folders from search_paths.conf, which the walk and the index may both skip.
    for entry in request
        .filter
        .allowed_entries(&request.root, &search.query_lc, false)
    {
        search.hits.add(entry);
    }
    if search.hits.changed && !search.cancelled() {
        search.publish_progress(&mut send);
    }

    // 3. The live walk, which catches whatever the index does not have.
    while !level.is_empty() && !search.cancelled() && !stop.load(Ordering::Relaxed) {
        level = search.walk_level(&level, workers, started, &stop, &mut send);
    }
    if search.cancelled() {
        return;
    }

    let shown = &request.query;
    let count = search.hits.found.len();
    let partial = stop.load(Ordering::Relaxed);
    let mut message = if count == 0 {
        format!("Not found: nothing matches '{shown}' here.")
    } else {
        format!("Found {count} result(s) for '{shown}' in this folder and its subfolders.")
    };
    if count > SEARCH_LIMIT {
        message.push_str(&format!(" Showing the best {SEARCH_LIMIT}."));
    }
    if partial {
        message.push_str(" Not every folder was checked; open a subfolder to search it fully.");
    }
    if search.hits.hidden > 0 {
        message.push_str(&format!(
            " {} hidden item(s) also match (turn on Hidden items, then press Enter in the search box).",
            search.hits.hidden
        ));
    }
    search.publish(true, message, &mut send);
}
