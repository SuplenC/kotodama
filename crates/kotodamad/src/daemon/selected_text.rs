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
//! Once the text is read, it goes to each running Extension that signed up
//! for it, isn't refused and has a pattern that matches it, and the menus
//! wait on, until every one is done or the same budget, counted from the
//! request, is up. Then the menu the open is for, showing the Empty query,
//! gets it, Readings and the plain row first, before it is asked to open; a
//! Reading that comes later is a Late Result, with the open as its
//! keystroke.
//!
//! # Owns
//!
//! - Reading `[selected_text]`, the desktop's watching, and `Status`'s readers and refusals.
//! - Which opens read the Selected text, starting the read, and asking for Readings.
//! - Taking in Readings, and the plain row's Actions.
//! - The menus' visibility, from `Shown` to `Hidden` or `Closed`, and the menu each open is read
//!   for, the one whose Empty query gets the rows and whose hiding ends the open.
//!
//! # Not here
//!
//! - When a change is fresh, the read's state and the text: `crate::selected_text`.
//! - The Readings' order and the plain row's Item: `crate::selected_rows`.
//! - Holding and passing on what the menus are asked: `front_ends.rs` (`ask_menus`,
//!   `release_held`).
//! - Ranking the rows and running their Actions: `search.rs`, `empty.rs`, `rows.rs`, `picks.rs`.

use std::sync::Arc;
use std::time::Instant;

use kotodama_protocol::Action;
use kotodama_protocol::FromFrontEnd;
use kotodama_protocol::Manifest;
use kotodama_protocol::OfferedAction;
use kotodama_protocol::Reading;
use kotodama_protocol::SelectedTextReaders;
use kotodama_protocol::ToExtension;

use super::Daemon;
use super::Desktop;
use super::ExtensionId;
use super::FrontEndId;
use super::Launcher;
use super::OWN;
use super::Session;
use super::Source;
use super::State;
use super::Update;
use crate::history::Store;
use crate::index::Reach;
use crate::problem;
use crate::problem::Report;
use crate::selected_rows::Plain;
use crate::selected_rows::Taken;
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
                self.forget_selected_rows();
            }
        }
        self.selected_settings = settings;
        self.offer_on_plain_row();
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

    /// A plain open at `now`, asked by `from`: the desktop reads the Selected
    /// text if the primary selection changed freshly, for the menu `from`
    /// opens, and the menus wait for it. Without a fresh change it costs one
    /// atomic load and a comparison or two.
    pub(super) fn read_selected_text(&mut self, from: FrontEndId, now: Instant) {
        if !self.selected_settings.enabled {
            return;
        }
        let showing = self.sessions.values().filter_map(|session| session.shown_at);
        let Some(change) = self.selected.fresh(now, self.selected_settings.fresh, showing) else {
            return;
        };
        let (id, deadline) = self.selected.read(change, now);
        self.forget_selected_rows();
        self.selected_menu = self.menu(from);
        self.readings.start(id, deadline);
        self.desktop.read_selection(id, deadline);
    }

    /// The desktop answered the read the open waits on: with text, it goes
    /// to every Extension that reads it, and the open waits for their
    /// Readings; without, the open goes on.
    pub(super) fn selected_text_arrived(&mut self, now: Instant) {
        let Some(text) = self.selected.text() else {
            self.selected_text_settled(now);
            return;
        };
        let id = self.readings.id();
        let mut asked = Vec::new();
        for (n, ext) in self.extensions.iter().enumerate() {
            let said_unusable = ext.status.as_ref().is_some_and(|status| !status.usable);
            if ext.sender().is_none()
                || said_unusable
                || self.refused(ext.name())
                || !ext.found.patterns.iter().any(|pattern| pattern.is_match(text))
            {
                continue;
            }
            if ext.send(ToExtension::SelectedText {
                id,
                text: text.to_owned(),
            }) {
                asked.push(ExtensionId(n));
            }
        }
        self.plain = Some(Plain::new(text, self.offered_on_plain_row()));
        self.readings.ask(asked);
        if self.readings.all_done() {
            self.selected_text_settled(now);
        }
    }

    /// The open stops waiting for the Selected text and its Readings: the
    /// menu it opens, showing the Empty query, gets it, Readings first,
    /// before it is asked to open, and Readings that come later rank as
    /// Late Results of the open. The other menus are left as they are: the
    /// open is no keystroke of theirs.
    pub(super) fn selected_text_settled(&mut self, now: Instant) {
        self.readings.settle();
        self.order_readings(now);
        let Some(id) = self.selected_menu else {
            return;
        };
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        if session.searched && session.query.is_empty() {
            session.update = Update::Fresh;
            session.typed = now;
            session.selection_moved = false;
            self.refresh(id, now);
        }
    }

    /// Whether the open waits for the Selected text or its Readings: the
    /// menu it is for, showing the Empty query, gets them first.
    pub(super) fn awaits_selected_text(&self) -> bool {
        self.selected.reading() || self.readings.waits()
    }

    /// Whether the rows of the Selected text are `session`'s: the menu the
    /// text was read for. No other menu shows, finds or runs them.
    pub(super) fn selected_rows_in(&self, session: &Session) -> bool {
        self.selected_menu == Some(session.id)
    }

    /// Takes the Readings the Extension `id` answered the open
    /// `selected_text` with. One for an earlier open, or from an Extension
    /// not asked, is dropped; one the Daemon refuses is rejected, among
    /// them one with the id of a Result the Extension holds already.
    pub(super) fn take_readings(
        &mut self,
        id: ExtensionId,
        selected_text: u64,
        readings: Vec<Reading>,
        done: bool,
        now: Instant,
    ) {
        let name = self.extensions[id.0].name().to_owned();
        let (index, views, sessions) = (&self.index, &self.views, &self.sessions);
        let holds = |item: &str| {
            index.find(id, item).is_some()
                || views.item(id, item).is_some()
                || (sessions.values()).any(|session| session.live[id.0].results.iter().any(|live| live.item.id == item))
        };
        let Taken::Kept { added, rejected } = self.readings.take(id, &name, selected_text, readings, done, holds)
        else {
            log::debug!("{name}: dropping Readings for an opening that is over");
            return;
        };
        // The reason names the Reading by its id, which the Extension may
        // have made from the text, so it goes to the Extension alone.
        for reason in rejected {
            log::warn!("{name}: rejected a Reading, and told it why");
            self.extensions[id.0].send(ToExtension::Rejected { reason });
        }
        if self.readings.waits() {
            if self.readings.all_done() {
                self.selected_text_settled(now);
            }
            return;
        }
        if added {
            self.order_readings(now);
            if let Some(session) = self.selected_menu.and_then(|menu| self.sessions.get_mut(&menu))
                && session.searched
                && session.reach == Reach::Root
            {
                session.update = session.update.max(Update::Late);
            }
        }
    }

    /// Puts the Readings in the order they are offered, habit first.
    fn order_readings(&mut self, now: Instant) {
        if self.readings.is_empty() {
            return;
        }
        let when = self.when(now);
        let history = &self.history;
        self.readings.order(|id| history.frecency(OWN, id, when));
    }

    /// Drops the Readings and the plain row: the text of the open is gone.
    /// A menu still listing one ranks again.
    pub(super) fn forget_selected_rows(&mut self) {
        if self.readings.is_empty() && self.plain.is_none() {
            self.readings.clear();
            return;
        }
        self.readings.clear();
        self.plain = None;
        for session in self.sessions.values_mut() {
            let listed = |&(source, _): &(Source, bool)| matches!(source, Source::Reading(_) | Source::SelectedText);
            if session.searched && session.shown.iter().any(listed) {
                session.update = session.update.max(Update::Late);
            }
        }
    }

    /// Whether the user refused the Extension called `name` the Selected text.
    pub(super) fn refused(&self, name: &str) -> bool {
        self.selected_settings.refused.iter().any(|refused| refused == name)
    }

    /// The running Extensions' Contributed actions on `text`, but for those
    /// the user refused the Selected text, by Extension name.
    fn offered_on_plain_row(&self) -> Vec<(String, Action)> {
        (self.contributed.get("text").into_iter().flatten())
            .map(|(ext, action)| (self.extensions[ext.0].name(), action))
            .filter(|(name, _)| !self.refused(name))
            .map(|(name, action)| (name.to_owned(), action.clone()))
            .collect()
    }

    /// Offers on the plain row, if there is one, the Contributed actions on
    /// `text` of the Extensions running, for when they change.
    pub(super) fn offer_on_plain_row(&mut self) {
        if self.plain.is_some() {
            let offered = self.offered_on_plain_row();
            if let Some(plain) = &mut self.plain {
                plain.offer(offered);
            }
        }
    }

    /// The plain row's Contributed actions, as its row lists them. A shortcut
    /// an earlier Extension's Action took is dropped.
    pub(super) fn plain_row_contributed(&self) -> Vec<OfferedAction> {
        let mut taken: Vec<String> = Vec::new();
        let mut contributed = Vec::new();
        for (extension, mut action) in self.offered_on_plain_row() {
            if let Some(shortcut) = action.shortcut.take()
                && !taken.contains(&shortcut)
            {
                taken.push(shortcut.clone());
                action.shortcut = Some(shortcut);
            }
            contributed.push(OfferedAction { extension, action });
        }
        contributed
    }

    /// The menu `id` became visible at `now`.
    pub(super) fn menu_shown(&mut self, id: FrontEndId, now: Instant) {
        if let Some(session) = self.sessions.get_mut(&id) {
            session.shown_at.get_or_insert(now);
        }
    }

    /// The Front end `id` hid its menu or closed it: what was highlighted
    /// while it showed was highlighted in it, and, if it is the menu the
    /// Selected text was read for, the open is over, shown or not. While the
    /// open still waits for the text or its Readings, the menu hasn't been
    /// asked to open yet: a `Hidden` or `Closed` then is of the showing
    /// before, and ends nothing.
    pub(super) fn menu_hidden(&mut self, id: FrontEndId) {
        self.note_hidden(id);
        if self.selected_menu == Some(id) && !self.awaits_selected_text() {
            self.selected_open_over();
        }
    }

    /// The Front end `id` went away: as [`menu_hidden`](Self::menu_hidden),
    /// but a menu that is gone ends its open even while it waits, since
    /// it will never show it. A Front end that asks for a menu, as `kotodama`
    /// hanging up once it is answered, ends no open.
    pub(super) fn menu_gone(&mut self, id: FrontEndId) {
        self.note_hidden(id);
        if self.selected_menu == Some(id) {
            self.selected_open_over();
        }
    }

    /// What was highlighted while the menu `id` showed was highlighted in it.
    fn note_hidden(&mut self, id: FrontEndId) {
        if let Some(shown) = self.sessions.get_mut(&id).and_then(|session| session.shown_at.take()) {
            self.selected.hidden(shown);
        }
    }

    /// The open the Selected text was read for is over, so the text, a read
    /// still under way, and its rows go: called when its menu hides or goes
    /// away, and when the menu is asked again, so text read for a menu that
    /// never shows doesn't wait for a later open.
    pub(super) fn selected_open_over(&mut self) {
        if self.selected.over() {
            self.selected_menu = None;
            self.forget_selected_rows();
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
