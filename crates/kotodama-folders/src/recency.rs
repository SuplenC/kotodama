//! When the projects on a forge were last worked in, for the View that asks which repository a
//! bare `#123` is in. It is found on threads of its own: a project on a mount that doesn't answer
//! would otherwise hold up the protocol loop, and the next open's Selected text with it.
//!
//! # Owns
//!
//! - [`Recency`]: the `recency` thread, which answers each request within [`DEADLINE`], and the
//!   `last-work` thread, which looks at the projects' files, one request at a time.
//!
//! # Not here
//!
//! - When git last wrote a project's index, and the order that gives: `projects.rs`.
//! - The View: `items.rs`.

use std::fmt;
use std::io;
use std::path::Path;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use kotodama_extension::STACK_SIZE;

use crate::projects;
use crate::projects::Project;

/// How long a request waits for the projects' files before it is answered with them unranked. A
/// local disk answers in well under a millisecond, so a mount that hasn't answered by then is
/// taken for one that won't, and the user picks from the repositories unranked rather than wait:
/// the menu waits for the Action that asked.
pub const DEADLINE: Duration = Duration::from_millis(250);

/// The Action that asked which repository a bare `#123` is in. Its `Debug` prints nothing of the
/// number.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    pub invocation: u64,
    pub number: u64,
}

impl fmt::Debug for Asked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asked")
            .field("invocation", &self.invocation)
            .finish_non_exhaustive()
    }
}

/// The answer to an [`Asked`]: the projects on a forge, one for each repository, the one worked in
/// last first; by repository alone when their files didn't answer within [`DEADLINE`].
#[derive(Debug)]
pub struct Ranked {
    pub asked: Asked,
    pub projects: Vec<Project>,
}

/// Ranks the projects on threads of its own, answering every request within [`DEADLINE`].
#[derive(Debug)]
pub struct Recency(Sender<(Asked, Vec<Project>)>);

impl Recency {
    /// Starts the threads. `last_work` says when the project at a path was last worked in, and
    /// `ranked` is called once for each request, in the order they came. They stop when the
    /// [`Recency`] is dropped, or once a look the deadline gave up on ends.
    ///
    /// # Errors
    ///
    /// Fails if a thread can't be spawned.
    pub fn start(
        last_work: impl Fn(&Path) -> Option<SystemTime> + Send + 'static,
        ranked: impl Fn(Ranked) + Send + 'static,
    ) -> io::Result<Self> {
        Recency::start_with(DEADLINE, last_work, ranked)
    }

    fn start_with(
        deadline: Duration,
        last_work: impl Fn(&Path) -> Option<SystemTime> + Send + 'static,
        ranked: impl Fn(Ranked) + Send + 'static,
    ) -> io::Result<Self> {
        let (requests, received) = mpsc::channel();
        let (looks, looked_for) = mpsc::channel::<Vec<Project>>();
        let (found, results) = mpsc::channel();
        thread::Builder::new()
            .name("last-work".into())
            .stack_size(STACK_SIZE)
            .spawn(move || {
                for projects in looked_for {
                    if found.send(rank(&projects, &last_work)).is_err() {
                        return;
                    }
                }
            })?;
        thread::Builder::new()
            .name("recency".into())
            .stack_size(STACK_SIZE)
            .spawn(move || serve(deadline, &received, &looks, &results, &ranked))?;
        Ok(Recency(requests))
    }

    /// Ranks `projects` for `asked`, and returns at once.
    pub fn rank(&self, asked: Asked, projects: Vec<Project>) {
        let _ = self.0.send((asked, projects));
    }
}

/// `projects`, one for each repository, in the order [`projects::by_last_work`] gives them.
fn rank(projects: &[Project], last_work: impl Fn(&Path) -> Option<SystemTime>) -> Vec<Project> {
    projects::by_last_work(projects, last_work)
        .into_iter()
        .map(|(_, project)| project.clone())
        .collect()
}

/// The `recency` thread: hands each request to the `last-work` thread and answers with what it
/// finds, or, past `deadline`, with the projects unranked. A look the deadline gave up on keeps the
/// `last-work` thread until it ends, so the next request waits for it first, within its own
/// deadline: one look at a time, however many requests a mount that hangs sees, so what the
/// `last-work` thread answers before this request is sent is the earlier look's. Once the
/// `last-work` thread is gone, as when a look panicked, this request and every later one are
/// answered with the projects unranked at once: the Action that asked waits for its answer.
fn serve(
    deadline: Duration,
    received: &Receiver<(Asked, Vec<Project>)>,
    looks: &Sender<Vec<Project>>,
    results: &Receiver<Vec<Project>>,
    ranked: &impl Fn(Ranked),
) {
    let mut busy = false;
    let mut gone = false;
    for (asked, projects) in received {
        let until = Instant::now() + deadline;
        let mut sent = false;
        let found = loop {
            if gone {
                break None;
            }
            if !busy && !sent {
                if looks.send(projects.clone()).is_err() {
                    gone = true;
                    continue;
                }
                busy = true;
                sent = true;
            }
            match results.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(found) => {
                    busy = false;
                    if sent {
                        break Some(found);
                    }
                }
                Err(RecvTimeoutError::Timeout) => break None,
                Err(RecvTimeoutError::Disconnected) => gone = true,
            }
        };
        let projects = found.unwrap_or_else(|| rank(&projects, |_| None));
        ranked(Ranked { asked, projects });
    }
}

#[cfg(test)]
mod tests;
