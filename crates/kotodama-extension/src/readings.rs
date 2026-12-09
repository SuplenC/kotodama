//! Answering the Selected text: the Actions a Reading that copies its result
//! offers, and what those Actions do once the Extension has answered.
//!
//! A Reading's id must not hold the text, and the Extension keeps none of
//! the text once it has answered, so an Action that runs on a Reading later
//! can't work its result out again. [`Kept`] holds what each Action does,
//! the result alone, until it runs or the next opening replaces it.
//!
//! # Owns
//!
//! - [`COPY`], [`PASTE`] and [`result_actions`]: Enter copies the result, "Paste Result" pastes it.
//! - [`Kept`]: the Outcomes of the latest opening's Readings.
//!
//! # Not here
//!
//! - Reading the text, and the Readings themselves: each Extension.

use std::fmt;

use kotodama_protocol::Action;
use kotodama_protocol::Clipboard;
use kotodama_protocol::Outcome;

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
/// answer until one runs.
///
/// Its `Debug` prints how many are kept and nothing else: the Outcomes are
/// worked out from the Selected text.
#[derive(Clone, Default)]
pub struct Kept {
    /// Each Reading's id, an Action's id, and what it does. A handful per
    /// opening, so a scan beats a map.
    outcomes: Vec<(String, String, Outcome)>,
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kept").field("outcomes", &self.outcomes.len()).finish()
    }
}

impl Kept {
    /// Forgets every Outcome kept. Call it as each Selected text arrives: the
    /// Daemon drops the Readings of the opening before.
    pub fn forget(&mut self) {
        self.outcomes.clear();
    }

    /// Keeps `result` as what [`COPY`] copies and [`PASTE`] pastes on the
    /// Reading `reading`.
    pub fn result(&mut self, reading: impl Into<String>, result: impl Into<String>) {
        let reading = reading.into();
        let result = result.into();
        self.keep(reading.clone(), PASTE, Outcome::Paste(Clipboard::Text(result.clone())));
        self.keep(reading, COPY, Outcome::Copy(Clipboard::Text(result)));
    }

    /// Keeps `outcome` as what `action` does on the Reading `reading`.
    pub fn keep(&mut self, reading: impl Into<String>, action: impl Into<String>, outcome: Outcome) {
        self.outcomes.push((reading.into(), action.into(), outcome));
    }

    /// What `action` does on the Reading `reading`, if it was kept. Every
    /// Outcome is forgotten then, whether one was found or not: once an
    /// Action runs on a Reading, the Daemon offers that Selected text no
    /// more.
    pub fn take(&mut self, reading: &str, action: &str) -> Option<Outcome> {
        let at = self
            .outcomes
            .iter()
            .position(|(kept, kept_action, _)| kept == reading && kept_action == action);
        let outcome = at.map(|at| self.outcomes.swap_remove(at).2);
        self.forget();
        outcome
    }
}

#[cfg(test)]
mod tests;
