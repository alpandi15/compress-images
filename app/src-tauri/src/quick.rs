//! Quick mode (SPEC §4.3): `compress-images-app --compress <PATH>...`, used by the OS
//! context menu. File managers often launch one process per selected item, so paths that
//! arrive within a short debounce window are merged into a single batch.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const FLAG: &str = "--compress";
pub const DEBOUNCE: Duration = Duration::from_millis(500);

/// Extracts the paths after `--compress` (resolved against `cwd`), or `None` if the flag is
/// absent. `argv[0]` (the program) is ignored.
pub fn parse_args<I, S>(argv: I, cwd: &Path) -> Option<Vec<PathBuf>>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let args: Vec<OsString> = argv.into_iter().skip(1).map(Into::into).collect();
    let pos = args.iter().position(|a| a == FLAG)?;
    Some(
        args[pos + 1..]
            .iter()
            .filter(|a| !a.is_empty())
            .map(|a| {
                let p = PathBuf::from(a);
                if p.is_absolute() {
                    p
                } else {
                    cwd.join(p)
                }
            })
            .collect(),
    )
}

#[derive(Default)]
struct State {
    /// Paths still inside the debounce window.
    pending: Vec<PathBuf>,
    /// Bumped on every arrival; a timer only fires if no newer arrival happened.
    generation: u64,
    /// Batches ready for the quick window to pick up.
    ready: Vec<PathBuf>,
}

/// Debounced collector. `on_ready` runs (on a background thread) whenever a batch settles.
#[derive(Clone)]
pub struct QuickQueue {
    state: Arc<Mutex<State>>,
    delay: Duration,
}

impl QuickQueue {
    pub fn new(delay: Duration) -> Self {
        Self {
            state: Arc::default(),
            delay,
        }
    }

    pub fn push(&self, paths: Vec<PathBuf>, on_ready: impl FnOnce() + Send + 'static) {
        let Some(generation) = self.arrive(paths) else {
            return;
        };
        let this = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(this.delay);
            if this.settle(generation) {
                on_ready();
            }
        });
    }

    /// Adds paths to the open window and returns the generation its timer must match.
    fn arrive(&self, paths: Vec<PathBuf>) -> Option<u64> {
        if paths.is_empty() {
            return None;
        }
        let mut s = self.state.lock().ok()?;
        s.pending.extend(paths);
        s.generation += 1;
        Some(s.generation)
    }

    /// Called when a timer expires: moves the pending paths to the ready batch, unless a newer
    /// arrival has restarted the window.
    fn settle(&self, generation: u64) -> bool {
        let Ok(mut s) = self.state.lock() else {
            return false;
        };
        if s.generation != generation {
            return false;
        }
        let batch = std::mem::take(&mut s.pending);
        s.ready.extend(batch);
        true
    }

    /// Takes the settled batch (deduplicated, order kept), if any.
    pub fn take_ready(&self) -> Vec<PathBuf> {
        let Ok(mut s) = self.state.lock() else {
            return vec![];
        };
        let mut seen = std::collections::HashSet::new();
        std::mem::take(&mut s.ready)
            .into_iter()
            .filter(|p| seen.insert(p.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_compress_flag() {
        let cwd = Path::new("/work");
        assert_eq!(parse_args(["app"], cwd), None);
        assert_eq!(parse_args(["app", "--other"], cwd), None);
        assert_eq!(parse_args(["app", FLAG], cwd), Some(vec![]));
        assert_eq!(
            parse_args(["app", FLAG, "/abs/a.jpg", "rel/b.png", ""], cwd),
            Some(vec![
                PathBuf::from("/abs/a.jpg"),
                PathBuf::from("/work/rel/b.png")
            ])
        );
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    // The window logic is tested without timers: sleeping tests fail on slow CI machines.
    #[test]
    fn merges_arrivals_within_window_into_one_batch() {
        let q = QuickQueue::new(DEBOUNCE);
        let timers: Vec<u64> = ["a", "b", "c", "a"]
            .iter()
            .map(|p| q.arrive(paths(&[p])).unwrap())
            .collect();
        let fired: Vec<bool> = timers.into_iter().map(|g| q.settle(g)).collect();
        assert_eq!(fired, [false, false, false, true], "only the last fires");
        assert_eq!(q.take_ready(), paths(&["a", "b", "c"]), "dedup, in order");
        assert!(q.take_ready().is_empty());
    }

    #[test]
    fn separate_bursts_make_separate_batches() {
        let q = QuickQueue::new(DEBOUNCE);
        for name in ["a", "b"] {
            let timer = q.arrive(paths(&[name])).unwrap();
            assert!(q.settle(timer));
            assert_eq!(q.take_ready(), paths(&[name]));
        }
    }

    #[test]
    fn push_calls_back_once_the_batch_is_ready() {
        let q = QuickQueue::new(Duration::from_millis(1));
        let (tx, rx) = std::sync::mpsc::channel();
        q.push(vec![], || panic!("nothing to do for an empty push"));
        q.push(paths(&["a"]), move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(q.take_ready(), paths(&["a"]));
    }
}
