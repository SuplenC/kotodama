//! Path Readings: whether the Selected text that names a path is a folder or a file Enter may
//! open, looked at on a thread of its own, so a slow disk never holds up the message loop.
//!
//! # Owns
//!
//! - What text may be a path, and what a path Reading may open: a folder, or a regular file that
//!   opening can't run.
//! - The thread that looks at the disk, and which paths wait for it.
//!
//! # Not here
//!
//! - The Readings of links and email addresses, which need no disk: `lib.rs`.
//! - Sending each answer to the Daemon: `main.rs`.

use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::thread;

use kotodama_extension::STACK_SIZE;
use kotodama_protocol::ItemKind;
use kotodama_protocol::Reading;

use crate::PATH;
use crate::read_as;

/// Text that may name a path, not yet looked at on disk.
pub struct PathCandidate {
    path: PathBuf,
    /// The Reading's title, which names the path as the text did.
    title: String,
}

impl fmt::Debug for PathCandidate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PathCandidate(<redacted>)")
    }
}

/// The path `text` names, if it is one word that starts with `/`, or with `~/` and there is a
/// `home`.
pub(crate) fn candidate(text: &str, home: Option<&Path>) -> Option<PathCandidate> {
    if text.contains(char::is_whitespace) {
        return None;
    }
    let path = match text.strip_prefix("~/") {
        Some(rest) => home?.join(rest),
        None if text.starts_with('/') => PathBuf::from(text),
        None => return None,
    };
    Some(PathCandidate {
        path,
        title: format!("Open {text}"),
    })
}

impl PathCandidate {
    /// The Reading of the path, if it is a folder or a regular file that opening can't run: one
    /// with no execute bit that is no `.desktop` file. A link is read as what it points to, under
    /// its own name, as the opener opens it.
    ///
    /// It costs a `stat`, and for a file an `lstat` and, behind a link, a walk of it. On a hung
    /// network mount any of them may block for good, so it runs on [`PathChecks`]' thread.
    #[must_use]
    pub fn check(&self) -> Option<Reading> {
        let shown = self.path.to_str()?;
        let metadata = fs::metadata(&self.path).ok()?;
        let path = self.path.clone();
        let kind = if metadata.is_dir() {
            ItemKind::Folder { path }
        } else if metadata.is_file() && !may_run(&self.path, &metadata) {
            ItemKind::File { path }
        } else {
            return None;
        };
        Some(read_as(&PATH, kind, self.title.clone(), shown.to_owned()))
    }
}

/// Whether opening the regular file at `path` may run something rather than show it: it has an
/// execute bit, which a file manager's opener may take as leave to run it, or it is a `.desktop`
/// file, by its own name or its link's target's, which KDE's opener runs as the launcher it is.
/// A file whose link can't be followed counts as one that may run.
fn may_run(path: &Path, metadata: &fs::Metadata) -> bool {
    if metadata.permissions().mode() & 0o111 != 0 || is_desktop_file(path) {
        return true;
    }
    match fs::symlink_metadata(path) {
        Ok(link) if link.is_symlink() => fs::canonicalize(path).map_or(true, |target| is_desktop_file(&target)),
        Ok(_) => false,
        Err(_) => true,
    }
}

fn is_desktop_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("desktop"))
}

/// A thread that checks one path at a time, apart from the message loop.
///
/// While a check hangs, only the newest path waits for it: a stuck mount costs one thread and
/// two paths, never a blocked loop or a growing queue. The Daemon waits 30 ms for the Readings as
/// the menu opens; one that comes later shows as a Late Result, and one that never comes is
/// absent.
pub struct PathChecks {
    shared: Arc<Shared>,
}

impl fmt::Debug for PathChecks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PathChecks").finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    /// Wakes the thread when a path waits or the checks are dropped.
    wake: Condvar,
}

#[derive(Default)]
struct Waiting {
    /// The next path to check, with the id of the Selected text it is.
    next: Option<(u64, PathCandidate)>,
    closed: bool,
}

impl PathChecks {
    /// Starts the thread, which runs `check` on each path in turn and gives `answer` the id of
    /// the Selected text it is and what `check` found. The thread ends once `answer` returns
    /// `false`.
    ///
    /// # Errors
    ///
    /// When the thread can't start.
    pub fn start(
        mut check: impl FnMut(&PathCandidate) -> Option<Reading> + Send + 'static,
        mut answer: impl FnMut(u64, Option<Reading>) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        thread::Builder::new()
            .name("paths".into())
            .stack_size(STACK_SIZE)
            .spawn(move || {
                while let Some((id, candidate)) = worker.next() {
                    if !answer(id, check(&candidate)) {
                        break;
                    }
                }
            })?;
        Ok(PathChecks { shared })
    }

    /// Hands the thread `candidate`, what the Selected text `id` may be, to check after any check
    /// underway. Returns the id of the path it replaces in the wait, if any, which the caller
    /// answers with nothing.
    pub fn check(&self, id: u64, candidate: PathCandidate) -> Option<u64> {
        let replaced = self.shared.lock().next.replace((id, candidate)).map(|(id, _)| id);
        self.shared.wake.notify_one();
        replaced
    }
}

impl Drop for PathChecks {
    /// Ends the thread once its check returns. It isn't joined, since that check may never return.
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_one();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().expect("path checks mutex poisoned")
    }

    /// The next path to check, once one waits, or `None` once the checks are dropped.
    fn next(&self) -> Option<(u64, PathCandidate)> {
        let mut waiting = self.lock();
        loop {
            if waiting.closed {
                return None;
            }
            if let Some(next) = waiting.next.take() {
                return Some(next);
            }
            waiting = self.wake.wait(waiting).expect("path checks mutex poisoned");
        }
    }
}

#[cfg(test)]
mod tests;
