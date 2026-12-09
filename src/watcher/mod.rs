#[cfg(test)]
mod tests;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Default debounce window before emitting a stabilized top-level entry path.
#[allow(dead_code)]
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(1500);

/// Default TTL for suppressed paths so engine-triggered moves do not re-trigger the watcher.
pub const DEFAULT_SUPPRESSION_TTL: Duration = Duration::from_secs(4);

const BACKUP_SUFFIX: &str = ".__symling_bak";

/// Thread-safe set of temporarily suppressed paths with per-entry expiration.
#[derive(Clone, Debug)]
pub struct SuppressionSet {
    entries: Arc<Mutex<HashMap<String, Instant>>>,
    default_ttl: Duration,
}

impl Default for SuppressionSet {
    fn default() -> Self {
        Self::new(DEFAULT_SUPPRESSION_TTL)
    }
}

impl SuppressionSet {
    /// Creates a new suppression set with the given default TTL.
    pub fn new(default_ttl: Duration) -> Self {
        Self {
            entries: Arc::new(Mutex::new(HashMap::new())),
            default_ttl,
        }
    }

    /// Suppresses `path` (and its descendants) for the default TTL.
    pub fn suppress(&self, path: impl AsRef<Path>) {
        self.suppress_for(path, self.default_ttl);
    }

    /// Suppresses `path` (and its descendants) for a custom duration.
    pub fn suppress_for(&self, path: impl AsRef<Path>, ttl: Duration) {
        let key = normalize_key(path.as_ref());
        let expires_at = Instant::now() + ttl;
        if let Ok(mut map) = self.entries.lock() {
            map.insert(key, expires_at);
        }
    }

    /// Returns `true` if `path` or any of its ancestor directories is currently suppressed.
    pub fn is_suppressed(&self, path: impl AsRef<Path>) -> bool {
        let now = Instant::now();
        let Ok(mut map) = self.entries.lock() else {
            return false;
        };
        map.retain(|_, exp| *exp > now);

        let clean = strip_verbatim_and_normalize(path.as_ref());
        let mut current = Some(Path::new(&clean));
        while let Some(p) = current {
            let key = normalize_str(&p.to_string_lossy());
            if map.get(&key).is_some_and(|exp| *exp > now) {
                return true;
            }
            current = p.parent();
        }
        false
    }

    /// Removes expired entries from the set.
    #[allow(dead_code)]
    pub fn purge_expired(&self) {
        let now = Instant::now();
        if let Ok(mut map) = self.entries.lock() {
            map.retain(|_, exp| *exp > now);
        }
    }
}

/// Watches configured root directories, debounces filesystem events,
/// filters out `.__symling_bak` and suppressed paths, and emits deduplicated
/// top-level entry paths under each watched root.
pub struct DebouncedWatcher {
    watcher: Option<RecommendedWatcher>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    #[allow(dead_code)]
    suppression: SuppressionSet,
}

impl DebouncedWatcher {
    /// Starts watching `roots` with [`DEFAULT_DEBOUNCE`].
    #[allow(dead_code)]
    pub fn new(
        roots: Vec<PathBuf>,
        suppression: SuppressionSet,
    ) -> notify::Result<(Self, mpsc::Receiver<PathBuf>)> {
        Self::with_debounce(roots, DEFAULT_DEBOUNCE, suppression)
    }

    /// Starts watching `roots` with a custom debounce duration.
    pub fn with_debounce(
        roots: Vec<PathBuf>,
        debounce: Duration,
        suppression: SuppressionSet,
    ) -> notify::Result<(Self, mpsc::Receiver<PathBuf>)> {
        let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<Event>>();
        let (out_tx, out_rx) = mpsc::channel::<PathBuf>();

        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = raw_tx.send(res);
        })?;

        for root in &roots {
            watcher.watch(root, RecursiveMode::Recursive)?;
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let sup_clone = suppression.clone();

        let worker = thread::spawn(move || {
            run_debounce_loop(raw_rx, out_tx, roots, debounce, sup_clone, stop_flag);
        });

        Ok((
            Self {
                watcher: Some(watcher),
                stop,
                worker: Some(worker),
                suppression,
            },
            out_rx,
        ))
    }

    /// Returns a reference to the shared suppression set.
    #[allow(dead_code)]
    pub fn suppression(&self) -> &SuppressionSet {
        &self.suppression
    }
}

impl Drop for DebouncedWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(self.watcher.take());
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_debounce_loop(
    raw_rx: mpsc::Receiver<notify::Result<Event>>,
    out_tx: mpsc::Sender<PathBuf>,
    roots: Vec<PathBuf>,
    debounce: Duration,
    suppression: SuppressionSet,
    stop: Arc<AtomicBool>,
) {
    let mut pending: HashMap<String, (PathBuf, Instant)> = HashMap::new();

    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }

        let timeout = next_timeout(&pending);
        let recv_result = match timeout {
            Some(dur) => raw_rx.recv_timeout(dur),
            None => match raw_rx.recv() {
                Ok(ev) => Ok(ev),
                Err(_) => break,
            },
        };

        match recv_result {
            Ok(Ok(event)) => {
                if is_relevant_kind(&event.kind) {
                    let deadline = Instant::now() + debounce;
                    for path in &event.paths {
                        if is_backup_path(path) || suppression.is_suppressed(path) {
                            continue;
                        }
                        if let Some(top_entry) = resolve_top_level_entry(path, &roots) {
                            if is_backup_path(&top_entry) || suppression.is_suppressed(&top_entry) {
                                continue;
                            }
                            let key = normalize_key(&top_entry);
                            pending.insert(key, (top_entry, deadline));
                        }
                    }
                }
            }
            Ok(Err(_)) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        flush_ready(&mut pending, &suppression, &out_tx);
    }
}

fn next_timeout(pending: &HashMap<String, (PathBuf, Instant)>) -> Option<Duration> {
    let now = Instant::now();
    pending
        .values()
        .map(|(_, deadline)| deadline.saturating_duration_since(now))
        .min()
}

fn flush_ready(
    pending: &mut HashMap<String, (PathBuf, Instant)>,
    suppression: &SuppressionSet,
    out_tx: &mpsc::Sender<PathBuf>,
) {
    let now = Instant::now();
    let ready_keys: Vec<String> = pending
        .iter()
        .filter_map(|(k, (_, deadline))| (*deadline <= now).then(|| k.clone()))
        .collect();

    for key in ready_keys {
        if let Some((entry, _)) = pending.remove(&key) {
            if !is_backup_path(&entry) && !suppression.is_suppressed(&entry) {
                let _ = out_tx.send(entry);
            }
        }
    }
}

fn is_relevant_kind(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any
    )
}

fn is_backup_path(path: &Path) -> bool {
    path.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .to_lowercase()
            .ends_with(BACKUP_SUFFIX)
    })
}

fn resolve_top_level_entry(event_path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    let norm_event = strip_verbatim_and_normalize(event_path);
    let norm_event_lower = norm_event.to_lowercase();

    for root in roots {
        let norm_root = strip_verbatim_and_normalize(root);
        let norm_root_lower = norm_root.to_lowercase();

        let remainder = if norm_root_lower.ends_with('\\') {
            norm_event_lower
                .strip_prefix(&norm_root_lower)
                .map(|_| &norm_event[norm_root.len()..])
        } else {
            norm_event_lower
                .strip_prefix(&norm_root_lower)
                .and_then(|rest| rest.strip_prefix('\\'))
                .map(|_| &norm_event[norm_root.len() + 1..])
        };

        if let Some(rel) = remainder {
            let first_component = rel.split('\\').next().unwrap_or("");
            if !first_component.is_empty() {
                return Some(root.join(first_component));
            }
        }
    }
    None
}

fn strip_verbatim_and_normalize(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let mut s = stripped.replace('/', "\\");
    while s.contains("\\\\") {
        s = s.replace("\\\\", "\\");
    }
    if s.len() > 3 {
        s = s.trim_end_matches('\\').to_string();
    }
    s
}

fn normalize_str(raw: &str) -> String {
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    let mut s = stripped.replace('/', "\\");
    while s.contains("\\\\") {
        s = s.replace("\\\\", "\\");
    }
    if s.len() > 3 {
        s = s.trim_end_matches('\\').to_string();
    }
    s.to_lowercase()
}

fn normalize_key(path: &Path) -> String {
    normalize_str(&path.to_string_lossy())
}
