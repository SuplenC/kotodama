//! The transforms and counts of any text: its case, trimmed, its lines
//! sorted, and how many characters, words and lines it has.
//!
//! # Owns
//!
//! Each transform and [`Counts`], over the whole text, in one pass or a sort.
//!
//! # Not here
//!
//! - Which transforms a Result offers, and their Actions: `results.rs` and `form.rs`.

use unicode_segmentation::UnicodeSegmentation;

/// How long a text is, as a reader counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    /// Grapheme clusters: a letter with its combining accents is one, as is
    /// an emoji joined from several, and a CR LF line break.
    pub characters: usize,
    /// Unicode words, which leave punctuation and symbols out.
    pub words: usize,
    /// Lines, the last one counted only when something is on it.
    pub lines: usize,
}

pub fn upper(text: &str) -> String {
    text.to_uppercase()
}

pub fn lower(text: &str) -> String {
    text.to_lowercase()
}

/// Each word with its first letter uppercase and the rest lowercase. Words
/// are Unicode's, so `don't` is one word, and an accent that combines with a
/// letter stays on it.
pub fn title(text: &str) -> String {
    let mut titled = String::with_capacity(text.len());
    for segment in text.split_word_bounds() {
        let mut chars = segment.chars();
        match chars.next() {
            Some(first) if first.is_alphabetic() => {
                titled.extend(first.to_uppercase());
                for rest in chars {
                    titled.extend(rest.to_lowercase());
                }
            }
            _ => titled.push_str(segment),
        }
    }
    titled
}

pub fn trim(text: &str) -> &str {
    text.trim()
}

/// The lines, in the order a reader looks them up: without regard to case,
/// and those equal but for their case by their code points, so the order is
/// the same whatever order they came in.
pub fn sorted_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.lines().collect();
    lines.sort_by(|a, b| folded(a).cmp(folded(b)).then_with(|| a.cmp(b)));
    lines
}

/// The text with its lines sorted as [`sorted_lines`], each ending as the
/// text's lines end, CR LF or LF, and the last one with a line break only
/// when the text's last line has one.
pub fn sort_lines(text: &str) -> String {
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut sorted = sorted_lines(text).join(ending);
    if text.ends_with('\n') {
        sorted.push_str(ending);
    }
    sorted
}

pub fn count(text: &str) -> Counts {
    Counts {
        characters: text.graphemes(true).count(),
        words: text.unicode_words().count(),
        lines: text.lines().count(),
    }
}

/// `line` in lowercase, compared a character at a time, so sorting
/// allocates nothing per line.
fn folded(line: &str) -> impl Iterator<Item = char> + '_ {
    line.chars().flat_map(char::to_lowercase)
}

#[cfg(test)]
mod tests;
