//! The Selected text on the Daemon's side: which opens read it, holding the
//! open back while the desktop reads it, the menus' visibility it is judged
//! by, the switch, and who gets it.
//!
//! An open is plain when it asks for nothing: `open` with no query (an app's
//! word is one), no View, or a `toggle` that opens the menu, which the Daemon
//! knows from the menu's `Shown` and `Hidden`. A plain open with a fresh
//! change has the desktop read it, and the menus wait for the text, as for
//! `open --view`'s View, in `held` until it comes or `selected_text::WAIT`
//! is up.
//!
//! The search side reads the text through [`Daemon::selected_text`], and
//! marks it used with `self.selected.used()` once an Action runs on it.
//!
//! # Owns
//!
//! - Reading `[selected_text]`, the desktop's watching, and `Status`'s readers and refusals.
//! - Which opens read the Selected text, and starting the read.
//! - The menus' visibility, from `Shown` to `Hidden` or `Closed`.
//!
//! # Not here
//!
//! - When a change is fresh, the read's state and the text: `crate::selected_text`.
//! - Holding and passing on what the menus are asked: `front_ends.rs` (`ask_menus`,
//!   `release_held`).

use std::sync::Arc;
use std::time::Instant;

use kotodama_protocol::FromFrontEnd;
use kotodama_protocol::Manifest;
use kotodama_protocol::SelectedTextReaders;

use super::Daemon;
use super::Desktop;
use super::FrontEndId;
use super::Launcher;
use super::State;
use crate::history::Store;
use crate::problem;
use crate::problem::Report;
use crate::selected_text::Settings;

impl<L: Launcher, D: Desktop, S: Store> Daemon<L, D, S> {
    /// The Selected text of this open, if one was read: for the search side,
    /// until the menu hides.
    pub fn selected_text(&self) -> Option<&str> {
        self.selected.text()
    }

    /// Reads `[selected_text]`. The desktop watches the primary selection
    /// while the switch is on, and lets go of it once it is off.
    pub(super) fn load_selected_text(&mut self, report: &mut Report) {
        let settings = Settings::from_config(&self.config, report);
        if settings.enabled != self.selected_settings.enabled {
            if settings.enabled {
                self.desktop.watch_selection(Some(Arc::clone(self.selected.changes())));
            } else {
                self.desktop.watch_selection(None);
                self.selected.off();
            }
        }
        self.selected_settings = settings;
    }

    /// Works out who gets the Selected text and who is refused it, for
    /// `Status`, and the refused names that are no Extension's, as problems.
    /// Called whenever the config or the Extensions change.
    pub(super) fn load_readers(&mut self) {
        let settings = &self.selected_settings;
        let readers = settings.enabled.then(|| {
            let mut sent_to: Vec<String> = (self.extensions.iter())
                .filter(|ext| !matches!(ext.state, State::Removed) && gets_text(&ext.found.manifest))
                .map(|ext| ext.name().to_owned())
                .filter(|name| !settings.refused.contains(name))
                .collect();
            sent_to.sort_unstable();
            SelectedTextReaders {
                sent_to,
                refused: settings.refused.clone(),
            }
        });
        let mut report = Report::new();
        if settings.enabled {
            let known = |name: &String| {
                (self.installed.iter().map(|found| &found.manifest.name))
                    .chain(self.extensions.iter().map(|ext| &ext.found.manifest.name))
                    .any(|known| known == name)
            };
            for name in settings.refused.iter().filter(|&name| !known(name)) {
                report.add("selected_text.refused", format!("no Extension is called `{name}`"));
            }
        }
        self.problems.dirty |= problem::replace(&mut self.problems.selected_text, report.into_problems());
        if readers != self.readers {
            self.readers = readers;
            self.problems.unsent = true;
        }
    }

    /// Whether `message`, from `from`, opens the menu plainly: `open` with
    /// nothing asked, or a `toggle` while the menu is hidden.
    pub(super) fn opens_plainly(&self, from: FrontEndId, message: &FromFrontEnd) -> bool {
        match message {
            FromFrontEnd::Open { query, view } => query.is_empty() && view.is_none(),
            FromFrontEnd::Toggle => self
                .menu(from)
                .and_then(|id| self.sessions.get(&id))
                .is_none_or(|session| session.shown_at.is_none()),
            _ => false,
        }
    }

    /// A plain open at `now`: the desktop reads the Selected text if the
    /// primary selection changed freshly, and the menus wait for it. Without
    /// a fresh change it costs one atomic load and a comparison or two.
    pub(super) fn read_selected_text(&mut self, now: Instant) {
        if !self.selected_settings.enabled {
            return;
        }
        let showing = self.sessions.values().filter_map(|session| session.shown_at);
        let Some(change) = self.selected.fresh(now, self.selected_settings.fresh, showing) else {
            return;
        };
        let (id, deadline) = self.selected.read(change, now);
        self.desktop.read_selection(id, deadline);
    }

    /// The menu `id` became visible at `now`.
    pub(super) fn menu_shown(&mut self, id: FrontEndId, now: Instant) {
        if let Some(session) = self.sessions.get_mut(&id) {
            session.shown_at.get_or_insert(now);
        }
    }

    /// The menu `id` stopped being visible, or went away: what was highlighted
    /// while it showed was highlighted in it, and the text of the open is
    /// dropped. A Front end that never showed, as `kotodama` hanging up once
    /// it is answered, changes nothing.
    pub(super) fn menu_hidden(&mut self, id: FrontEndId) {
        if let Some(shown) = self.sessions.get_mut(&id).and_then(|session| session.shown_at.take()) {
            self.selected.hidden(shown);
        }
    }
}

/// Whether an Extension of `manifest` gets the Selected text, unless
/// refused: its patterns sign it up, or it contributes an Action to the
/// plain text kind.
fn gets_text(manifest: &Manifest) -> bool {
    manifest.selected_text.is_some()
        || manifest
            .contributed_actions
            .iter()
            .any(|contributed| contributed.to.kind().is_some_and(|kind| kind.as_str() == "text"))
}
