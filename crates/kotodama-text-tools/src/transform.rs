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

use std::ops::ControlFlow;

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

/// Each word with its first letter in titlecase and the rest lowercase.
/// Words are Unicode's, so `don't` is one word, and an accent that combines
/// with a letter stays on it.
pub fn title(text: &str) -> String {
    let mut titled = String::with_capacity(text.len());
    let _ = write_title(text, &mut |piece| {
        titled.push_str(piece);
        ControlFlow::Continue(())
    });
    titled
}

/// Writes `text` in title case to `emit`, a piece at a time, which may stop
/// it.
fn write_title(text: &str, emit: &mut impl FnMut(&str) -> ControlFlow<()>) -> ControlFlow<()> {
    let mut buffer = [0; 4];
    for word in text.split_word_bounds() {
        let mut chars = word.chars();
        let Some(first) = chars.next().filter(|first| first.is_alphabetic()) else {
            emit(word)?;
            continue;
        };
        titlecase(first, emit)?;
        if word.contains('Σ') {
            // HAZARD: lowercase the word whole and drop its first letter. A
            // capital sigma is the one letter whose lowercase depends on what
            // is around it, `ς` at the end of a word and `σ` elsewhere, and
            // the rest alone has lost the letter before it.
            let lowered = word.to_lowercase();
            let first_len: usize = first.to_lowercase().map(char::len_utf8).sum();
            emit(&lowered[first_len..])?;
        } else {
            for lower in chars.flat_map(char::to_lowercase) {
                emit(lower.encode_utf8(&mut buffer))?;
            }
        }
    }
    ControlFlow::Continue(())
}

/// Writes `letter` in titlecase, as Unicode's `UnicodeData.txt` and
/// `SpecialCasing.txt` map it. It is the uppercase for most letters, but for
/// a digraph, whose titlecase is a capital and a small letter (`ǆ` gives
/// `ǅ`), a letter whose uppercase is several letters (`ß` gives `Ss`, `ﬁ`
/// gives `Fi`), Georgian, whose capitals are for headings only, and Greek with
/// a subscript iota, which keeps it.
fn titlecase(letter: char, emit: &mut impl FnMut(&str) -> ControlFlow<()>) -> ControlFlow<()> {
    let mut buffer = [0; 4];
    let titled = match letter {
        'Ǆ' | 'ǅ' | 'ǆ' => "ǅ",
        'Ǉ' | 'ǈ' | 'ǉ' => "ǈ",
        'Ǌ' | 'ǋ' | 'ǌ' => "ǋ",
        'Ǳ' | 'ǲ' | 'ǳ' => "ǲ",
        'ŉ' => "ʼN",
        '\u{10D0}'..='\u{10FA}' | '\u{10FD}'..='\u{10FF}' => &*letter.encode_utf8(&mut buffer),
        // Each small letter with a subscript iota sits eight before its
        // titlecase, which is its own titlecase.
        '\u{1F80}'..='\u{1FAF}' => {
            let titled = char::from_u32(u32::from(letter) | 0x8).unwrap_or(letter);
            &*titled.encode_utf8(&mut buffer)
        }
        '\u{1FB3}' | '\u{1FBC}' => "\u{1FBC}",
        '\u{1FC3}' | '\u{1FCC}' => "\u{1FCC}",
        '\u{1FF3}' | '\u{1FFC}' => "\u{1FFC}",
        '\u{1FB2}' => "\u{1FBA}\u{345}",
        '\u{1FB4}' => "\u{386}\u{345}",
        '\u{1FB7}' => "\u{391}\u{342}\u{345}",
        '\u{1FC2}' => "\u{1FCA}\u{345}",
        '\u{1FC4}' => "\u{389}\u{345}",
        '\u{1FC7}' => "\u{397}\u{342}\u{345}",
        '\u{1FF2}' => "\u{1FFA}\u{345}",
        '\u{1FF4}' => "\u{38F}\u{345}",
        '\u{1FF7}' => "\u{3A9}\u{342}\u{345}",
        _ => {
            let mut upper = letter.to_uppercase();
            if let Some(capital) = upper.next() {
                emit(capital.encode_utf8(&mut buffer))?;
            }
            for lower in upper.flat_map(char::to_lowercase) {
                emit(lower.encode_utf8(&mut buffer))?;
            }
            return ControlFlow::Continue(());
        }
    };
    emit(titled)
}

/// Whether `text` is in uppercase already, so [`upper`] changes nothing.
/// Compares a character at a time, so it allocates nothing.
pub fn is_upper(text: &str) -> bool {
    text.chars().flat_map(char::to_uppercase).eq(text.chars())
}

/// Whether `text` is in lowercase already, so [`lower`] changes nothing.
/// Compares a character at a time, so it allocates nothing: a string's
/// lowercase is its characters' but for a capital sigma, which changes
/// either way.
pub fn is_lower(text: &str) -> bool {
    text.chars().flat_map(char::to_lowercase).eq(text.chars())
}

/// Whether `text` is in title case already, so [`title`] changes nothing.
/// Compares as it writes, so it allocates nothing.
pub fn is_title(text: &str) -> bool {
    let mut rest = text;
    let written = write_title(text, &mut |piece| match rest.strip_prefix(piece) {
        Some(after) => {
            rest = after;
            ControlFlow::Continue(())
        }
        None => ControlFlow::Break(()),
    });
    written.is_continue() && rest.is_empty()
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
///
/// Written into a string of its exact length, so the longest text takes one
/// allocation of its size.
pub fn sort_lines(text: &str) -> String {
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines = sorted_lines(text);
    let endings = lines.len().saturating_sub(1) + usize::from(text.ends_with('\n'));
    let len = lines.iter().map(|line| line.len()).sum::<usize>() + endings * ending.len();
    let mut sorted = String::with_capacity(len);
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            sorted.push_str(ending);
        }
        sorted.push_str(line);
    }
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
