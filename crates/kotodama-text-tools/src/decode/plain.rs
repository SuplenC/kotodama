//! Whether decoded bytes are text a person wrote: the characters Unicode
//! has assigned as letters, marks, digits, punctuation, symbols and spaces,
//! with letters from at most two scripts.
//!
//! Random bytes that happen to be UTF-8 are mostly characters of rare
//! scripts, unassigned code points and controls, so this is what keeps a
//! word or a number from reading as Base64.
//!
//! # Owns
//!
//! [`is_plain_text`], and the Unicode tables it reads, built from `regex-syntax`'s on first use.
//!
//! # Not here
//!
//! - When text counts as Base64: `decode.rs`.

use std::sync::LazyLock;

use regex_syntax::hir::Class;
use regex_syntax::hir::HirKind;

/// What plain text is made of, but for its line breaks and tabs: assigned
/// letters, marks, digits, punctuation, symbols and space separators, and
/// the zero-width joiner and non-joiner that some scripts and emoji need
/// between their characters.
const PLAIN: &str = r"[\p{L}\p{M}\p{N}\p{P}\p{S}\p{Zs}\x{200C}\x{200D}]";

/// Unicode's scripts with letters, as `regex-syntax` names them: all of them
/// but Common, Inherited and Braille.
const SCRIPTS: &str = "\
    Adlam Ahom Anatolian_Hieroglyphs Arabic Armenian Avestan Balinese Bamum Bassa_Vah Batak \
    Bengali Bhaiksuki Bopomofo Brahmi Buginese Buhid Canadian_Aboriginal Carian \
    Caucasian_Albanian Chakma Cham Cherokee Chorasmian Coptic Cuneiform Cypriot Cypro_Minoan \
    Cyrillic Deseret Devanagari Dives_Akuru Dogra Duployan Egyptian_Hieroglyphs Elbasan Elymaic \
    Ethiopic Garay Georgian Glagolitic Gothic Grantha Greek Gujarati Gunjala_Gondi Gurmukhi \
    Gurung_Khema Han Hangul Hanifi_Rohingya Hanunoo Hatran Hebrew Hiragana Imperial_Aramaic \
    Inscriptional_Pahlavi Inscriptional_Parthian Javanese Kaithi Kannada Katakana Kawi Kayah_Li \
    Kharoshthi Khitan_Small_Script Khmer Khojki Khudawadi Kirat_Rai Lao Latin Lepcha Limbu \
    Linear_A Linear_B Lisu Lycian Lydian Mahajani Makasar Malayalam Mandaic Manichaean Marchen \
    Masaram_Gondi Medefaidrin Meetei_Mayek Mende_Kikakui Meroitic_Cursive Meroitic_Hieroglyphs \
    Miao Modi Mongolian Mro Multani Myanmar Nabataean Nag_Mundari Nandinagari New_Tai_Lue Newa \
    Nko Nushu Nyiakeng_Puachue_Hmong Ogham Ol_Chiki Ol_Onal Old_Hungarian Old_Italic \
    Old_North_Arabian Old_Permic Old_Persian Old_Sogdian Old_South_Arabian Old_Turkic \
    Old_Uyghur Oriya Osage Osmanya Pahawh_Hmong Palmyrene Pau_Cin_Hau Phags_Pa Phoenician \
    Psalter_Pahlavi Rejang Runic Samaritan Saurashtra Sharada Shavian Siddham SignWriting \
    Sinhala Sogdian Sora_Sompeng Soyombo Sundanese Sunuwar Syloti_Nagri Syriac Tagalog Tagbanwa \
    Tai_Le Tai_Tham Tai_Viet Takri Tamil Tangsa Tangut Telugu Thaana Thai Tibetan Tifinagh \
    Tirhuta Todhri Toto Tulu_Tigalari Ugaritic Vai Vithkuqi Wancho Warang_Citi Yezidi Yi \
    Zanabazar_Square";

/// The scripts one writing system mixes, which count as one: Chinese,
/// Japanese and Korean text has Han with kana, bopomofo or hangul.
const CJK: [&str; 5] = ["Han", "Hiragana", "Katakana", "Bopomofo", "Hangul"];

static TABLES: LazyLock<Tables> = LazyLock::new(Tables::build);

struct Tables {
    /// The characters of [`PLAIN`], as sorted ranges that don't overlap.
    plain: Vec<(char, char)>,
    /// The characters of each script, by its number, as sorted ranges that
    /// don't overlap.
    scripts: Vec<(char, char, u8)>,
    /// Latin's number, which ASCII letters have without a lookup.
    latin: u8,
}

/// Whether `decoded` is plain text: not only whitespace; each character
/// one of [`PLAIN`], a tab, a line feed, or a carriage return before a line
/// feed; and its letters from at most two scripts, the scripts of [`CJK`]
/// counting as one.
pub fn is_plain_text(decoded: &str) -> bool {
    let tables = &*TABLES;
    let mut seen: [Option<u8>; 2] = [None; 2];
    let mut chars = decoded.chars().peekable();
    while let Some(c) = chars.next() {
        let script = match c {
            '\t' | '\n' => None,
            '\r' if chars.peek() == Some(&'\n') => None,
            'A'..='Z' | 'a'..='z' => Some(tables.latin),
            ' '..='~' => None,
            _ if !in_ranges(&tables.plain, c) => return false,
            _ if c.is_alphabetic() => tables.script(c),
            _ => None,
        };
        let Some(script) = script else {
            continue;
        };
        if seen[0].is_none_or(|first| first == script) {
            seen[0] = Some(script);
        } else if seen[1].is_none_or(|second| second == script) {
            seen[1] = Some(script);
        } else {
            return false;
        }
    }
    !decoded.trim().is_empty()
}

impl Tables {
    fn build() -> Self {
        let mut scripts = Vec::new();
        let names: Vec<&str> = SCRIPTS.split_whitespace().collect();
        let number = |name: &str| {
            let name = if CJK.contains(&name) { CJK[0] } else { name };
            names
                .iter()
                .position(|known| *known == name)
                .and_then(|at| u8::try_from(at).ok())
        };
        for name in &names {
            let Some(script) = number(name) else {
                continue;
            };
            let ranges = class(&format!(r"\p{{Script={name}}}"));
            scripts.extend(ranges.into_iter().map(|(start, end)| (start, end, script)));
        }
        scripts.sort_unstable_by_key(|&(start, _, _)| start);
        Tables {
            plain: class(PLAIN),
            scripts,
            latin: number("Latin").unwrap_or(u8::MAX),
        }
    }

    /// The script `letter` is written in, if it is one of [`SCRIPTS`].
    fn script(&self, letter: char) -> Option<u8> {
        let at = self.scripts.partition_point(|&(_, end, _)| end < letter);
        let &(start, _, script) = self.scripts.get(at)?;
        (start <= letter).then_some(script)
    }
}

/// The characters a regular expression's character class `pattern` matches,
/// as sorted ranges; none when it isn't one.
fn class(pattern: &str) -> Vec<(char, char)> {
    let Ok(hir) = regex_syntax::parse(pattern) else {
        return Vec::new();
    };
    match hir.kind() {
        HirKind::Class(Class::Unicode(class)) => class
            .ranges()
            .iter()
            .map(|range| (range.start(), range.end()))
            .collect(),
        _ => Vec::new(),
    }
}

fn in_ranges(ranges: &[(char, char)], c: char) -> bool {
    let at = ranges.partition_point(|&(_, end)| end < c);
    ranges.get(at).is_some_and(|&(start, _)| start <= c)
}

#[cfg(test)]
mod tests;
