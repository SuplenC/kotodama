//! Text encoded as Base64 or percent-encoded, decoded.
//!
//! Each decodes only to text a reader can use, and only from text an encoder
//! could have written, which is what keeps a word, a number or a format
//! string from reading as encoded text.
//!
//! Base64 reads when all of these hold:
//!
//! - It is the standard alphabet (`+`, `/`) or the URL-safe one (`-`, `_`), not both, with `=`
//!   padding only at its end, perhaps wrapped in lines; whitespace around it is dropped.
//! - Padded, it has at least [`MIN_PADDED`] characters with its padding. Unpadded, it has at least
//!   [`MIN_UNPADDED`], and one of them is a digit or a symbol.
//! - It isn't only hex digits, as a number or a hash is.
//! - It decodes, its trailing bits zero, to UTF-8 that is plain text (`plain.rs`): not only
//!   whitespace; every character an assigned letter, mark, digit, punctuation, symbol or space
//!   separator, a zero-width joiner or non-joiner, a tab, a line feed, or a carriage return before
//!   a line feed; and its letters from at most two scripts, where Han, Hiragana, Katakana, Bopomofo
//!   and Hangul count as one.
//!
//! Percent-encoded text reads when all of these hold:
//!
//! - Whitespace around it aside, it has none inside it: an encoder writes a space as `%20`.
//! - Every `%` starts an escape, `%` and two hex digits, as an encoder writes `%` as `%25`.
//! - At least one escape decodes to something other than an ASCII letter or digit, which needs no
//!   escape: a format string's `%3d` alone isn't enough.
//! - It decodes to UTF-8 that isn't only whitespace, with no control character but a tab, a line
//!   feed or a carriage return.
//!
//! # Owns
//!
//! [`base64`] and [`percent`], and when text counts as encoded.
//!
//! # Not here
//!
//! - The Readings that offer what is decoded: `results.rs`.

mod plain;

use base64::Engine;
use base64::engine::general_purpose::STANDARD_PAD_INDIFFERENT;
use base64::engine::general_purpose::URL_SAFE_PAD_INDIFFERENT;

/// The fewest characters of padded Base64, its padding counted: two groups
/// of four, four bytes or more. Padding is the mark of Base64 no word has,
/// so the textbook `aGVsbG8=` reads, and `SGk=` doesn't.
const MIN_PADDED: usize = 8;

/// The fewest characters of unpadded Base64: nine bytes. A word with a
/// digit or two is shorter, and of identifiers eight characters long
/// (`ListTmp2`) about one in a hundred decodes to plain text by chance.
const MIN_UNPADDED: usize = 12;

/// `text` decoded from Base64, in the standard or the URL-safe alphabet,
/// padded or not, perhaps wrapped in lines, if it is Base64 and that is
/// plain text, as the module's doc says.
pub fn base64(text: &str) -> Option<String> {
    let text = text.trim();
    let mut encoded = Vec::with_capacity(text.len());
    let (mut standard, mut url_safe, mut digit, mut hex) = (false, false, false, true);
    for byte in text.bytes() {
        match byte {
            b'\r' | b'\n' => continue,
            b'+' | b'/' => standard = true,
            b'-' | b'_' => url_safe = true,
            b'0'..=b'9' => digit = true,
            b'=' | b'A'..=b'Z' | b'a'..=b'z' => {}
            _ => return None,
        }
        hex &= byte == b'=' || byte.is_ascii_hexdigit();
        encoded.push(byte);
    }
    let padded = encoded.last() == Some(&b'=');
    let long_enough = if padded {
        encoded.len() >= MIN_PADDED
    } else {
        encoded.len() >= MIN_UNPADDED && (digit || standard || url_safe)
    };
    if !long_enough || hex || (standard && url_safe) {
        return None;
    }
    let engine = if url_safe {
        &URL_SAFE_PAD_INDIFFERENT
    } else {
        &STANDARD_PAD_INDIFFERENT
    };
    let decoded = String::from_utf8(engine.decode(&encoded).ok()?).ok()?;
    plain::is_plain_text(&decoded).then_some(decoded)
}

/// `text` with each `%` and two hex digits decoded, if it is percent-encoded
/// and that is text, as the module's doc says. `+` stays as it is, as only a
/// form's encoding makes it a space.
pub fn percent(text: &str) -> Option<String> {
    let bytes = text.trim().as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut needed = false;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                let byte = bytes.get(at + 1..at + 3).and_then(hex_byte)?;
                needed |= !byte.is_ascii_alphanumeric();
                decoded.push(byte);
                at += 3;
            }
            byte if byte.is_ascii_whitespace() => return None,
            byte => {
                decoded.push(byte);
                at += 1;
            }
        }
    }
    if !needed {
        return None;
    }
    let decoded = String::from_utf8(decoded).ok()?;
    is_text(&decoded).then_some(decoded)
}

/// Two hex digits as the byte they write.
fn hex_byte(digits: &[u8]) -> Option<u8> {
    let digit = |byte: u8| char::from(byte).to_digit(16);
    Some((digit(digits[0])? * 16 + digit(digits[1])?) as u8)
}

/// Whether `decoded` is text to show: not only whitespace, and no control
/// character but a line break or a tab.
fn is_text(decoded: &str) -> bool {
    !decoded.trim().is_empty()
        && decoded
            .chars()
            .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
}

#[cfg(test)]
mod tests;
