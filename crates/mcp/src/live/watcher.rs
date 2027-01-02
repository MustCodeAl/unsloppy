//! Debounced background file watcher keeping [`super::state::LiveWorkspace`] warm and pushing
//! MCP `notifications/resources/updated` when subscribed live diagnostic resources change.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::model::ResourceUpdatedNotificationParam;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use unsloppy_engine::pack::LanguagePack;

use super::state::{LIVE_DIAGNOSTICS_URI_PREFIX, LIVE_SUMMARY_URI, LiveWorkspace};

const DEFAULT_POLL_INTERVAL_MS: u64 = 500;
const MIN_POLL_INTERVAL_MS: u64 = 100;
const MAX_POLL_INTERVAL_MS: u64 = 30_000;

struct ActiveWatcher {
    root: PathBuf,
    poll_interval_ms: u64,
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    handle: JoinHandle<()>,
}

impl Drop for ActiveWatcher {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.stop_notify.notify_waiters();
        self.handle.abort();
    }
}

/// Manages a single debounced background workspace watcher with graceful shutdown on stop or drop.
#[derive(Clone, Default)]
pub struct LiveWatcherController {
    active: Arc<Mutex<Option<ActiveWatcher>>>,
}

impl std::fmt::Debug for LiveWatcherController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let is_running = self.active.lock().is_ok_and(|g| g.is_some());
        f.debug_struct("LiveWatcherController")
            .field("watching", &is_running)
            .finish()
    }
}

impl LiveWatcherController {
    /// Creates an idle watcher controller.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts (or restarts) a debounced background polling watcher for `root`.
    ///
    /// Performs an initial warm refresh immediately on the background task and emits
    /// `notifications/resources/updated` whenever any subscribed resource changes.
    pub fn start(
        &self,
        root: PathBuf,
        packs: Arc<[&'static dyn LanguagePack]>,
        workspace: LiveWorkspace,
        poll_interval_ms: Option<u64>,
    ) -> u64 {
        let interval_ms = poll_interval_ms
            .unwrap_or(DEFAULT_POLL_INTERVAL_MS)
            .clamp(MIN_POLL_INTERVAL_MS, MAX_POLL_INTERVAL_MS);

        self.stop();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_notify = Arc::new(Notify::new());
        let task_flag = Arc::clone(&stop_flag);
        let task_notify = Arc::clone(&stop_notify);
        let task_root = root.clone();

        let handle = tokio::spawn(async move {
            let interval = Duration::from_millis(interval_ms);
            while !task_flag.load(Ordering::Acquire) {
                let ws_clone = workspace.clone();
                let packs_clone = Arc::clone(&packs);
                let root_clone = task_root.clone();
                let refreshed = tokio::task::spawn_blocking(move || {
                    ws_clone.refresh_workspace_incremental(&root_clone, &packs_clone)
                })
                .await;

                if let Ok(Ok(diff)) = refreshed
                    && !diff.changed_paths.is_empty()
                {
                    let mut uris = Vec::with_capacity(diff.changed_paths.len() + 1);
                    uris.push(LIVE_SUMMARY_URI.to_string());
                    for rel in diff.changed_paths {
                        uris.push(format!("{LIVE_DIAGNOSTICS_URI_PREFIX}{rel}"));
                    }
                    if let Err(err) = notify_subscribed_resources(&workspace, &uris).await {
                        let _closed = err.to_string();
                        break;
                    }
                }

                tokio::select! {
                    () = tokio::time::sleep(interval) => {}
                    () = task_notify.notified() => {
                        break;
                    }
                }
            }
        });

        if let Ok(mut guard) = self.active.lock() {
            *guard = Some(ActiveWatcher {
                root,
                poll_interval_ms: interval_ms,
                stop_flag,
                stop_notify,
                handle,
            });
        }
        interval_ms
    }

    /// Stops any active background watcher cleanly.
    pub fn stop(&self) {
        if let Ok(mut guard) = self.active.lock() {
            let _ = guard.take();
        }
    }

    /// Returns `(is_watching, watched_root, poll_interval_ms)`.
    #[must_use]
    pub fn status(&self, fallback_root: &Path) -> (bool, PathBuf, u64) {
        if let Ok(guard) = self.active.lock()
            && let Some(active) = guard.as_ref()
        {
            return (true, active.root.clone(), active.poll_interval_ms);
        }
        (false, fallback_root.to_path_buf(), DEFAULT_POLL_INTERVAL_MS)
    }
}

/// Pushes MCP `notifications/resources/updated` for every URI in `candidate_uris` that a client
/// subscribed to on the active session peer.
///
/// # Errors
/// Returns `rmcp::ServiceError` if the active MCP transport rejects the notification.
pub async fn notify_subscribed_resources(
    workspace: &LiveWorkspace,
    candidate_uris: &[String],
) -> Result<(), rmcp::ServiceError> {
    let Some(peer) = workspace.peer() else {
        return Ok(());
    };
    let targets = workspace.filter_subscribed(candidate_uris);
    for uri in targets {
        peer.notify_resource_updated(ResourceUpdatedNotificationParam::new(uri))
            .await?;
    }
    Ok(())
}
