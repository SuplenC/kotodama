//! The forms an Action copies a text in, and the Action ids that name them.
//!
//! A Result's own Actions are `copy` and `paste` for the text as it is, and
//! `copy-<form>` and `paste-<form>` for another form of it, such as
//! `copy-pretty`. The Contributed actions on `text` are named by their form
//! alone, `upper`, and copy, but for `count`.
//!
//! # Owns
//!
//! [`Form`], what each form of a text is ([`Form::apply`]), and [`Run`], what an Action id asks.
//!
//! # Not here
//!
//! - Which Result offers which form: `results.rs`.

use kotodama_extension::readings::COPY;
use kotodama_extension::readings::PASTE;

use crate::MAX_OUTPUT;
use crate::RunError;
use crate::colour;
use crate::colour::Notation;
use crate::json;
use crate::json::Style;
use crate::transform;

/// A form of a text an Action copies or pastes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// The text as it is.
    Text,
    Upper,
    Lower,
    Title,
    Trim,
    /// Its lines sorted.
    Sort,
    /// Its JSON pretty-printed.
    Pretty,
    /// Its JSON minified.
    Minified,
    /// Its colour as a hex code.
    Hex,
    /// Its colour as `rgb()`.
    Rgb,
    /// Its colour as `hsl()`.
    Hsl,
}

/// What an Action id asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    Copy(Form),
    Paste(Form),
    /// Show the counts of the text.
    Count,
}

/// The id of the Contributed action that counts.
const COUNT: &str = "count";

impl Form {
    const ALL: [Form; 11] = [
        Form::Text,
        Form::Upper,
        Form::Lower,
        Form::Title,
        Form::Trim,
        Form::Sort,
        Form::Pretty,
        Form::Minified,
        Form::Hex,
        Form::Rgb,
        Form::Hsl,
    ];

    /// What the form is called in the ids: the Contributed action's id for
    /// a transform.
    pub fn name(self) -> &'static str {
        match self {
            Form::Text => "text",
            Form::Upper => "upper",
            Form::Lower => "lower",
            Form::Title => "title",
            Form::Trim => "trim",
            Form::Sort => "sort",
            Form::Pretty => "pretty",
            Form::Minified => "minified",
            Form::Hex => "hex",
            Form::Rgb => "rgb",
            Form::Hsl => "hsl",
        }
    }

    pub fn copy_id(self) -> &'static str {
        match self {
            Form::Text => COPY,
            Form::Upper => "copy-upper",
            Form::Lower => "copy-lower",
            Form::Title => "copy-title",
            Form::Trim => "copy-trim",
            Form::Sort => "copy-sort",
            Form::Pretty => "copy-pretty",
            Form::Minified => "copy-minified",
            Form::Hex => "copy-hex",
            Form::Rgb => "copy-rgb",
            Form::Hsl => "copy-hsl",
        }
    }

    pub fn paste_id(self) -> &'static str {
        match self {
            Form::Text => PASTE,
            Form::Upper => "paste-upper",
            Form::Lower => "paste-lower",
            Form::Title => "paste-title",
            Form::Trim => "paste-trim",
            Form::Sort => "paste-sort",
            Form::Pretty => "paste-pretty",
            Form::Minified => "paste-minified",
            Form::Hex => "paste-hex",
            Form::Rgb => "paste-rgb",
            Form::Hsl => "paste-hsl",
        }
    }

    /// The title of an Action that copies the form, beside a Result's own
    /// "Copy Result".
    pub fn copy_title(self) -> &'static str {
        match self {
            Form::Text => "Copy",
            Form::Upper => "Copy in Uppercase",
            Form::Lower => "Copy in Lowercase",
            Form::Title => "Copy in Title Case",
            Form::Trim => "Copy Trimmed",
            Form::Sort => "Copy with Lines Sorted",
            Form::Pretty => "Copy Pretty-Printed",
            Form::Minified => "Copy Minified",
            Form::Hex => "Copy as Hex",
            Form::Rgb => "Copy as RGB",
            Form::Hsl => "Copy as HSL",
        }
    }

    /// `text` in this form.
    ///
    /// # Errors
    ///
    /// [`RunError::NotJson`] or [`RunError::NotColour`] when `text` isn't
    /// what the form reads, and [`RunError::TooLong`] for pretty-printed JSON
    /// past [`MAX_OUTPUT`].
    pub fn apply(self, text: &str) -> Result<String, RunError> {
        let json = |style| {
            let json = json::parse(text).ok_or(RunError::NotJson)?;
            json.format(style, MAX_OUTPUT).ok_or(RunError::TooLong)
        };
        let colour = |notation| {
            let (colour, _) = colour::parse(text).ok_or(RunError::NotColour)?;
            Ok(colour.format(notation))
        };
        match self {
            Form::Text => Ok(text.to_owned()),
            Form::Upper => Ok(transform::upper(text)),
            Form::Lower => Ok(transform::lower(text)),
            Form::Title => Ok(transform::title(text)),
            Form::Trim => Ok(transform::trim(text).to_owned()),
            Form::Sort => Ok(transform::sort_lines(text)),
            Form::Pretty => json(Style::Pretty),
            Form::Minified => json(Style::Minified),
            Form::Hex => colour(Notation::Hex),
            Form::Rgb => colour(Notation::Rgb),
            Form::Hsl => colour(Notation::Hsl),
        }
    }
}

impl Run {
    /// What the Action `id` asks, or `None` for an id no Action has.
    pub fn parse(id: &str) -> Option<Self> {
        if id == COUNT {
            return Some(Run::Count);
        }
        Form::ALL.into_iter().find_map(|form| {
            let contributed = matches!(form, Form::Upper | Form::Lower | Form::Title | Form::Trim | Form::Sort);
            if id == form.copy_id() || (contributed && id == form.name()) {
                Some(Run::Copy(form))
            } else if id == form.paste_id() {
                Some(Run::Paste(form))
            } else {
                None
            }
        })
    }
}
