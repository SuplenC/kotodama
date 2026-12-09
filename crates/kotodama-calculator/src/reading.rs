//! What the calculator reads in the Selected text: an expression, a list of
//! numbers, or a unix timestamp, each one [`Reading`].
//!
//! # Owns
//!
//! - Which of the three a text is, and the Reading it gives: its title, subtitle, sort and what its
//!   Actions copy.
//! - The tighter time budget an expression is evaluated within here.
//! - The Reading as a protocol Reading, with its own kind and an id that holds none of the text.
//!
//! # Not here
//!
//! - Adding up a list: `reading/numbers.rs`.
//! - Evaluating an expression: `math.rs` and `dates.rs`, as for a typed query.
//! - Answering the Selected text and keeping what the Actions copy: `main.rs`, on
//!   `kotodama_extension::readings`.
//! - Which text the Daemon sends: the Manifest's `[selected_text]` patterns.

mod numbers;

use std::fmt;
use std::fmt::Write;
use std::time::Duration;

use jiff::Timestamp;
use jiff::Zoned;
use kotodama_extension::readings;
use kotodama_protocol::Action;
use kotodama_protocol::Item;
use kotodama_protocol::ItemKind;
use kotodama_protocol::NamespacedKind;

use crate::dates;
use crate::dates::NamedDate;
use crate::locale::DecimalSeparator;
use crate::math;
use crate::math::Math;

/// The kind of every Reading, apart from the typed answer's, so an Action
/// on one is told from an Action on the other.
pub const READING_KIND: &str = "calculator.reading";

/// The sort of a Reading of arithmetic, units, currency or a list.
const MATHS: &str = "maths";
/// The sort of a Reading of date arithmetic or a time in another zone.
const DATE: &str = "date";
/// The sort of a Reading of a unix timestamp.
const TIMESTAMP: &str = "timestamp";

/// How long fend may evaluate an expression of the Selected text. The menu
/// waits 30 ms for the text to be read and for every Extension's Readings;
/// reading the text may take much of that, so fend gets a third.
const BUDGET: Duration = Duration::from_millis(10);

/// The longest expression evaluated, in bytes. Longer text is no one's
/// expression, and fend should not parse 64 kB of it.
const MAX_EXPRESSION: usize = 1000;

/// The plausible range of a unix timestamp in seconds: from 9 September 2001,
/// the first with ten digits, to the end of 2099.
const TIMESTAMPS: std::ops::Range<i64> = 1_000_000_000..4_102_444_800;

/// What the Selected text reads as.
#[derive(Debug)]
pub enum Recognised {
    /// The text reads as this.
    Reading(Reading),
    /// The text converts currency, and no exchange rates are loaded yet.
    NeedsRates,
    /// The calculator reads nothing in the text.
    Nothing,
}

/// One Reading of the Selected text.
///
/// Its `Debug` prints the sort alone: everything else is the text or worked
/// out from it.
pub struct Reading {
    /// One of the protocol's `READING_SORTS`.
    pub sort: &'static str,
    /// The result, as it is shown.
    pub title: String,
    /// What the result was read from, or a list's count, average, min and max.
    pub subtitle: String,
    /// What Enter copies and Paste Result pastes: the result, without
    /// thousands separators.
    pub result: String,
    /// The Actions past Copy Result and Paste Result, each copying one more
    /// number.
    pub more: Vec<More>,
}

/// An Action of a Reading that copies another of its numbers.
///
/// Its `Debug` prints the Action alone: the number is worked out from the
/// Selected text.
pub struct More {
    pub action: &'static str,
    pub title: &'static str,
    pub value: String,
}

impl fmt::Debug for Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reading")
            .field("sort", &self.sort)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for More {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("More")
            .field("action", &self.action)
            .finish_non_exhaustive()
    }
}

impl Reading {
    /// The id of this Reading in the opening `opening`: its sort and the
    /// opening, never the text.
    #[must_use]
    pub fn id(&self, opening: u64) -> String {
        format!("{}-{opening}", self.sort)
    }

    /// The Reading as it is sent for the opening `opening`.
    #[must_use]
    pub fn to_protocol(&self, opening: u64) -> kotodama_protocol::Reading {
        let mut actions = readings::result_actions();
        actions.extend(self.more.iter().map(|more| Action::new(more.action, more.title)));
        let keywords: &[&str] = match self.sort {
            DATE => &["date", "time"],
            TIMESTAMP => &["timestamp", "date", "time"],
            _ if self.more.is_empty() => &["calculate", "result"],
            _ => &["sum", "total", "count", "average", "min", "max"],
        };
        kotodama_protocol::Reading {
            item: Item {
                id: self.id(opening),
                kind: ItemKind::Namespaced(reading_kind()),
                identity: None,
                title: self.title.clone(),
                subtitle: Some(self.subtitle.clone()),
                icon: Some("accessories-calculator".into()),
                names: Vec::new(),
                keywords: keywords.iter().map(|&keyword| keyword.to_owned()).collect(),
                hidden: false,
                app_only: false,
                weak_keywords: Vec::new(),
                yields: false,
                actions,
            },
            sort: self.sort.to_owned(),
        }
    }
}

fn reading_kind() -> NamespacedKind {
    NamespacedKind::new(READING_KIND).expect("`calculator.reading` is a valid kind")
}

/// What `text` reads as, as of `now`: a timestamp, a list of numbers, or an
/// expression, tried in that order, the cheapest first.
pub fn read(text: &str, now: &Zoned, math: &mut Math, named: &[NamedDate]) -> Recognised {
    let separator = math.separator();
    if let Some(reading) = timestamp(text.trim(), now) {
        return Recognised::Reading(reading);
    }
    if let Some(list) = numbers::read(text, separator) {
        return Recognised::Reading(list_reading(text, &list, separator));
    }
    expression(text, now, math, named)
}

/// A list's Reading: the sum, and under it the count, average, min and max,
/// or the sum written out when the list is one.
fn list_reading(text: &str, list: &numbers::List, separator: DecimalSeparator) -> Reading {
    let average = list.average(separator);
    let shown_average = group(&average, separator, list.thousands);
    let subtitle = if list.written_as_sum {
        numbers::written_as_sum(text, separator)
    } else {
        format!(
            "{} numbers · average {shown_average} · min {} · max {}",
            list.count,
            list.min.write(separator, list.thousands),
            list.max.write(separator, list.thousands),
        )
    };
    Reading {
        sort: MATHS,
        title: list.sum.write(separator, list.thousands),
        subtitle,
        result: list.sum.write(separator, None),
        more: vec![
            More {
                action: "copy-count",
                title: "Copy Count",
                value: list.count.to_string(),
            },
            More {
                action: "copy-average",
                title: "Copy Average",
                value: average,
            },
            More {
                action: "copy-min",
                title: "Copy Minimum",
                value: list.min.write(separator, None),
            },
            More {
                action: "copy-max",
                title: "Copy Maximum",
                value: list.max.write(separator, None),
            },
        ],
    }
}

/// An expression's Reading, evaluated as a typed query is, within
/// [`BUDGET`]: a date first, then math, which must do something to a number.
fn expression(text: &str, now: &Zoned, math: &mut Math, named: &[NamedDate]) -> Recognised {
    let trimmed = text.trim();
    if trimmed.len() > MAX_EXPRESSION || joined_numbers(trimmed) {
        return Recognised::Nothing;
    }
    let collapsed = collapse(trimmed);
    let (sort, value) = if let Some(value) = dates::evaluate(&collapsed, now, named) {
        (DATE, value)
    } else {
        match math.evaluate_within(&collapsed, false, BUDGET) {
            math::Outcome::Value(value) => (MATHS, value),
            math::Outcome::NeedsRates => return Recognised::NeedsRates,
            math::Outcome::Nothing => return Recognised::Nothing,
        }
    };
    let separator = math.separator();
    let thousands = (sort == MATHS && has_thousands(&collapsed, separator)).then(|| char::from(separator.thousands()));
    Recognised::Reading(Reading {
        sort,
        title: group(&value, separator, thousands),
        subtitle: minus_signs(&collapsed),
        result: value,
        more: Vec::new(),
    })
}

/// Whether `text` is numbers joined by `-`, or by the same `/` or `.` twice
/// or more, with nothing else: a date (`2026-12-09`, `12/09/2026`), a postal
/// code (`00-950`), a phone number, a version or an address, which fend
/// would read as arithmetic. One `/` or `.` is a division or a decimal.
fn joined_numbers(text: &str) -> bool {
    let Some(joint) = text.chars().find(|c| !c.is_ascii_digit()) else {
        return false;
    };
    let parts = text.split(joint);
    let fewest = match joint {
        '-' | '−' => 1,
        '/' | '.' => 2,
        _ => return false,
    };
    text.matches(joint).count() >= fewest
        && parts
            .into_iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether `text` groups a number in thousands, with a thousands separator
/// between digits.
fn has_thousands(text: &str, separator: DecimalSeparator) -> bool {
    text.as_bytes()
        .windows(3)
        .any(|w| w[1] == separator.thousands() && w[0].is_ascii_digit() && w[2].is_ascii_digit())
}

/// `value` with its whole part grouped in thousands with `thousands`, if
/// there is one and it is a plain number; anything else, such as `3.1 mi`,
/// as it is.
fn group(value: &str, separator: DecimalSeparator, thousands: Option<char>) -> String {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let (whole, decimals) = match unsigned.split_once(char::from(separator.decimal())) {
        Some((whole, decimals)) => (whole, Some(decimals)),
        None => (unsigned, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let Some(thousands) = thousands else {
        return value.to_owned();
    };
    if !digits(whole) || !decimals.is_none_or(digits) {
        return value.to_owned();
    }
    let mut written = String::with_capacity(value.len() + whole.len());
    if unsigned.len() < value.len() {
        written.push('-');
    }
    numbers::push_grouped(&mut written, whole, thousands);
    if let Some(decimals) = decimals {
        written.push(char::from(separator.decimal()));
        written.push_str(decimals);
    }
    written
}

/// `text` with each run of whitespace one space, and each minus sign, `−`,
/// which fend does not read, a `-`.
fn collapse(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.extend(word.chars().map(|c| if c == '−' { '-' } else { c }));
    }
    collapsed
}

/// `text` with each `-` that is a minus written as the minus sign, `−`, as a
/// list written out as a sum is: every one but those joining two letters or
/// digits, as in `2026-12-25` or `1e-3`.
fn minus_signs(text: &str) -> String {
    let mut written = String::with_capacity(text.len() + 8);
    let mut before = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let joins = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if c == '-' && !(joins(before) && joins(chars.peek().copied())) {
            written.push('−');
        } else {
            written.push(c);
        }
        before = Some(c);
    }
    written
}

/// A unix timestamp's Reading: ten digits for seconds or thirteen for
/// milliseconds, in [`TIMESTAMPS`], as the date and time in `now`'s zone.
fn timestamp(text: &str, now: &Zoned) -> Option<Reading> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number: i64 = text.parse().ok()?;
    let (seconds, milliseconds, unit) = match text.len() {
        10 => (number, 0, "seconds"),
        13 => (number / 1000, number % 1000, "milliseconds"),
        _ => return None,
    };
    if !TIMESTAMPS.contains(&seconds) {
        return None;
    }
    let instant = Timestamp::from_second(seconds).ok()?;
    let there = instant.to_zoned(now.time_zone().clone());
    let mut shown = there.strftime("%H:%M:%S").to_string();
    if milliseconds != 0 {
        let _ = write!(shown, ".{milliseconds:03}");
    }
    let _ = write!(shown, "{}", there.strftime(" %Z, %A %-d %B %Y"));
    Some(Reading {
        sort: TIMESTAMP,
        title: shown.clone(),
        subtitle: format!("{text} · unix time in {unit}"),
        result: shown,
        more: Vec::new(),
    })
}
