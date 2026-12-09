//! The text tools Bundled extension's work: what it reads in a text, the
//! Results that offer it, and what each Action copies or pastes.
//!
//! A Result carries what its Actions work on, so an Action gets it back in
//! `run_action` and the Extension keeps nothing between messages. A Result
//! of the kind `text` carries the JSON, the colour code or the decoded text a
//! Reading read, or the text typed in the app; each Action names the form it
//! copies, such as `copy-pretty` or `copy-hsl`, worked out when it runs. A
//! count is of the Extension's own kind, [`COUNT_KIND`], which no other
//! Extension's Actions take for text, and carries its number in its id.
//!
//! # Owns
//!
//! - [`readings`]: the Readings of a Selected text.
//! - [`typed`]: the Results for a text typed in the app.
//! - [`run`]: what an Action, of a Result or Contributed on any text, does.
//!
//! # Not here
//!
//! - The protocol loop: `main.rs`.
//! - The transforms and counts: `transform.rs`. JSON: `json.rs`. Colours: `colour.rs`. Base64 and
//!   percent-encoding: `decode.rs`.

#![forbid(unsafe_code)]

mod colour;
mod decode;
mod form;
mod json;
mod results;
mod transform;

use kotodama_protocol::Clipboard;
use kotodama_protocol::ItemKind;
use kotodama_protocol::ItemRef;
use kotodama_protocol::Outcome;
use kotodama_protocol::View;

use crate::form::Form;
use crate::form::Run;
pub use crate::results::preview;
pub use crate::results::readings;
pub use crate::results::typed;

/// The longest text read, in bytes: the most the Daemon sends as Selected
/// text. A longer text typed in the app gets no Results, and an Action on a
/// longer text fails, so every answer stays within a few milliseconds.
pub const MAX_INPUT: usize = 64 * 1024;

/// The longest result, in bytes, of a form that can grow past its text:
/// pretty-printed JSON, whose indentation grows with its depth. Four times
/// [`MAX_INPUT`], so the pretty form of the longest minified JSON fits when
/// it is flat or two levels deep: a flat array of one-digit numbers grows two
/// and a half times, as each `0,` takes a line of its own, indented. A longer
/// one isn't offered. The case transforms grow by at most three times,
/// Unicode's longest case mapping, and every other form shrinks.
pub const MAX_OUTPUT: usize = 4 * MAX_INPUT;

/// The most characters of a result a Result's title shows.
pub const TITLE_CHARS: usize = 120;

/// The id of the View the count Action shows.
pub const COUNTS_VIEW: &str = "counts";

/// The kind of a count, in the counts View and the app: a number, which
/// carries it in its id after the last `:`.
pub const COUNT_KIND: &str = "text-tools.count";

/// What running an Action comes to.
#[derive(Debug, PartialEq)]
pub enum Ran {
    /// The Action's Outcome.
    Done(Outcome),
    /// The counts, as a list View to show, the menu kept open.
    Counts(View),
}

/// Why an Action failed. Its message is the failed Outcome's, and holds
/// nothing of the text.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    /// The Item is neither of the kind `text` nor a count.
    #[error("Text Tools works on text and its counts only")]
    NotText,
    /// The text is longer than [`MAX_INPUT`], or its result than
    /// [`MAX_OUTPUT`].
    #[error("the text is too long for Text Tools, which reads at most 64 kB")]
    TooLong,
    /// The text isn't JSON, so it can't be pretty-printed or minified.
    #[error("the text isn't JSON")]
    NotJson,
    /// The text isn't a colour code.
    #[error("the text isn't a colour code")]
    NotColour,
    /// No Action of Text Tools has this id.
    #[error("Text Tools has no Action `{0}`")]
    NoAction(String),
}

impl RunError {
    fn no_action(action: &str) -> Self {
        RunError::NoAction(action.to_owned())
    }
}

/// Runs the Action `action` on `item`: a Result's own Action, on the text
/// or the count it carries, or a Contributed action, on the text of the
/// Item it runs on.
///
/// # Errors
///
/// [`RunError`] when the Item is neither text nor a count, when the text is
/// too long or isn't of the form the Action reads, or when no Action of the
/// Item has the id.
pub fn run(action: &str, item: &ItemRef) -> Result<Ran, RunError> {
    let run = Run::parse(action).ok_or_else(|| RunError::no_action(action))?;
    let text = match &item.kind {
        ItemKind::Text { text } => text,
        ItemKind::Namespaced(kind) if kind.as_str() == COUNT_KIND => {
            let (_, number) = item.id.rsplit_once(':').ok_or(RunError::NotText)?;
            return match run {
                Run::Copy(Form::Text) => Ok(Ran::Done(Outcome::Copy(Clipboard::Text(number.to_owned())))),
                Run::Paste(Form::Text) => Ok(Ran::Done(Outcome::Paste(Clipboard::Text(number.to_owned())))),
                _ => Err(RunError::no_action(action)),
            };
        }
        _ => return Err(RunError::NotText),
    };
    if text.len() > MAX_INPUT {
        return Err(RunError::TooLong);
    }
    Ok(match run {
        Run::Copy(form) => Ran::Done(Outcome::Copy(Clipboard::Text(form.apply(text)?))),
        Run::Paste(form) => Ran::Done(Outcome::Paste(Clipboard::Text(form.apply(text)?))),
        Run::Count => Ran::Counts(results::counts_view(text)),
    })
}

#[cfg(test)]
mod tests;
