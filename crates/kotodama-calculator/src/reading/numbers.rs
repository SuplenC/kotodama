//! A list of numbers in the Selected text, such as a column copied from a
//! table: its sum, count, average, min and max, worked out exactly.
//!
//! # Owns
//!
//! - What a list is: at least two numbers, separated by whitespace or by a comma and whitespace,
//!   perhaps with a comma after the last, each perhaps signed and grouped in thousands. A no-break,
//!   narrow no-break or thin space between digits groups a number's thousands, as spreadsheets and
//!   web pages write them in Polish or French, and never separates two numbers.
//! - What is not a list though it is numbers alone, as it identifies something rather than adds up:
//!   - a phone number, as `+48 123 456 789`, even wrapped over two lines: its first number carries
//!     a `+` and the others no sign. A column, one number to a line, is a list of amounts though
//!     its first number carries a `+`;
//!   - a number written with a leading zero, a code and not an amount: `022 123 45 67`;
//!   - unsigned whole numbers laid out as a card or account number is, separated by ASCII spaces
//!     alone: at least four of four digits with only the first and the last perhaps shorter, as
//!     `4111 1111 1111 1111`; or four, six and five or four, as `3782 822463 10005`. Card and
//!     account numbers are written with spaces, so the same numbers in a column or a tab-separated
//!     spreadsheet row are a list of amounts.
//! - Adding them in decimal, so `0.1 0.2` is `0.3`, and writing the results.
//!
//! # Not here
//!
//! - The Reading the list gives: `reading.rs`.
//! - Rounding the average as answers are rounded: `math.rs`.

use std::fmt;

use crate::locale::DecimalSeparator;
use crate::math;

/// The most decimals a number of a list may have. A number with more is
/// no one's column, and would leave too few digits for an exact sum.
const MAX_DECIMALS: u32 = 18;

/// The decimals an average is worked out to before it is rounded, as fend
/// writes an approximate number with 10.
const AVERAGE_DECIMALS: u32 = 10;

/// The spaces that group a number's thousands where they stand between its
/// digits: no-break, narrow no-break and thin.
const GROUPING_SPACES: [char; 3] = ['\u{a0}', '\u{202f}', '\u{2009}'];

/// The card and account layouts of four digits, as `4111 1111 1111 1111`:
/// at least this many numbers of four digits.
const CARD_GROUPS: usize = 4;

/// A list of numbers and what they come to.
///
/// Its `Debug` prints `<redacted>`: everything in it is worked out from the
/// Selected text.
pub struct List {
    pub count: usize,
    pub sum: Decimal,
    pub min: Decimal,
    pub max: Decimal,
    /// What the text grouped thousands with, as in `1,234`, if it grouped
    /// any: the decimal separator's other, or a grouping space.
    pub thousands: Option<char>,
    /// Whether the list reads as a sum written out, as `+475,237 -331,601`:
    /// on one line, without commas between the numbers, each number after
    /// the first signed.
    pub written_as_sum: bool,
}

/// A number with `scale` decimals: `mantissa` / 10^`scale`.
///
/// Its `Debug` prints `<redacted>`, as a list's does.
#[derive(Clone, Copy)]
pub struct Decimal {
    mantissa: i128,
    scale: u32,
}

/// One number of the list, as written.
struct Number<'a> {
    negative: bool,
    /// Whether it was written with a sign.
    signed: bool,
    whole: &'a str,
    decimals: &'a str,
    /// What its thousands are grouped with, if they are.
    thousands: Option<char>,
}

impl fmt::Debug for List {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("List(<redacted>)")
    }
}

impl fmt::Debug for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Decimal(<redacted>)")
    }
}

/// The list `text` is, if it is one: two numbers or more, and nothing else.
/// A list too large to add exactly is none, and so are numbers that identify
/// something rather than add up (see the module's docs).
pub fn read(text: &str, separator: DecimalSeparator) -> Option<List> {
    let mut list: Option<List> = None;
    let mut commas = false;
    let mut first_plus = false;
    let mut others_signed = false;
    for word in words(text) {
        let word = match word.strip_suffix(',') {
            Some(word) => {
                commas = true;
                word
            }
            None => word,
        };
        let number = number(word, separator)?;
        if number.leading_zero() {
            return None;
        }
        let value = number.value()?;
        let Some(list) = &mut list else {
            first_plus = number.signed && !number.negative;
            list = Some(List {
                count: 1,
                sum: value,
                min: value,
                max: value,
                thousands: number.thousands,
                written_as_sum: true,
            });
            continue;
        };
        list.add(value)?;
        list.thousands = list.thousands.or(number.thousands);
        list.written_as_sum &= number.signed;
        others_signed |= number.signed;
    }
    let mut list = list.filter(|list| list.count >= 2)?;
    let one_line = !text.trim().contains(['\n', '\r']);
    if (!column(text) && first_plus && !others_signed) || card_like(text) {
        return None;
    }
    list.written_as_sum &= !commas && one_line;
    Some(list)
}

/// Whether `text` is a column: more than one line, and one number to each.
fn column(text: &str) -> bool {
    let mut lines = text
        .split(['\n', '\r'])
        .map(|line| words(line).count())
        .filter(|&count| count > 0);
    lines.next() == Some(1) && lines.next() == Some(1) && lines.all(|count| count == 1)
}

/// The words of `text`: what whitespace other than a grouping space
/// separates, with grouping spaces trimmed from their ends.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() && !GROUPING_SPACES.contains(&c))
        .map(|word| word.trim_matches(GROUPING_SPACES))
        .filter(|word| !word.is_empty())
}

/// Whether the words of `text` are unsigned whole numbers separated by ASCII
/// spaces alone, laid out as a card or account number is: at least
/// [`CARD_GROUPS`] of four digits, with only the first and the last perhaps
/// shorter; or four, six and five or four.
fn card_like(text: &str) -> bool {
    let spaced = text
        .trim()
        .chars()
        .all(|c| c == ' ' || !c.is_whitespace() || GROUPING_SPACES.contains(&c));
    if !spaced {
        return false;
    }
    let mut lengths = Vec::new();
    for word in words(text) {
        if !word.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        lengths.push(word.len());
    }
    let Some((&first, rest)) = lengths.split_first() else {
        return false;
    };
    let Some((&last, inner)) = rest.split_last() else {
        return false;
    };
    let fours = lengths.iter().filter(|&&length| length == 4).count();
    let grouped = fours >= CARD_GROUPS && first <= 4 && last <= 4 && inner.iter().all(|&length| length == 4);
    grouped || matches!(lengths.as_slice(), [4, 6, 4 | 5])
}

impl List {
    fn add(&mut self, value: Decimal) -> Option<()> {
        let scale = self.sum.scale.max(value.scale);
        let value = value.rescaled(scale)?;
        self.sum = self.sum.rescaled(scale)?;
        self.sum.mantissa = self.sum.mantissa.checked_add(value.mantissa)?;
        self.min = self.min.rescaled(scale)?;
        self.max = self.max.rescaled(scale)?;
        if value.mantissa < self.min.mantissa {
            self.min = value;
        }
        if value.mantissa > self.max.mantissa {
            self.max = value;
        }
        self.count += 1;
        Some(())
    }

    /// The average, rounded as an approximate answer is: at most 12
    /// significant digits, without trailing zeros.
    pub fn average(&self, separator: DecimalSeparator) -> String {
        let count = i128::try_from(self.count).unwrap_or(i128::MAX);
        let decimals = self.sum.scale.max(AVERAGE_DECIMALS);
        let quotient = (self.sum.scale..=decimals)
            .rev()
            .find_map(|scale| {
                let numerator = self.sum.rescaled(scale)?.mantissa;
                Some(Decimal {
                    mantissa: divide_rounded(numerator, count),
                    scale,
                })
            })
            .unwrap_or(Decimal {
                mantissa: divide_rounded(self.sum.mantissa, count),
                scale: self.sum.scale,
            });
        math::round(&quotient.write(separator, None), separator.decimal())
    }
}

/// `numerator` / `denominator`, rounded half away from zero.
fn divide_rounded(numerator: i128, denominator: i128) -> i128 {
    let quotient = numerator / denominator;
    let remainder = numerator % denominator;
    if remainder.unsigned_abs() * 2 >= denominator.unsigned_abs() {
        quotient + numerator.signum()
    } else {
        quotient
    }
}

impl Decimal {
    /// The same number with `scale` decimals, which must be at least as
    /// many as it has; `None` past what an `i128` holds.
    fn rescaled(self, scale: u32) -> Option<Self> {
        let factor = 10_i128.checked_pow(scale - self.scale)?;
        Some(Decimal {
            mantissa: self.mantissa.checked_mul(factor)?,
            scale,
        })
    }

    /// The number as it is shown, with `separator`'s decimal and, if there
    /// is one, `thousands` between groups of three, without trailing zeros:
    /// `-1,234.5`.
    pub fn write(self, separator: DecimalSeparator, thousands: Option<char>) -> String {
        let digits = self.mantissa.unsigned_abs().to_string();
        let scale = self.scale as usize;
        let padded = format!("{digits:0>width$}", width = scale + 1);
        let (whole, decimals) = padded.split_at(padded.len() - scale);
        let decimals = decimals.trim_end_matches('0');
        let mut written = String::with_capacity(padded.len() * 2 + 2);
        if self.mantissa < 0 {
            written.push('-');
        }
        match thousands {
            Some(thousands) => push_grouped(&mut written, whole, thousands),
            None => written.push_str(whole),
        }
        if !decimals.is_empty() {
            written.push(char::from(separator.decimal()));
            written.push_str(decimals);
        }
        written
    }
}

/// Writes the digits `whole` to `out` in groups of three, with `thousands`
/// between them.
pub fn push_grouped(out: &mut String, whole: &str, thousands: char) {
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            out.push(thousands);
        }
        out.push(digit);
    }
}

impl Number<'_> {
    /// Whether its whole part starts with a zero that is not all of it, as
    /// `022` does.
    fn leading_zero(&self) -> bool {
        self.whole.len() > 1 && self.whole.starts_with('0')
    }

    fn value(&self) -> Option<Decimal> {
        let scale = u32::try_from(self.decimals.len())
            .ok()
            .filter(|&scale| scale <= MAX_DECIMALS)?;
        let mut mantissa: i128 = 0;
        let digits = self.whole.bytes().chain(self.decimals.bytes());
        for digit in digits.filter(u8::is_ascii_digit) {
            mantissa = mantissa.checked_mul(10)?.checked_add(i128::from(digit - b'0'))?;
        }
        if self.negative {
            mantissa = -mantissa;
        }
        Some(Decimal { mantissa, scale })
    }
}

/// `word` as a number: perhaps a sign, digits perhaps grouped in thousands
/// with `separator`'s or a grouping space, then perhaps decimals.
fn number(word: &str, separator: DecimalSeparator) -> Option<Number<'_>> {
    let (negative, signed, unsigned) = if let Some(rest) = word.strip_prefix('+') {
        (false, true, rest)
    } else if let Some(rest) = word.strip_prefix('-').or_else(|| word.strip_prefix('−')) {
        (true, true, rest)
    } else {
        (false, false, word)
    };
    let decimal = char::from(separator.decimal());
    let (whole, decimals) = match unsigned.split_once(decimal) {
        Some((whole, decimals)) => (whole, decimals),
        None => (unsigned, ""),
    };
    let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if !all_digits(decimals) || (unsigned.contains(decimal) && decimals.is_empty()) {
        return None;
    }
    let separator_thousands = char::from(separator.thousands());
    let thousands = whole
        .chars()
        .find(|&c| c == separator_thousands || GROUPING_SPACES.contains(&c));
    let mut groups = whole.split(|c: char| Some(c) == thousands);
    let first = groups.next()?;
    let in_thousands = groups.all(|group| group.len() == 3 && all_digits(group));
    let first_fits = !first.is_empty() && all_digits(first) && (thousands.is_none() || first.len() <= 3);
    if !in_thousands || !first_fits {
        return None;
    }
    Some(Number {
        negative,
        signed,
        whole,
        decimals,
        thousands,
    })
}

/// The list written as the sum it is: `475,237 − 331,601`, each number as
/// the text writes it. Only for a list [`List::written_as_sum`].
pub fn written_as_sum(text: &str, separator: DecimalSeparator) -> String {
    let mut written = String::with_capacity(text.len() + 8);
    for (at, word) in words(text).enumerate() {
        let Some(number) = number(word, separator) else {
            continue;
        };
        let unsigned = word.trim_start_matches(['+', '-', '−']);
        match (at, number.negative) {
            (0, false) => {}
            (0, true) => written.push('−'),
            (_, false) => written.push_str(" + "),
            (_, true) => written.push_str(" − "),
        }
        written.push_str(unsigned);
    }
    written
}

#[cfg(test)]
mod tests;
