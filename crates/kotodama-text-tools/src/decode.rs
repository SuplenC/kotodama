//! Text encoded as Base64 or percent-encoded, decoded.
//!
//! Each decodes only to text a reader can use: UTF-8 with no control
//! character but a line break or a tab, and not only whitespace. Most bytes
//! aren't that, which is what keeps a word from reading as Base64.
//!
//! # Owns
//!
//! [`base64`] and [`percent`], and when text counts as encoded.
//!
//! # Not here
//!
//! - The Readings that offer what is decoded: `results.rs`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_PAD_INDIFFERENT;
use base64::engine::general_purpose::URL_SAFE_PAD_INDIFFERENT;

/// The fewest Base64 characters read, padding aside: six bytes. Fewer are
/// too often a short word or a code that happens to be Base64's letters.
const MIN_BASE64: usize = 8;

/// `text` decoded from Base64, in the standard or the URL-safe alphabet,
/// padded or not, perhaps wrapped in lines, if that is text.
///
/// It needs at least [`MIN_BASE64`] characters, and one of them a digit or
/// a symbol, as nearly all Base64 has and no word does.
pub fn base64(text: &str) -> Option<String> {
    let text = text.trim();
    let mut encoded = Vec::with_capacity(text.len());
    let (mut standard, mut url_safe, mut not_letter) = (false, false, false);
    for byte in text.bytes() {
        match byte {
            b'\r' | b'\n' => continue,
            b'+' | b'/' => standard = true,
            b'-' | b'_' => url_safe = true,
            b'0'..=b'9' => not_letter = true,
            b'=' | b'A'..=b'Z' | b'a'..=b'z' => {}
            _ => return None,
        }
        encoded.push(byte);
    }
    let unpadded = encoded.iter().take_while(|&&byte| byte != b'=').count();
    if unpadded < MIN_BASE64 || !(not_letter || standard || url_safe) || (standard && url_safe) {
        return None;
    }
    let engine = if url_safe {
        &URL_SAFE_PAD_INDIFFERENT
    } else {
        &STANDARD_PAD_INDIFFERENT
    };
    let decoded = String::from_utf8(engine.decode(&encoded).ok()?).ok()?;
    is_text(&decoded).then_some(decoded)
}

/// `text` with each `%` and two hex digits decoded, if it has one and that
/// is text. A `%` that starts no escape stays as it is, and so does `+`,
/// which only a form's encoding makes a space.
pub fn percent(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut escapes = 0_usize;
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%'
            && let Some(byte) = bytes.get(at + 1..at + 3).and_then(hex_byte)
        {
            decoded.push(byte);
            escapes += 1;
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    if escapes == 0 {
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
