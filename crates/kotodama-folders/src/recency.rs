//! When the projects on a forge were last worked in, for the View that asks which repository a
//! bare `#123` is in.
//!
//! # Owns
//!
//! - [`Recency`]: ranking the projects for a request.
//!
//! # Not here
//!
//! - When git last wrote a project's index, and the order that gives: `projects.rs`.
//! - The View: `items.rs`.

use std::fmt;
use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::Duration;
use std::time::SystemTime;

use crate::projects::Project;

/// How long a request waits for the projects' files.
pub const DEADLINE: Duration = Duration::from_millis(250);

/// The Action that asked which repository a bare `#123` is in.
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

/// The answer to an [`Asked`].
#[derive(Debug)]
pub struct Ranked {
    pub asked: Asked,
    pub projects: Vec<Project>,
}

type LastWork = Box<dyn Fn(&Path) -> Option<SystemTime> + Send>;

/// Ranks the projects for each request.
pub struct Recency {
    last_work: Mutex<LastWork>,
    ranked: Mutex<Box<dyn Fn(Ranked) + Send>>,
}

impl fmt::Debug for Recency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Recency")
    }
}

impl Recency {
    /// # Errors
    ///
    /// Never.
    pub fn start(
        last_work: impl Fn(&Path) -> Option<SystemTime> + Send + 'static,
        ranked: impl Fn(Ranked) + Send + 'static,
    ) -> io::Result<Self> {
        Recency::start_with(DEADLINE, last_work, ranked)
    }

    fn start_with(
        _deadline: Duration,
        last_work: impl Fn(&Path) -> Option<SystemTime> + Send + 'static,
        ranked: impl Fn(Ranked) + Send + 'static,
    ) -> io::Result<Self> {
        Ok(Recency {
            last_work: Mutex::new(Box::new(last_work)),
            ranked: Mutex::new(Box::new(ranked)),
        })
    }

    /// Ranks `projects` for `asked`.
    pub fn rank(&self, asked: Asked, projects: Vec<Project>) {
        let last_work = self.last_work.lock().unwrap_or_else(PoisonError::into_inner);
        let mut projects: Vec<(Option<SystemTime>, Project)> = projects
            .into_iter()
            .map(|project| (last_work(&project.path), project))
            .collect();
        projects.sort_by(|(a, _), (b, _)| b.cmp(a));
        let projects = projects.into_iter().map(|(_, project)| project).collect();
        (self.ranked.lock().unwrap_or_else(PoisonError::into_inner))(Ranked { asked, projects });
    }
}

#[cfg(test)]
mod tests;
