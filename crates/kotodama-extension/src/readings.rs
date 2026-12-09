//! Answering the Selected text: the Actions a Reading that copies its result
//! offers, and what those Actions do once the Extension has answered.
//!
//! A Reading's id must not hold the text, and the Extension keeps none of
//! the text once it has answered, so an Action that runs on a Reading later
//! can't work its result out again. [`Kept`] holds what each Action does,
//! the result alone, until one runs, the next opening replaces it, or
//! [`HOLD`] passes, whichever comes first.
//!
//! # Owns
//!
//! - [`COPY`], [`PASTE`] and [`result_actions`]: Enter copies the result, "Paste Result" pastes it.
//! - [`Kept`]: the Outcomes of the latest opening's Readings, and the thread that forgets them once
//!   they are held [`HOLD`].
//!
//! # Not here
//!
//! - Reading the text, and the Readings themselves: each Extension.

use std::fmt;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use kotodama_protocol::Action;
use kotodama_protocol::Clipboard;
use kotodama_protocol::Outcome;

use crate::STACK_SIZE;

/// The longest a Reading's results are held after the answer. The Extension
/// is not told when the menu hides, and a result copied from a Reading is
/// worked out from the text, so it must not linger in memory while the menu
/// sits closed: ten minutes is longer than anyone looks at an open menu
/// before acting on it.
pub const HOLD: Duration = Duration::from_mins(10);

/// The primary Action of a Reading: copies its result, and the menu closes.
pub const COPY: &str = "copy";
/// The second Action of a Reading: pastes its result into the window the
/// user came from.
pub const PASTE: &str = "paste";

/// A Reading's own Actions for its result: Copy Result, which Enter runs,
/// then Paste Result. An Extension adds its others after these.
#[must_use]
pub fn result_actions() -> Vec<Action> {
    vec![Action::new(COPY, "Copy Result"), Action::new(PASTE, "Paste Result")]
}

/// What each Action on the latest opening's Readings does, kept from the
/// answer until one runs, the next opening, or [`HOLD`] after the first is
/// kept. Past [`HOLD`], a thread of its own forgets them, so they are gone
/// from memory even when the Extension hears nothing more.
///
/// Its `Debug` prints how many are kept and nothing else: the Outcomes are
/// worked out from the Selected text.
pub struct Kept {
    shared: Arc<Shared>,
    /// Whether the thread that forgets the Outcomes past [`HOLD`] runs; it
    /// starts with the first Outcome kept.
    forgetting: bool,
}

/// What [`Kept`] shares with its forgetting thread.
struct Shared {
    held: Mutex<Held>,
    /// Wakes the forgetting thread when the deadline is set or [`Kept`] is
    /// dropped.
    changed: Condvar,
    /// Tells the time: [`Instant::now`], or a test's clock.
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
}

#[derive(Default)]
struct Held {
    /// Each Reading's id, an Action's id, and what it does. A handful per
    /// opening, so a scan beats a map.
    outcomes: Vec<(String, String, Outcome)>,
    /// When the Outcomes are forgotten: [`HOLD`] after the first was kept.
    /// `None` while none are.
    until: Option<Instant>,
    /// Whether [`Kept`] is dropped, which ends the forgetting thread.
    closed: bool,
}

impl Default for Kept {
    fn default() -> Self {
        Kept::with_clock(Instant::now)
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let mut held = self.shared.lock();
        held.forget();
        held.closed = true;
        self.shared.changed.notify_all();
    }
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kept").field("outcomes", &self.held()).finish()
    }
}

impl Kept {
    /// Keeps Outcomes as of `clock`'s time.
    fn with_clock(clock: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Kept {
            shared: Arc::new(Shared {
                held: Mutex::new(Held::default()),
                changed: Condvar::new(),
                clock: Box::new(clock),
            }),
            forgetting: false,
        }
    }

    /// Forgets every Outcome kept. Call it as each Selected text arrives: the
    /// Daemon drops the Readings of the opening before.
    pub fn forget(&mut self) {
        self.shared.lock().forget();
    }

    /// Keeps `result` as what [`COPY`] copies and [`PASTE`] pastes on the
    /// Reading `reading`.
    pub fn result(&mut self, reading: impl Into<String>, result: impl Into<String>) {
        let reading = reading.into();
        let result = result.into();
        self.keep(reading.clone(), PASTE, Outcome::Paste(Clipboard::Text(result.clone())));
        self.keep(reading, COPY, Outcome::Copy(Clipboard::Text(result)));
    }

    /// Keeps `outcome` as what `action` does on the Reading `reading`, for
    /// [`HOLD`] at most after the first Outcome kept since none were.
    pub fn keep(&mut self, reading: impl Into<String>, action: impl Into<String>, outcome: Outcome) {
        let now = (self.shared.clock)();
        let mut held = self.shared.lock();
        held.forget_if_due(now);
        if held.until.is_none() {
            held.until = Some(now + HOLD);
            self.shared.changed.notify_all();
        }
        held.outcomes.push((reading.into(), action.into(), outcome));
        drop(held);
        self.start_forgetting();
    }

    /// What `action` does on the Reading `reading`, if it was kept and
    /// [`HOLD`] has not passed. Every Outcome is forgotten then, whether one
    /// was found or not: once an Action runs on a Reading, the Daemon offers
    /// that Selected text no more.
    pub fn take(&mut self, reading: &str, action: &str) -> Option<Outcome> {
        let now = (self.shared.clock)();
        let mut held = self.shared.lock();
        held.forget_if_due(now);
        let at = held
            .outcomes
            .iter()
            .position(|(kept, kept_action, _)| kept == reading && kept_action == action);
        let outcome = at.map(|at| held.outcomes.swap_remove(at).2);
        held.forget();
        outcome
    }

    /// How many Outcomes are held.
    fn held(&self) -> usize {
        self.shared.lock().outcomes.len()
    }

    /// Starts the thread that forgets the Outcomes once they are held
    /// [`HOLD`], unless it runs. Without it, they are still refused past
    /// [`HOLD`], and forgotten at the next call.
    fn start_forgetting(&mut self) {
        if self.forgetting {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let spawned = thread::Builder::new()
            .name("kept".into())
            .stack_size(STACK_SIZE)
            .spawn(move || shared.forget_when_due());
        match spawned {
            Ok(_) => self.forgetting = true,
            Err(err) => crate::log!("couldn't start the thread that forgets kept Outcomes: {err}"),
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().expect("kept outcomes mutex poisoned")
    }

    /// Forgets the Outcomes each time [`HOLD`] passes after they were kept,
    /// until [`Kept`] is dropped.
    fn forget_when_due(&self) {
        let mut held = self.lock();
        while !held.closed {
            let Some(until) = held.until else {
                held = self.changed.wait(held).expect("kept outcomes mutex poisoned");
                continue;
            };
            let now = (self.clock)();
            if held.forget_if_due(now) {
                continue;
            }
            held = self
                .changed
                .wait_timeout(held, until.saturating_duration_since(now))
                .expect("kept outcomes mutex poisoned")
                .0;
        }
    }
}

impl Held {
    fn forget(&mut self) {
        self.outcomes.clear();
        self.until = None;
    }

    /// Forgets the Outcomes if they have been held [`HOLD`] by `now`, and
    /// says whether it did.
    fn forget_if_due(&mut self, now: Instant) -> bool {
        let due = self.until.is_some_and(|until| now >= until);
        if due {
            self.forget();
        }
        due
    }
}

#[cfg(test)]
mod tests;
