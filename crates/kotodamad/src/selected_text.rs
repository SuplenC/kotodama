//! The Selected text, the primary selection read as the menu opens, as far
//! as the Daemon holds it: when it last changed, whether a plain open reads
//! it, and the text read for this open, which nothing keeps once the menu
//! hides.
//!
//! The desktop thread notes each change by its time alone, in [`Changes`],
//! and reads the text only when asked. A plain open (`toggle` that opens,
//! `open` with nothing asked) loads that time: no change within
//! `fresh_seconds`, a change the menu made itself, or one already used ends
//! it there. Otherwise [`SelectedText::read`] has the desktop read the text,
//! and the open waits for it at most [`WAIT`].
//!
//! ```text
//!   plain open ──fresh──▶ Reading ──text──▶ Held ──open over──▶ none
//!                            │
//!                            └──deadline, no text──▶ none (the open goes on)
//! ```
//!
//! The open is over once the menu it was read for hides, closes or goes
//! away, whether or not it ever showed, or once the menu is asked to open
//! or close again: the text never outlives it, and a read under way ends
//! with it. A `Hidden` or `Closed` that comes while the open still waits is
//! of the showing before, and ends nothing; a menu that goes away while it
//! waits ends it.
//!
//! The search side reads the text of this open through
//! [`SelectedText::text`], and marks it used through
//! [`SelectedText::used`] once an Action runs on it.
//!
//! ```toml
//! [selected_text]
//! enabled = true                       # the one switch
//! fresh_seconds = 30                   # how long after a change the text is offered
//! refused = []                         # Extensions that never get it
//! primary_action = "web-search/search" # what Enter runs on the plain row
//! ```
//!
//! # Owns
//!
//! - [`Settings`]: `[selected_text]`, and [`Settings::from_config`].
//! - [`Changes`]: when the primary selection last changed, shared with the desktop thread.
//! - [`Text`]: the text read, never printed; the rules for what counts as text.
//! - [`SelectedText`]: whether a plain open reads it, the read under way, and the text of this
//!   open.
//!
//! # Not here
//!
//! - Watching and reading the primary selection: `desktop.rs`.
//! - Which opens are plain, holding the open back and the menus' visibility:
//!   `daemon/selected_text.rs`.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use kotodama_protocol::ActionRef;
use kotodama_protocol::Table;
use kotodama_protocol::Value;

use crate::problem::Report;

/// How long after a change of the primary selection its text is offered,
/// unless `[selected_text] fresh_seconds` says otherwise: time to highlight
/// something and reach for the menu's key, and short enough that what was
/// highlighted long ago doesn't come back.
pub const DEFAULT_FRESH: Duration = Duration::from_secs(30);
/// The longest `fresh_seconds`: an hour.
const MAX_FRESH_SECS: i64 = 60 * 60;
/// What Enter runs on the plain row unless `[selected_text] primary_action`
/// says otherwise: a web search for the text.
pub const DEFAULT_PRIMARY_ACTION: (&str, &str) = ("web-search", "search");
/// The most bytes of text read; a source that has more has no Selected
/// text. It is far more than anything an Extension recognises, and bounds
/// the read and every pattern run over it.
pub const MAX_BYTES: usize = 64 * 1024;
/// How long an open waits for the text after it asks: under two frames, so
/// a slow source costs the user little, and long enough for a browser to
/// hand over a highlight.
pub const WAIT: Duration = Duration::from_millis(30);

/// `[selected_text]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The one switch.
    pub enabled: bool,
    /// How long after a change the text is offered.
    pub fresh: Duration,
    /// The Extensions that never get it, by name, as the config lists them.
    pub refused: Vec<String>,
    /// What Enter runs on the plain row.
    pub primary_action: ActionRef,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            fresh: DEFAULT_FRESH,
            refused: Vec::new(),
            primary_action: ActionRef {
                extension: DEFAULT_PRIMARY_ACTION.0.to_owned(),
                id: DEFAULT_PRIMARY_ACTION.1.to_owned(),
            },
        }
    }
}

impl Settings {
    /// The config's `[selected_text]`. A setting that can't be read goes in
    /// `report`, and keeps its default.
    pub fn from_config(config: &Table, report: &mut Report) -> Self {
        let mut settings = Settings::default();
        let table = match config.get("selected_text") {
            Some(Value::Table(table)) => Some(table),
            Some(_) => {
                report.add("selected_text", "should be a table");
                None
            }
            None => None,
        };
        for (key, value) in table.into_iter().flatten() {
            let set = match key.as_str() {
                "enabled" => match value {
                    Value::Bool(on) => {
                        settings.enabled = *on;
                        Ok(())
                    }
                    _ => Err("should be true or false"),
                },
                "fresh_seconds" => match value {
                    Value::Integer(secs) if (1..=MAX_FRESH_SECS).contains(secs) => {
                        settings.fresh = Duration::from_secs(secs.unsigned_abs());
                        Ok(())
                    }
                    _ => Err("should be a number of seconds from 1 to 3600"),
                },
                "refused" => names(value)
                    .map(|refused| settings.refused = refused)
                    .ok_or("should be a list of Extensions' names"),
                "primary_action" => action(value)
                    .map(|action| settings.primary_action = action)
                    .ok_or("should name an Action as \"<extension>/<action>\""),
                _ => Err("isn't a setting"),
            };
            if let Err(err) = set {
                report.add(format!("selected_text.{key}"), err);
            }
        }
        settings
    }
}

fn names(value: &Value) -> Option<Vec<String>> {
    let Value::Array(values) = value else {
        return None;
    };
    values
        .iter()
        .map(|value| match value {
            Value::String(name) => Some(name.clone()),
            _ => None,
        })
        .collect()
}

fn action(value: &Value) -> Option<ActionRef> {
    let Value::String(text) = value else {
        return None;
    };
    let (extension, id) = text.split_once('/')?;
    (!extension.is_empty() && !id.is_empty()).then(|| ActionRef {
        extension: extension.to_owned(),
        id: id.to_owned(),
    })
}

/// When the primary selection last changed into something that may be
/// Selected text, as the desktop thread notes it and the Daemon reads it:
/// nanoseconds on the Daemon's monotonic clock, from `epoch`, exact so a
/// change just after a menu showed is never taken for one before it; 0 for
/// nothing usable. One atomic, so the desktop thread never wakes the Daemon
/// for a change, and an open learns of one with a single load.
#[derive(Debug)]
pub struct Changes {
    epoch: Instant,
    at: AtomicU64,
}

impl Changes {
    /// No change yet, on a clock that starts at `epoch`, the Daemon's start.
    #[must_use]
    pub fn new(epoch: Instant) -> Self {
        Changes {
            epoch,
            at: AtomicU64::new(0),
        }
    }

    /// The primary selection changed into something that may be text, at
    /// `at`.
    pub fn note(&self, at: Instant) {
        let ns = u64::try_from(at.saturating_duration_since(self.epoch).as_nanos()).unwrap_or(u64::MAX);
        // 0 stands for nothing: a change at the very start is noted a
        // nanosecond late.
        self.at.store(ns.max(1), Ordering::Relaxed);
    }

    /// The primary selection holds nothing that can be Selected text.
    pub fn forget(&self) {
        self.at.store(0, Ordering::Relaxed);
    }

    /// When it last changed into something that may be text.
    #[must_use]
    pub fn last(&self) -> Option<Instant> {
        match self.at.load(Ordering::Relaxed) {
            0 => None,
            ns => Some(self.epoch + Duration::from_nanos(ns)),
        }
    }
}

/// The Selected text as read: never empty or only whitespace, at most
/// [`MAX_BYTES`]. Its `Debug` prints `<redacted>`, and it has no
/// `Display`: it never reaches a log.
#[derive(Clone, PartialEq, Eq)]
pub struct Text(String);

impl Text {
    /// The text in `bytes`, as a source wrote it; `None` when that is no
    /// Selected text: over [`MAX_BYTES`], not UTF-8, empty, or only
    /// whitespace.
    #[must_use]
    pub fn read(bytes: Vec<u8>) -> Option<Text> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let text = String::from_utf8(bytes).ok()?;
        (!text.trim().is_empty()).then_some(Text(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Text").field(&format_args!("<redacted>")).finish()
    }
}

/// The Selected text of the open under way.
#[derive(Debug)]
enum Open {
    None,
    /// The desktop reads the change noted at `change`, and the open waits
    /// for it until `deadline`.
    Reading {
        id: u64,
        change: Instant,
        deadline: Instant,
    },
    /// Read, for this open.
    Held {
        text: Text,
        change: Instant,
    },
}

/// Whether a plain open reads the Selected text, the read under way, and
/// the text of this open.
#[derive(Debug)]
pub struct SelectedText {
    changes: Arc<Changes>,
    /// The latest change that is never offered: used, or highlighted in the
    /// menu. A change at or before it is spent.
    spent: Option<Instant>,
    open: Open,
    /// Names each read, so an answer to an earlier one is dropped.
    next_id: u64,
}

impl SelectedText {
    /// Nothing read, over the changes the desktop notes in `changes`.
    #[must_use]
    pub fn new(changes: Arc<Changes>) -> Self {
        SelectedText {
            changes,
            spent: None,
            open: Open::None,
            next_id: 1,
        }
    }

    /// Where the desktop notes the changes.
    #[must_use]
    pub fn changes(&self) -> &Arc<Changes> {
        &self.changes
    }

    /// The change a plain open at `now` reads, if any: noted within `fresh`,
    /// neither used nor highlighted in a menu, and not noted since one of the
    /// menus showing at `now` was shown (`showing`, when each was).
    pub fn fresh(&self, now: Instant, fresh: Duration, showing: impl IntoIterator<Item = Instant>) -> Option<Instant> {
        let change = self.changes.last()?;
        if now.saturating_duration_since(change) > fresh || self.spent.is_some_and(|spent| change <= spent) {
            return None;
        }
        showing.into_iter().all(|shown| change < shown).then_some(change)
    }

    /// Starts reading `change` at `now`, in place of any text read before:
    /// the read's id, for the desktop's answer, and when the open stops
    /// waiting for it.
    pub fn read(&mut self, change: Instant, now: Instant) -> (u64, Instant) {
        let id = self.next_id;
        self.next_id += 1;
        let deadline = now + WAIT;
        self.open = Open::Reading { id, change, deadline };
        (id, deadline)
    }

    /// Whether an open waits for the text.
    #[must_use]
    pub fn reading(&self) -> bool {
        matches!(self.open, Open::Reading { .. })
    }

    /// When the open stops waiting for the text, while it does.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.open {
            Open::Reading { deadline, .. } => Some(deadline),
            _ => None,
        }
    }

    /// The desktop's answer to the read `id`, arriving at `now`: the text,
    /// or `None` when there was none. Returns whether it ended the read the
    /// open waits for. An answer to another read is dropped; one at or past
    /// the deadline ends the read without its text, as the deadline would
    /// have had the Daemon woken for it first.
    pub fn arrived(&mut self, id: u64, text: Option<Text>, now: Instant) -> bool {
        let Open::Reading {
            id: awaited,
            change,
            deadline,
        } = self.open
        else {
            return false;
        };
        if id != awaited {
            return false;
        }
        self.open = match text {
            Some(text) if now < deadline => Open::Held { text, change },
            _ => Open::None,
        };
        true
    }

    /// Gives up a read whose deadline is past at `now`: the source was too
    /// slow, and the open goes on without the text. Returns whether it did.
    pub fn expire(&mut self, now: Instant) -> bool {
        if self.deadline().is_some_and(|deadline| deadline <= now) {
            self.open = Open::None;
            return true;
        }
        false
    }

    /// A menu hid that showed since `shown`: a change noted since was
    /// highlighted in it, and is never offered.
    pub fn hidden(&mut self, shown: Instant) {
        if let Some(change) = self.changes.last()
            && change >= shown
        {
            self.spend(change);
        }
    }

    /// The open the text was read for is over: its menu hid, closed or went
    /// away, whether or not it ever showed, or the menu was asked again.
    /// The text is dropped, and a read under way with it: its answer is
    /// for no open. Returns whether there was either.
    pub fn over(&mut self) -> bool {
        !matches!(std::mem::replace(&mut self.open, Open::None), Open::None)
    }

    /// The Selected text of this open, if one was read.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match &self.open {
            Open::Held { text, .. } => Some(text.as_str()),
            _ => None,
        }
    }

    /// An Action ran on the Selected text of this open: its change isn't
    /// offered again, though the text stays until the open is over.
    pub fn used(&mut self) {
        if let Open::Held { change, .. } = self.open {
            self.spend(change);
        }
    }

    /// The switch is off: nothing is read, held or noted.
    pub fn off(&mut self) {
        self.open = Open::None;
        self.changes.forget();
    }

    fn spend(&mut self, change: Instant) {
        self.spent = Some(self.spent.map_or(change, |spent| spent.max(change)));
    }
}

#[cfg(test)]
mod tests;
