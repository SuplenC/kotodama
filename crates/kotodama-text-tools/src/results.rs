//! The Results Text Tools offers: the Readings of a Selected text, the
//! Results for a text typed in its app, and the counts View.
//!
//! A Reading or a transform is an Item of the kind `text` whose text is what
//! its Actions work on, never more than [`MAX_INPUT`]: the JSON or colour
//! code as it was read, the decoded text, or the typed text. Its Actions
//! name the form they copy, which is worked out when one runs, so a Result
//! holds no more than its text and its title. A count is of the kind
//! [`COUNT_KIND`] and carries its number in its id, not the text it counts.
//!
//! JSON reads as its other style, pretty-printed or minified. Minified JSON
//! whose pretty form would pass [`MAX_OUTPUT`], which only JSON nested deep
//! does, has no other form within the bounds, and so no Reading.
//!
//! # Owns
//!
//! - What a text reads as ([`Found`]) and the Item that offers it.
//! - [`readings`], [`typed`], [`counts_view`], and the one-line [`preview`] a title shows.
//!
//! # Not here
//!
//! - Reading JSON, colours and encodings: `json.rs`, `colour.rs`, `decode.rs`.
//! - What an Action does: `form.rs`, `lib.rs:run`.

use kotodama_protocol::Action;
use kotodama_protocol::Fraction;
use kotodama_protocol::Item;
use kotodama_protocol::ItemKind;
use kotodama_protocol::LiveResult;
use kotodama_protocol::NamespacedKind;
use kotodama_protocol::Reading;
use kotodama_protocol::View;
use kotodama_protocol::ViewContent;

use crate::COUNT_KIND;
use crate::COUNTS_VIEW;
use crate::MAX_INPUT;
use crate::MAX_OUTPUT;
use crate::TITLE_CHARS;
use crate::colour;
use crate::colour::Notation;
use crate::decode;
use crate::form::Form;
use crate::json;
use crate::json::Style;
use crate::transform;

const ICON: &str = "accessories-text-editor";

/// How much of a text a title is worked out from: enough for
/// [`TITLE_CHARS`] characters of four bytes each, with room for the
/// indentation a pretty-printed line starts with.
const HEAD_BYTES: usize = 8 * TITLE_CHARS;

/// What a Selected text's Reading ids start with; the typed text's start
/// with `typed:` and the counts View's with `count:`, so no two of the
/// Extension's Results share an id.
const SELECTED: &str = "selected";
const TYPED: &str = "typed";
const COUNT: &str = "count";

/// A shape a text reads as, and the Result that offers it.
struct Found {
    /// The Reading's sort, or what else names it in its id.
    sort: &'static str,
    /// What its Actions work on.
    text: String,
    /// What Enter copies, and "Paste Result" pastes.
    primary: Form,
    /// One more form an Action copies.
    other: Option<Form>,
    title: String,
    subtitle: String,
    keywords: &'static [&'static str],
}

/// The Readings of a Selected text: what it reads as, each with the sort
/// the Daemon orders them by. None for a text past [`MAX_INPUT`].
pub fn readings(text: &str) -> Vec<Reading> {
    if text.len() > MAX_INPUT {
        return Vec::new();
    }
    found(text)
        .into_iter()
        .map(|found| Reading {
            sort: found.sort.to_owned(),
            item: found.item(SELECTED),
        })
        .collect()
}

/// The Results for `query`, typed in the app: what it reads as first, the
/// first of it the answer, which takes the top row; then the rows every
/// text has, each case only when it changes the text, and the counts; then
/// those only some texts have, trimmed and with its lines sorted, so the
/// rows above keep their places while the user types. None for nothing but
/// whitespace, or for a text past [`MAX_INPUT`].
pub fn typed(query: &str) -> Vec<LiveResult> {
    if query.len() > MAX_INPUT || query.trim().is_empty() {
        return Vec::new();
    }
    let mut results: Vec<LiveResult> = found(query)
        .into_iter()
        .map(|found| live(found.item(TYPED), 1.0))
        .collect();
    if let Some(first) = results.first_mut() {
        first.answer = true;
    }
    let head = cut(query, HEAD_BYTES);
    let mut rows = Vec::with_capacity(8);
    if !transform::is_upper(query) {
        rows.push(transformed(query, Form::Upper, "Uppercase", &transform::upper(head)));
    }
    if !transform::is_lower(query) {
        rows.push(transformed(query, Form::Lower, "Lowercase", &transform::lower(head)));
    }
    if !transform::is_title(query) {
        rows.push(transformed(query, Form::Title, "Title Case", &transform::title(head)));
    }
    rows.extend(count_items(query, TYPED));
    if is_worth_trimming(query) {
        let trimmed = cut(transform::trim(query), HEAD_BYTES);
        rows.push(transformed(query, Form::Trim, "Trimmed", trimmed));
    }
    if query.lines().nth(1).is_some() {
        let sorted = lines_head(&transform::sorted_lines(query));
        rows.push(transformed(query, Form::Sort, "Lines Sorted", &sorted));
    }
    let scores = (0..).map(|n| 0.9 - 0.01 * n as f32);
    results.extend(rows.into_iter().zip(scores).map(|(item, score)| live(item, score)));
    results
}

/// The row of `query` in `form`, its title `shown`.
fn transformed(query: &str, form: Form, subtitle: &str, shown: &str) -> Item {
    let found = Found {
        sort: form.name(),
        text: query.to_owned(),
        primary: form,
        other: None,
        title: preview(shown),
        subtitle: subtitle.to_owned(),
        keywords: &[],
    };
    found.item(TYPED)
}

/// Whether trimming `query` is worth a row: it has whitespace around it,
/// but for the spaces typing leaves after a word on a line of its own,
/// which would bring the row and take it away again at every word.
fn is_worth_trimming(query: &str) -> bool {
    let after = &query[query.trim_end().len()..];
    query.starts_with(char::is_whitespace)
        || after.bytes().any(|byte| byte != b' ')
        || (!after.is_empty() && query.contains('\n'))
}

/// The counts of `text` as a list View, each count an Item whose Enter
/// copies the number.
pub(crate) fn counts_view(text: &str) -> View {
    View {
        id: COUNTS_VIEW.to_owned(),
        title: "Counts".to_owned(),
        content: ViewContent::List {
            items: count_items(text, COUNT).into(),
            filters_itself: false,
        },
    }
}

/// `text` on one line, as a title shows it: whitespace around it dropped,
/// each run of whitespace one space, or ` ⏎ ` when it breaks a line, a
/// control character a space, and the whole cut at [`TITLE_CHARS`]
/// characters with `…`.
pub fn preview(text: &str) -> String {
    let mut shown = String::with_capacity(text.len().min(4 * TITLE_CHARS + 8));
    let mut count = 0;
    // Whether whitespace is waiting to be written, and whether it broke a
    // line; nothing waits before the first character.
    let mut gap: Option<bool> = None;
    for c in text.chars() {
        if c.is_whitespace() || c.is_control() {
            if count > 0 {
                let broke = matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
                gap = Some(gap.unwrap_or(false) || broke);
            }
            continue;
        }
        let separator = match gap.take() {
            Some(true) => " ⏎ ",
            Some(false) => " ",
            None => "",
        };
        let width = separator.chars().count();
        if count + width >= TITLE_CHARS {
            shown.push('…');
            return shown;
        }
        shown.push_str(separator);
        count += width;
        shown.push(c);
        count += 1;
    }
    shown
}

/// What `text` reads as: JSON, a colour code, Base64 or percent-encoding.
fn found(text: &str) -> Vec<Found> {
    [json(text), colour(text), base64(text), percent(text)]
        .into_iter()
        .flatten()
        .collect()
}

/// A JSON object or array with something to lay out, in the other style:
/// pretty-printed, or minified when it is pretty already or would be past
/// [`MAX_OUTPUT`] pretty. Written in neither style, it is offered minified
/// too, by a second Action. Minified already and past [`MAX_OUTPUT`]
/// pretty, as only JSON nested deep is, it has no form to offer, and no
/// Reading: one that only said it is JSON would be no use.
fn json(text: &str) -> Option<Found> {
    let json = json::parse(text)?;
    if !json.has_structure() {
        return None;
    }
    let (primary, other) = if json.is(Style::Pretty) {
        (Form::Minified, None)
    } else if !json.fits(Style::Pretty, MAX_OUTPUT) {
        if json.is(Style::Minified) {
            return None;
        }
        (Form::Minified, None)
    } else if json.is(Style::Minified) {
        (Form::Pretty, None)
    } else {
        (Form::Pretty, Some(Form::Minified))
    };
    let (style, subtitle) = match primary {
        Form::Pretty => (Style::Pretty, "JSON, pretty-printed"),
        _ => (Style::Minified, "JSON, minified"),
    };
    Some(Found {
        sort: "json",
        text: json.text().to_owned(),
        primary,
        other,
        title: preview(&json.head(style, HEAD_BYTES)),
        subtitle: subtitle.to_owned(),
        keywords: &["json", "pretty", "minify", "format"],
    })
}

/// A colour code, in the other two notations: hex first, or `rgb()` for a
/// hex code.
fn colour(text: &str) -> Option<Found> {
    let (colour, notation) = colour::parse(text)?;
    let (primary, other) = match notation {
        Notation::Hex => (Form::Rgb, Form::Hsl),
        Notation::Rgb => (Form::Hex, Form::Hsl),
        Notation::Hsl => (Form::Hex, Form::Rgb),
    };
    let written = |form| match form {
        Form::Hex => colour.format(Notation::Hex),
        Form::Rgb => colour.format(Notation::Rgb),
        _ => colour.format(Notation::Hsl),
    };
    Some(Found {
        sort: "colour",
        text: text.trim().to_owned(),
        primary,
        other: Some(other),
        title: written(primary),
        subtitle: format!("Colour · {}", written(other)),
        keywords: &["colour", "color", "hex", "rgb", "hsl"],
    })
}

fn base64(text: &str) -> Option<Found> {
    let decoded = decode::base64(text)?;
    Some(Found {
        sort: "base64",
        title: preview(cut(&decoded, HEAD_BYTES)),
        text: decoded,
        primary: Form::Text,
        other: None,
        subtitle: "Decoded from Base64".to_owned(),
        keywords: &["base64", "decode"],
    })
}

fn percent(text: &str) -> Option<Found> {
    let decoded = decode::percent(text)?;
    Some(Found {
        sort: "percent",
        title: preview(cut(&decoded, HEAD_BYTES)),
        text: decoded,
        primary: Form::Text,
        other: None,
        subtitle: "Decoded from percent-encoding".to_owned(),
        keywords: &["url", "percent", "decode", "unescape"],
    })
}

impl Found {
    /// The Item that offers it, of the kind `text`, its id its sort after
    /// `prefix`: "Copy Result", "Paste Result", and the other form's copy.
    fn item(self, prefix: &str) -> Item {
        let mut actions = vec![
            Action::new(self.primary.copy_id(), "Copy Result"),
            Action::new(self.primary.paste_id(), "Paste Result"),
        ];
        actions.extend(self.other.map(|other| Action::new(other.copy_id(), other.copy_title())));
        Item {
            id: format!("{prefix}:{}", self.sort),
            kind: ItemKind::Text { text: self.text },
            identity: None,
            title: self.title,
            subtitle: Some(self.subtitle),
            icon: Some(ICON.to_owned()),
            names: Vec::new(),
            keywords: self.keywords.iter().map(|&keyword| keyword.to_owned()).collect(),
            hidden: false,
            app_only: false,
            weak_keywords: Vec::new(),
            yields: false,
            actions,
        }
    }
}

/// The counts of `text` as Items of the kind [`COUNT_KIND`]: characters,
/// words and lines, each copying its number. An id is `prefix`, what is
/// counted and the number, as `count:words:3`.
fn count_items(text: &str, prefix: &str) -> [Item; 3] {
    let counts = transform::count(text);
    let kind = NamespacedKind::new(COUNT_KIND).expect("`text-tools.count` is a valid kind");
    let item = |counted: usize, one: &str, many: &str| Item {
        id: format!("{prefix}:{many}:{counted}"),
        kind: ItemKind::Namespaced(kind.clone()),
        identity: None,
        title: format!("{counted} {}", if counted == 1 { one } else { many }),
        subtitle: Some("Count".to_owned()),
        icon: Some(ICON.to_owned()),
        names: Vec::new(),
        keywords: Vec::new(),
        hidden: false,
        app_only: false,
        weak_keywords: Vec::new(),
        yields: false,
        actions: vec![
            Action::new(Form::Text.copy_id(), "Copy Result"),
            Action::new(Form::Text.paste_id(), "Paste Result"),
        ],
    };
    [
        item(counts.characters, "character", "characters"),
        item(counts.words, "word", "words"),
        item(counts.lines, "line", "lines"),
    ]
}

fn live(item: Item, score: f32) -> LiveResult {
    LiveResult {
        item,
        score: Fraction::new(score).expect("a score from 0 to 1"),
        answer: false,
    }
}

/// The first lines of `lines`, joined, up to about [`HEAD_BYTES`].
fn lines_head(lines: &[&str]) -> String {
    let mut head = String::new();
    for line in lines {
        if head.len() >= HEAD_BYTES {
            break;
        }
        head.push_str(cut(line, HEAD_BYTES));
        head.push('\n');
    }
    head
}

/// The start of `text`, at most `bytes` bytes, cut on a character.
fn cut(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
