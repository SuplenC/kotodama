//! JSON objects and arrays, pretty-printed and minified.
//!
//! `serde_json` checks the text without building its values; the text is then
//! written out again a token at a time, so keys keep their order and
//! duplicates, and strings and numbers are copied byte for byte: a float
//! keeps its notation, and an integer past 64 bits its digits.
//!
//! # Owns
//!
//! [`parse`], and writing a [`Json`] out in a [`Style`], whole within a limit or its start.
//!
//! # Not here
//!
//! - The Reading and the Actions that offer it: `results.rs` and `form.rs`.

use std::ops::ControlFlow;

use serde::de::IgnoredAny;

/// How a JSON text is written out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// One token a line, but an empty object or array, indented by two
    /// spaces a level, with a space after each colon.
    Pretty,
    /// No whitespace outside strings.
    Minified,
}

/// A JSON object or array that parses, without the whitespace around it.
#[derive(Clone, Copy, Debug)]
pub struct Json<'a>(&'a str);

/// `text` as a JSON object or array, if it is one. A scalar alone, such as
/// `42`, isn't: nobody pretty-prints one. Any depth reads, as neither
/// `serde_json`'s check of it nor the writing here recurses.
pub fn parse(text: &str) -> Option<Json<'_>> {
    let text = text.trim_matches(is_json_whitespace);
    if !text.starts_with(['{', '[']) {
        return None;
    }
    serde_json::from_str::<IgnoredAny>(text).ok()?;
    Some(Json(text))
}

impl<'a> Json<'a> {
    pub fn text(self) -> &'a str {
        self.0
    }

    /// The JSON written in `style`, or `None` when that is longer than
    /// `limit` bytes.
    pub fn format(self, style: Style, limit: usize) -> Option<String> {
        let mut out = String::with_capacity(match style {
            Style::Pretty => self.0.len().min(limit),
            Style::Minified => self.0.len(),
        });
        let written = self.write(style, &mut |piece| {
            if out.len() + piece.len() > limit {
                return ControlFlow::Break(());
            }
            out.push_str(piece);
            ControlFlow::Continue(())
        });
        written.is_continue().then_some(out)
    }

    /// Whether the JSON written in `style` takes at most `limit` bytes.
    /// Counts as it writes, so it allocates nothing.
    pub fn fits(self, style: Style, limit: usize) -> bool {
        let mut len = 0;
        let written = self.write(style, &mut |piece| {
            len += piece.len();
            if len > limit {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        written.is_continue()
    }

    /// The start of the JSON written in `style`: at most `bytes` bytes, cut
    /// on a character.
    pub fn head(self, style: Style, bytes: usize) -> String {
        let mut out = String::with_capacity(bytes);
        let _ = self.write(style, &mut |piece| {
            let room = bytes - out.len();
            if piece.len() <= room {
                out.push_str(piece);
                return ControlFlow::Continue(());
            }
            out.push_str(cut(piece, room));
            ControlFlow::Break(())
        });
        out
    }

    /// Whether the JSON is written in `style` already. Compares as it
    /// writes, so it allocates nothing.
    pub fn is(self, style: Style) -> bool {
        let mut rest = self.0;
        let written = self.write(style, &mut |piece| match rest.strip_prefix(piece) {
            Some(after) => {
                rest = after;
                ControlFlow::Continue(())
            }
            None => ControlFlow::Break(()),
        });
        written.is_continue() && rest.is_empty()
    }

    /// Whether the JSON holds more than one value: a key, a second element or
    /// an object or array inside. `[1]` or `{}` have nothing to lay out.
    pub fn has_structure(self) -> bool {
        let mut inside = false;
        let mut found = false;
        let _ = self.write(Style::Minified, &mut |piece| {
            match piece {
                ":" | "," => found = true,
                "{" | "[" | "{}" | "[]" if inside => found = true,
                "{" | "[" => inside = true,
                _ => {}
            }
            if found {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        found
    }

    /// Writes the JSON in `style`, a piece at a time, to `emit`, which may
    /// stop it. Strings and numbers are copied as they are; whitespace
    /// outside strings is dropped, and the style's put in its place.
    fn write(self, style: Style, emit: &mut impl FnMut(&str) -> ControlFlow<()>) -> ControlFlow<()> {
        let text = self.0;
        let bytes = text.as_bytes();
        let mut depth = 0_usize;
        let mut at = 0;
        while at < bytes.len() {
            match bytes[at] {
                b'"' => {
                    let end = string_end(bytes, at);
                    emit(&text[at..end])?;
                    at = end;
                }
                b'{' | b'[' => {
                    let close = if bytes[at] == b'{' { b'}' } else { b']' };
                    let next = skip_whitespace(bytes, at + 1);
                    if bytes.get(next) == Some(&close) {
                        emit(if close == b'}' { "{}" } else { "[]" })?;
                        at = next + 1;
                    } else {
                        emit(&text[at..=at])?;
                        depth += 1;
                        line_break(style, depth, emit)?;
                        at += 1;
                    }
                }
                b'}' | b']' => {
                    depth -= 1;
                    line_break(style, depth, emit)?;
                    emit(&text[at..=at])?;
                    at += 1;
                }
                b',' => {
                    emit(",")?;
                    line_break(style, depth, emit)?;
                    at += 1;
                }
                b':' => {
                    emit(if style == Style::Pretty { ": " } else { ":" })?;
                    at += 1;
                }
                byte if is_json_whitespace_byte(byte) => at += 1,
                _ => {
                    let end = literal_end(bytes, at);
                    emit(&text[at..end])?;
                    at = end;
                }
            }
        }
        ControlFlow::Continue(())
    }
}

/// A line break and the indentation of `depth`, when pretty-printing.
fn line_break(style: Style, depth: usize, emit: &mut impl FnMut(&str) -> ControlFlow<()>) -> ControlFlow<()> {
    if style == Style::Minified {
        return ControlFlow::Continue(());
    }
    emit("\n")?;
    for _ in 0..depth {
        emit("  ")?;
    }
    ControlFlow::Continue(())
}

/// Where the string that opens at `start` ends, past its closing quote. The
/// text parsed, so the string is closed.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// Where the number, `true`, `false` or `null` at `start` ends.
fn literal_end(bytes: &[u8], start: usize) -> usize {
    let mut at = start;
    while at < bytes.len()
        && !matches!(bytes[at], b',' | b':' | b'{' | b'}' | b'[' | b']' | b'"')
        && !is_json_whitespace_byte(bytes[at])
    {
        at += 1;
    }
    at
}

fn skip_whitespace(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && is_json_whitespace_byte(bytes[at]) {
        at += 1;
    }
    at
}

/// JSON's whitespace: space, tab, line feed and carriage return, no other.
fn is_json_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn is_json_whitespace_byte(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

/// The start of `piece`, at most `bytes` bytes, cut on a character.
fn cut(piece: &str, bytes: usize) -> &str {
    let mut end = bytes.min(piece.len());
    while !piece.is_char_boundary(end) {
        end -= 1;
    }
    &piece[..end]
}

#[cfg(test)]
mod tests;
