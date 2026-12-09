use crate::db::Db;
use crate::installer::{
    apply_whitelist_status, capture_baseline, collect_new_or_changed, BaselineSnapshot,
    DetectedFolder,
};
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::mpsc;

/// Builds the OS command to launch an installer.
///
/// `.msi` files (case-insensitive) are launched via `msiexec.exe /i <path>`.
/// All other installers (e.g. `.exe`) are launched directly.
pub(crate) fn build_installer_command(installer_path: &Path) -> Command {
    let is_msi = installer_path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("msi"));

    if is_msi {
        let mut cmd = Command::new("msiexec.exe");
        cmd.arg("/i").arg(installer_path);
        cmd
    } else {
        Command::new(installer_path)
    }
}

/// Launches an `.exe` or `.msi` installer and returns its `Child` process handle.
pub fn launch_installer(installer_path: &Path) -> io::Result<Child> {
    build_installer_command(installer_path).spawn()
}

/// Tracks an active install-and-watch session:
/// - a pre-install [`BaselineSnapshot`] of configured root directories,
/// - an optional [`DebouncedWatcher`] for live filesystem activity,
/// - the launched installer [`Child`] process handle.
pub struct InstallSession {
    roots: Vec<PathBuf>,
    baseline: BaselineSnapshot,
    watcher: Option<DebouncedWatcher>,
    watcher_rx: Option<mpsc::Receiver<PathBuf>>,
    child: Child,
}

impl InstallSession {
    /// Captures a baseline snapshot, starts an optional background watcher on
    /// existing roots, and launches the installer at `installer_path`.
    pub fn start(installer_path: &Path, roots: Vec<PathBuf>) -> io::Result<Self> {
        let baseline = capture_baseline(&roots);
        let (watcher, watcher_rx) = start_optional_watcher(&roots);
        let child = launch_installer(installer_path)?;

        Ok(Self {
            roots,
            baseline,
            watcher,
            watcher_rx,
            child,
        })
    }

    /// Creates a session around an already-spawned [`Child`] process.
    /// Useful for testing or custom launcher invocations.
    pub fn with_child(child: Child, roots: Vec<PathBuf>) -> Self {
        let baseline = capture_baseline(&roots);
        let (watcher, watcher_rx) = start_optional_watcher(&roots);

        Self {
            roots,
            baseline,
            watcher,
            watcher_rx,
            child,
        }
    }

    /// Returns the configured watch roots for this session.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Non-blocking check for whether the launched installer process has exited.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Terminates the launched installer process if it is still running.
    #[cfg(test)]
    pub(crate) fn kill_child(&mut self) -> io::Result<()> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        Ok(())
    }

    /// Returns `true` if the launched installer process has exited.
    pub fn has_exited(&mut self) -> bool {
        matches!(self.try_wait(), Ok(Some(_)))
    }

    /// Drains any debounced top-level path events emitted by the optional watcher.
    pub fn poll_watcher_events(&self) -> Vec<PathBuf> {
        let Some(rx) = &self.watcher_rx else {
            return Vec::new();
        };
        let mut events = Vec::new();
        while let Ok(path) = rx.try_recv() {
            events.push(path);
        }
        events
    }

    /// Stops the optional watcher and diffs `roots` against the pre-install
    /// baseline to collect newly created or modified 1st-level folders,
    /// populated with current whitelist status from `db`.
    ///
    /// Can be called either after the installer exits or manually at any time
    /// (for installers that spawn child processes and exit early).
    pub fn finish_and_collect(&mut self, db: &Db) -> Vec<DetectedFolder> {
        self.watcher.take();
        self.watcher_rx.take();

        let mut detected = collect_new_or_changed(&self.roots, &self.baseline);
        apply_whitelist_status(db, &mut detected);
        detected
    }
}

fn start_optional_watcher(
    roots: &[PathBuf],
) -> (Option<DebouncedWatcher>, Option<mpsc::Receiver<PathBuf>>) {
    let existing_roots: Vec<PathBuf> = roots.iter().filter(|p| p.is_dir()).cloned().collect();
    if existing_roots.is_empty() {
        return (None, None);
    }

    match DebouncedWatcher::new(existing_roots, SuppressionSet::default()) {
        Ok((watcher, rx)) => (Some(watcher), Some(rx)),
        Err(_) => (None, None),
    }
}
