//! The Selected text, the primary selection read as the menu opens, as far
//! as the Daemon holds it: when it last changed, whether a plain open reads
//! it, and the text read for this open, which nothing keeps once the menu
//! hides.
//!
//! The desktop thread notes each change by its time alone, in [`Changes`],
//! and reads the text only when asked. A plain open (`toggle` that opens,
//! `open` with nothing asked) loads that time: no change, one older than
//! `fresh_seconds` where that is set, a change the menu made itself, or one
//! whose source took a read and ran out of time ends it there. Otherwise
//! [`SelectedText::read`] has the desktop read the text, and the open waits
//! for it at most [`WAIT`]. A change is read on every plain open that finds
//! it, until the next one, whatever ran on its rows.
//!
//! ```text
//!   plain open ──fresh──▶ Reading ──text──▶ Held ──open over──▶ none
//!                            │
//!                            └──deadline──▶ none (the open goes on)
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
//! [`SelectedText::text`].
//!
//! ```toml
//! [selected_text]
//! enabled = true                       # the one switch
//! # fresh_seconds = 30                 # offered only this long after a change; unset, however long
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
    /// How long after a change the text is offered; `None`, the default,
    /// however long ago it changed.
    pub fresh: Option<Duration>,
    /// The Extensions that never get it, by name, as the config lists them.
    pub refused: Vec<String>,
    /// What Enter runs on the plain row.
    pub primary_action: ActionRef,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            fresh: None,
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
                    Value::Integer(secs) if *secs >= 1 => {
                        settings.fresh = Some(Duration::from_secs(secs.unsigned_abs()));
                        Ok(())
                    }
                    _ => Err(
                        "should be a whole number of seconds from 1; leave it out to offer the text however \
                              long ago it was highlighted",
                    ),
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
/// change just after a menu showed is never taken for one before it, with
/// [`AGE_UNKNOWN`] set for a selection found standing as the desktop began
/// to follow it; 0 for nothing usable. One atomic, so the desktop thread
/// never wakes the Daemon for a change, and an open learns of one with a
/// single load.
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
        self.at.store(self.nanos(at), Ordering::Relaxed);
    }

    /// The desktop began to follow the primary selection at `at`, and found
    /// something that may be text standing, with nothing noted before: it
    /// changed at some time before `at`, nobody knows when. It is noted at
    /// `at`, so it is the menus' own when a menu showed before then, and
    /// marked of unknown age.
    pub fn note_standing(&self, at: Instant) {
        self.at.store(self.nanos(at) | AGE_UNKNOWN, Ordering::Relaxed);
    }

    /// The primary selection holds nothing that can be Selected text.
    pub fn forget(&self) {
        self.at.store(0, Ordering::Relaxed);
    }

    /// When it last changed into something that may be text.
    #[must_use]
    pub fn last(&self) -> Option<Instant> {
        self.noted().map(|(at, _)| at)
    }

    /// When it last changed into something that may be text, and whether
    /// that is only when it was found standing, its age unknown.
    #[must_use]
    pub fn noted(&self) -> Option<(Instant, bool)> {
        match self.at.load(Ordering::Relaxed) {
            0 => None,
            noted => Some((
                self.epoch + Duration::from_nanos(noted & !AGE_UNKNOWN),
                noted & AGE_UNKNOWN != 0,
            )),
        }
    }

    /// `at` as noted: never 0, which stands for nothing, so a change at the
    /// very start is noted a nanosecond late, and never reaching
    /// [`AGE_UNKNOWN`], 292 years on.
    fn nanos(&self, at: Instant) -> u64 {
        let ns = u64::try_from(at.saturating_duration_since(self.epoch).as_nanos()).unwrap_or(u64::MAX);
        ns.clamp(1, AGE_UNKNOWN - 1)
    }
}

/// The bit of [`Changes`] set for a selection found standing.
const AGE_UNKNOWN: u64 = 1 << 63;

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
    /// The desktop reads the text, and the open waits for it until
    /// `deadline`.
    Reading {
        id: u64,
        deadline: Instant,
    },
    /// Read, for this open.
    Held {
        text: Text,
    },
}

/// Whether a plain open reads the Selected text, the read under way, and
/// the text of this open.
#[derive(Debug)]
pub struct SelectedText {
    changes: Arc<Changes>,
    /// The latest change that is never offered: one highlighted in one of
    /// the menus, which is the menus' own, or one whose source took the
    /// read and ran out of time, so that a source that never answers holds
    /// back one open, not every one. A change at or before it is never
    /// offered.
    never_offered: Option<Instant>,
    /// The latest read asked, by its id, and the change it reads: kept past
    /// its open, as the desktop says whether the source was too slow even
    /// after the open stopped waiting.
    asked: Option<(u64, Instant)>,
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
            never_offered: None,
            asked: None,
            open: Open::None,
            next_id: 1,
        }
    }

    /// Where the desktop notes the changes.
    #[must_use]
    pub fn changes(&self) -> &Arc<Changes> {
        &self.changes
    }

    /// The change a plain open at `now` reads, if any: noted within `fresh`
    /// (with `None`, however long ago, a selection of unknown age included),
    /// never offered for another reason, and not noted since one of the
    /// menus showing at `now` was shown (`showing`, when each was). A
    /// selection of unknown age is never shown to be within `fresh`.
    pub fn fresh(
        &self,
        now: Instant,
        fresh: Option<Duration>,
        showing: impl IntoIterator<Item = Instant>,
    ) -> Option<Instant> {
        let (change, age_unknown) = self.changes.noted()?;
        let stale = fresh.is_some_and(|fresh| age_unknown || now.saturating_duration_since(change) > fresh);
        if stale || self.never_offered.is_some_and(|never| change <= never) {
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
        self.asked = Some((id, change));
        self.open = Open::Reading { id, deadline };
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
    /// or `None` when there was none, and whether the source took the read
    /// and ran out of time (`too_slow`), which makes that change never
    /// offered, even once its open is over. Returns whether it ended the
    /// read the open waits for. An answer to another read is dropped; one at
    /// or past the deadline ends the read without its text, as the deadline
    /// would have had the Daemon woken for it first.
    pub fn arrived(&mut self, id: u64, text: Option<Text>, too_slow: bool, now: Instant) -> bool {
        if too_slow
            && let Some((asked, change)) = self.asked
            && asked == id
        {
            self.never_offer(change);
        }
        let Open::Reading { id: awaited, deadline } = self.open else {
            return false;
        };
        if id != awaited {
            return false;
        }
        self.open = match text {
            Some(text) if now < deadline => Open::Held { text },
            _ => Open::None,
        };
        true
    }

    /// Gives up a read whose deadline is past at `now`, and the open goes
    /// on without the text. Its change stays on offer: the desktop thread
    /// may not have started the read, busy typing or pasting, and says so
    /// when the source itself was too slow. Returns whether it did.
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
            self.never_offer(change);
        }
    }

    fn never_offer(&mut self, change: Instant) {
        self.never_offered = Some(self.never_offered.map_or(change, |never| never.max(change)));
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
            Open::Held { text } => Some(text.as_str()),
            _ => None,
        }
    }

    /// The switch is off: nothing is read, held or noted.
    pub fn off(&mut self) {
        self.open = Open::None;
        self.asked = None;
        self.changes.forget();
    }
}

#[cfg(test)]
mod tests;
