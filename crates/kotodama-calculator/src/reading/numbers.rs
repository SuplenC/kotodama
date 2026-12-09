//! A list of numbers in the Selected text, such as a column copied from a
//! table: its sum, count, average, min and max, worked out exactly.
//!
//! # Owns
//!
//! - What a list is: at least two numbers, separated by whitespace or by a comma and whitespace,
//!   each perhaps signed and grouped in thousands.
//! - Adding them in decimal, so `0.1 0.2` is `0.3`, and writing the results.
//!
//! # Not here
//!
//! - The Reading the list gives: `reading.rs`.
//! - Rounding the average as answers are rounded: `math.rs`.

use crate::locale::DecimalSeparator;
use crate::math;

/// The most decimals a number of a list may have. A number with more is
/// no one's column, and would leave too few digits for an exact sum.
const MAX_DECIMALS: u32 = 18;

/// The decimals an average is worked out to before it is rounded, as fend
/// writes an approximate number with 10.
const AVERAGE_DECIMALS: u32 = 10;

/// A list of numbers and what they come to.
#[derive(Debug)]
pub struct List {
    pub count: usize,
    pub sum: Decimal,
    pub min: Decimal,
    pub max: Decimal,
    /// Whether any number was written grouped in thousands, as `1,234`.
    pub grouped: bool,
    /// Whether the list reads as a sum written out, as `+475,237 -331,601`:
    /// on one line, without commas between the numbers, each number after
    /// the first signed.
    pub written_as_sum: bool,
}

/// A number with `scale` decimals: `mantissa` / 10^`scale`.
#[derive(Clone, Copy, Debug)]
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
    grouped: bool,
}

/// The list `text` is, if it is one: two numbers or more, and nothing else.
/// A list too large to add exactly is none.
pub fn read(text: &str, separator: DecimalSeparator) -> Option<List> {
    let mut list: Option<List> = None;
    let mut commas = false;
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let word = match word.strip_suffix(',') {
            Some(word) if words.peek().is_some() => {
                commas = true;
                word
            }
            _ => word,
        };
        let number = number(word, separator)?;
        let value = number.value()?;
        let Some(list) = &mut list else {
            list = Some(List {
                count: 1,
                sum: value,
                min: value,
                max: value,
                grouped: number.grouped,
                written_as_sum: true,
            });
            continue;
        };
        list.add(value)?;
        list.grouped |= number.grouped;
        list.written_as_sum &= number.signed;
    }
    let mut list = list.filter(|list| list.count >= 2)?;
    list.written_as_sum &= !commas && !text.trim().contains(['\n', '\r']);
    Some(list)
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
        math::round(&quotient.write(separator, false), separator.decimal())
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

    /// The number as it is shown, with `separator`'s decimal and, if
    /// `grouped`, its thousands between groups of three, without trailing
    /// zeros: `-1,234.5`.
    pub fn write(self, separator: DecimalSeparator, grouped: bool) -> String {
        let digits = self.mantissa.unsigned_abs().to_string();
        let scale = self.scale as usize;
        let padded = format!("{digits:0>width$}", width = scale + 1);
        let (whole, decimals) = padded.split_at(padded.len() - scale);
        let decimals = decimals.trim_end_matches('0');
        let mut written = String::with_capacity(padded.len() * 4 / 3 + 2);
        if self.mantissa < 0 {
            written.push('-');
        }
        if grouped {
            push_grouped(&mut written, whole, separator);
        } else {
            written.push_str(whole);
        }
        if !decimals.is_empty() {
            written.push(char::from(separator.decimal()));
            written.push_str(decimals);
        }
        written
    }
}

/// Writes the digits `whole` to `out` in groups of three, with
/// `separator`'s thousands between them.
pub fn push_grouped(out: &mut String, whole: &str, separator: DecimalSeparator) {
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            out.push(char::from(separator.thousands()));
        }
        out.push(digit);
    }
}

impl Number<'_> {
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

/// `word` as a number: perhaps a sign, digits perhaps grouped in thousands,
/// then perhaps decimals.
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
    let grouped = whole.contains(char::from(separator.thousands()));
    let mut groups = whole.split(char::from(separator.thousands()));
    let first = groups.next()?;
    let in_thousands = groups.all(|group| group.len() == 3 && all_digits(group));
    let first_fits = !first.is_empty() && all_digits(first) && (!grouped || first.len() <= 3);
    if !in_thousands || !first_fits {
        return None;
    }
    Some(Number {
        negative,
        signed,
        whole,
        decimals,
        grouped,
    })
}

/// The list written as the sum it is: `475,237 − 331,601`, each number as
/// the text writes it. Only for a list [`List::written_as_sum`].
pub fn written_as_sum(text: &str, separator: DecimalSeparator) -> String {
    let mut written = String::with_capacity(text.len() + 8);
    for (at, word) in text.split_whitespace().enumerate() {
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
