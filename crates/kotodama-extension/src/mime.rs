//! What an offer of the clipboard or the primary selection holds, by the
//! MIME types it announces: the text types in the order they are read, and
//! the hint that marks an offer sensitive.
//!
//! # Owns
//!
//! - [`TEXT`] and [`SENSITIVE`], and [`text`], the type to read an offer's text as.
//!
//! # Not here
//!
//! - Reading an offer: [`crate::wayland`] and its users.

/// The MIME type password managers add to what they copy, so clipboard
/// histories leave it out. Its presence is enough: nothing in that offer is
/// read.
pub const SENSITIVE: &str = "x-kde-passwordManagerHint";

/// Text types, best first: UTF-8 ones before the X11 names that may not be.
pub const TEXT: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
    "TEXT",
];

/// The best of `mimes` to read text as; `None` when none is text, or when a
/// password manager marked the offer.
///
/// # Examples
///
/// ```
/// use kotodama_extension::mime;
///
/// assert_eq!(mime::text(["TEXT", "text/plain;charset=utf-8"]), Some("text/plain;charset=utf-8"));
/// assert_eq!(mime::text(["text/plain", mime::SENSITIVE]), None);
/// assert_eq!(mime::text(["image/png"]), None);
/// ```
pub fn text<'a>(mimes: impl IntoIterator<Item = &'a str>) -> Option<&'static str> {
    let mut best: Option<usize> = None;
    for mime in mimes {
        if mime == SENSITIVE {
            return None;
        }
        if let Some(rank) = TEXT.iter().position(|known| *known == mime) {
            best = Some(best.map_or(rank, |best| best.min(rank)));
        }
    }
    best.map(|rank| TEXT[rank])
}
