//! The installed applications, held between visits to `@` mode.
//!
//! A scan costs a few hundred milliseconds on Windows, nearly all of it spent
//! by the shell putting its Applications folder together before it hands over
//! the first item, so there is nothing to shave off on this side. What the mode
//! shows is the last list instead, straight away, while a scan on a background
//! thread finds out whether it is still right.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use launchtype_core::apps::App;

struct Inner {
    scan: Box<dyn Fn() -> Vec<App> + Send + Sync>,
    apps: Mutex<Vec<App>>,
    /// Held by the background scan while it runs, so there is only ever one.
    scanning: Mutex<()>,
}

/// A handle on the list; clones share it. Behind a lock of its own rather than
/// in the shell, which a modal dialog may have borrowed when a scan finishes.
#[derive(Clone)]
pub struct AppsCache(Arc<Inner>);

impl AppsCache {
    /// Nothing is scanned until [`Self::refresh`] or [`Self::apps`] is called.
    pub fn new(scan: impl Fn() -> Vec<App> + Send + Sync + 'static) -> Self {
        AppsCache(Arc::new(Inner {
            scan: Box::new(scan),
            apps: Mutex::new(Vec::new()),
            scanning: Mutex::new(()),
        }))
    }

    /// The list as last scanned. Only when there has been no scan yet does this
    /// take the time to do one.
    ///
    /// It does its own even if the background one is about to finish: that one
    /// goes through COM, which may need the UI thread to answer a call, and the
    /// UI thread is where this waits.
    pub fn apps(&self) -> Vec<App> {
        let held = self.held().clone();
        if !held.is_empty() {
            return held;
        }
        self.store((self.0.scan)());
        self.held().clone()
    }

    /// Scan again on a background thread, and call `on_change` from it if the
    /// list is no longer the same. Does nothing while a scan is already running.
    pub fn refresh(&self, on_change: impl FnOnce() + Send + 'static) {
        let cache = self.clone();
        std::thread::spawn(move || {
            let changed = {
                let _scanning = match cache.0.scanning.try_lock() {
                    Ok(guard) => guard,
                    Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                    Err(TryLockError::WouldBlock) => return,
                };
                cache.store((cache.0.scan)())
            };
            if changed {
                on_change();
            }
        });
    }

    fn held(&self) -> MutexGuard<'_, Vec<App>> {
        self.0.apps.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep what a scan found; returns whether it was news. No machine has no
    /// applications, so an empty scan is one the OS refused, and the list
    /// already held is the better answer.
    fn store(&self, found: Vec<App>) -> bool {
        let mut held = self.held();
        if found.is_empty() || *held == found {
            return false;
        }
        *held = found;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use launchtype_core::apps::AppTarget;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    const LONG_ENOUGH: Duration = Duration::from_secs(10);

    fn app(name: &str) -> App {
        App { name: name.into(), target: AppTarget::Path(name.into()) }
    }

    /// A cache over a machine whose applications the test can change, and the
    /// number of times it has been scanned.
    fn machine(names: &[&str]) -> (AppsCache, Arc<Mutex<Vec<App>>>, Arc<AtomicUsize>) {
        let installed = Arc::new(Mutex::new(names.iter().map(|name| app(name)).collect::<Vec<_>>()));
        let scans = Arc::new(AtomicUsize::new(0));
        let cache = AppsCache::new({
            let (installed, scans) = (installed.clone(), scans.clone());
            move || {
                scans.fetch_add(1, Ordering::SeqCst);
                installed.lock().unwrap().clone()
            }
        });
        (cache, installed, scans)
    }

    /// Refresh, wait for the scan to be over, and say whether it reported a
    /// change. The callback is dropped unused when there was none, which closes
    /// the channel.
    fn refresh(cache: &AppsCache) -> bool {
        let (tx, rx) = mpsc::channel();
        cache.refresh(move || tx.send(()).unwrap());
        match rx.recv_timeout(LONG_ENOUGH) {
            Ok(()) => true,
            Err(mpsc::RecvTimeoutError::Disconnected) => false,
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("the scan never finished"),
        }
    }

    #[test]
    fn the_list_is_scanned_once_and_then_held() {
        let (cache, _, scans) = machine(&["Firefox"]);
        assert_eq!(cache.apps(), [app("Firefox")]);
        assert_eq!(cache.apps(), [app("Firefox")]);
        assert_eq!(scans.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_refresh_ahead_of_the_first_visit_leaves_it_nothing_to_scan() {
        let (cache, _, scans) = machine(&["Firefox"]);
        assert!(refresh(&cache));
        assert_eq!(cache.apps(), [app("Firefox")]);
        assert_eq!(scans.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_refresh_reports_programs_installed_and_removed() {
        let (cache, installed, _) = machine(&["Firefox"]);
        cache.apps();
        assert!(!refresh(&cache), "nothing had changed");

        installed.lock().unwrap().push(app("Zoom"));
        assert_eq!(cache.apps(), [app("Firefox")], "the old list stands until the scan is over");
        assert!(refresh(&cache));
        assert_eq!(cache.apps(), [app("Firefox"), app("Zoom")]);

        installed.lock().unwrap().remove(0);
        assert!(refresh(&cache));
        assert_eq!(cache.apps(), [app("Zoom")]);
    }

    #[test]
    fn a_scan_that_comes_back_empty_does_not_wipe_the_list() {
        let (cache, installed, _) = machine(&["Firefox"]);
        cache.apps();
        installed.lock().unwrap().clear();
        assert!(!refresh(&cache));
        assert_eq!(cache.apps(), [app("Firefox")]);
    }

    /// Going in and out of the mode quickly must not pile scans up, and the
    /// list stays readable while one is running.
    #[test]
    fn only_one_background_scan_runs_at_a_time() {
        let (started_tx, started) = mpsc::channel();
        let (finish, finish_rx) = mpsc::channel::<()>();
        let finish_rx = Mutex::new(finish_rx);
        let cache = AppsCache::new(move || {
            started_tx.send(()).unwrap();
            finish_rx.lock().unwrap().recv_timeout(LONG_ENOUGH).unwrap();
            vec![app("Firefox")]
        });
        cache.store(vec![app("Zoom")]);

        let (done_tx, done) = mpsc::channel();
        cache.refresh(move || done_tx.send(()).unwrap());
        started.recv_timeout(LONG_ENOUGH).unwrap();

        assert!(!refresh(&cache), "the second one has nothing to do");
        assert_eq!(cache.apps(), [app("Zoom")]);
        assert!(started.try_recv().is_err(), "a second scan was started");

        finish.send(()).unwrap();
        done.recv_timeout(LONG_ENOUGH).unwrap();
        assert_eq!(cache.apps(), [app("Firefox")]);
    }
}
