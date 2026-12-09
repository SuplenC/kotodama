//! Colour codes, read and written in CSS's notations.
//!
//! # Owns
//!
//! [`parse`]: a hex code, `rgb()`/`rgba()` and `hsl()`/`hsla()`, with commas or spaces and an
//! alpha; [`Colour::format`] in each [`Notation`].
//!
//! # Not here
//!
//! - The Reading and the Actions that offer it: `results.rs` and `form.rs`.

/// How a colour code is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notation {
    /// `#rrggbb`, with `aa` after it when the colour is see-through.
    Hex,
    /// `rgb(255, 136, 0)`, or `rgba()` with the alpha last.
    Rgb,
    /// `hsl(32, 100%, 50%)`, or `hsla()` with the alpha last.
    Hsl,
}

/// A colour: red, green and blue from 0 to 255, alpha from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colour {
    red: f64,
    green: f64,
    blue: f64,
    alpha: f64,
}

/// `text` as a colour code, and the notation it is written in. A value out
/// of range isn't clamped, as CSS would: it reads as no colour, as it is
/// more likely something else. `#` and three, four, six or eight hex digits
/// is a colour, digits alone too: `#333` is a grey as often as `#123` is an
/// issue's number, and when another Extension reads the issue both show.
pub fn parse(text: &str) -> Option<(Colour, Notation)> {
    let text = text.trim();
    if let Some(digits) = text.strip_prefix('#') {
        return Some((hex(digits)?, Notation::Hex));
    }
    let open = text.find('(')?;
    let name = text[..open].trim_end();
    let arguments = Arguments::split(text[open + 1..].strip_suffix(')')?)?;
    let named = |names: [&str; 2]| names.iter().any(|known| name.eq_ignore_ascii_case(known));
    if named(["rgb", "rgba"]) {
        Some((rgb(&arguments)?, Notation::Rgb))
    } else if named(["hsl", "hsla"]) {
        Some((hsl(&arguments)?, Notation::Hsl))
    } else {
        None
    }
}

impl Colour {
    pub fn format(self, notation: Notation) -> String {
        let opaque = self.alpha >= 1.0;
        let alpha = decimal(self.alpha, 3);
        match notation {
            Notation::Hex => {
                let [red, green, blue] = [self.red, self.green, self.blue].map(byte);
                if opaque {
                    format!("#{red:02x}{green:02x}{blue:02x}")
                } else {
                    let alpha = byte(self.alpha * 255.0);
                    format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
                }
            }
            Notation::Rgb => {
                let [red, green, blue] = [self.red, self.green, self.blue].map(byte);
                if opaque {
                    format!("rgb({red}, {green}, {blue})")
                } else {
                    format!("rgba({red}, {green}, {blue}, {alpha})")
                }
            }
            Notation::Hsl => {
                let (hue, saturation, lightness) = self.hsl();
                let [hue, saturation, lightness] = [hue, saturation, lightness].map(|value| decimal(value, 1));
                if opaque {
                    format!("hsl({hue}, {saturation}%, {lightness}%)")
                } else {
                    format!("hsla({hue}, {saturation}%, {lightness}%, {alpha})")
                }
            }
        }
    }

    /// Hue in degrees from 0 to 360, saturation and lightness in percent.
    fn hsl(self) -> (f64, f64, f64) {
        let [red, green, blue] = [self.red, self.green, self.blue].map(|value| value / 255.0);
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        let lightness = f64::midpoint(max, min);
        let chroma = max - min;
        if chroma <= 0.0 {
            return (0.0, 0.0, lightness * 100.0);
        }
        let saturation = chroma / (1.0 - (2.0 * lightness - 1.0).abs());
        let sector = if red >= green && red >= blue {
            ((green - blue) / chroma).rem_euclid(6.0)
        } else if green >= blue {
            (blue - red) / chroma + 2.0
        } else {
            (red - green) / chroma + 4.0
        };
        ((sector * 60.0).rem_euclid(360.0), saturation * 100.0, lightness * 100.0)
    }
}

/// The digits after `#`: three or four, each doubled, or six or eight.
fn hex(digits: &str) -> Option<Colour> {
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = |at: usize, width: usize| {
        let digits = &digits[at * width..(at + 1) * width];
        let value = f64::from(u8::from_str_radix(digits, 16).ok()?);
        Some(if width == 1 { value * 17.0 } else { value })
    };
    let (width, has_alpha) = match digits.len() {
        3 => (1, false),
        4 => (1, true),
        6 => (2, false),
        8 => (2, true),
        _ => return None,
    };
    Some(Colour {
        red: value(0, width)?,
        green: value(1, width)?,
        blue: value(2, width)?,
        alpha: if has_alpha { value(3, width)? / 255.0 } else { 1.0 },
    })
}

/// The values inside a colour function's brackets.
struct Arguments<'a> {
    values: [&'a str; 3],
    alpha: Option<&'a str>,
}

impl<'a> Arguments<'a> {
    /// Three values and perhaps an alpha, all split by commas (`1, 2, 3, 0.5`)
    /// or all by spaces with the alpha after a slash (`1 2 3 / 0.5`).
    fn split(inside: &'a str) -> Option<Self> {
        let mut values: Vec<&str> = Vec::with_capacity(4);
        let alpha = if inside.contains(',') {
            values.extend(inside.split(',').map(str::trim));
            if values.len() == 4 { values.pop() } else { None }
        } else {
            let (colour, after) = match inside.split_once('/') {
                Some((colour, after)) => (colour, Some(after.trim())),
                None => (inside, None),
            };
            values.extend(colour.split_whitespace());
            after
        };
        let values: [&str; 3] = values.try_into().ok()?;
        if values.iter().chain(&alpha).any(|value| value.is_empty()) {
            return None;
        }
        Some(Arguments { values, alpha })
    }

    /// The alpha from 0 to 1: a number, or a percentage. 1 without one.
    fn alpha(&self) -> Option<f64> {
        let Some(alpha) = self.alpha else {
            return Some(1.0);
        };
        let alpha = match alpha.strip_suffix('%') {
            Some(percent) => number(percent)? / 100.0,
            None => number(alpha)?,
        };
        (0.0..=1.0).contains(&alpha).then_some(alpha)
    }
}

fn rgb(arguments: &Arguments) -> Option<Colour> {
    let channel = |value: &str| {
        let channel = match value.strip_suffix('%') {
            Some(percent) => number(percent)? * 2.55,
            None => number(value)?,
        };
        (0.0..=255.0).contains(&channel).then_some(channel)
    };
    let [red, green, blue] = arguments.values;
    Some(Colour {
        red: channel(red)?,
        green: channel(green)?,
        blue: channel(blue)?,
        alpha: arguments.alpha()?,
    })
}

fn hsl(arguments: &Arguments) -> Option<Colour> {
    let percent = |value: &str| {
        let percent = number(value.strip_suffix('%').unwrap_or(value))?;
        (0.0..=100.0).contains(&percent).then_some(percent / 100.0)
    };
    let [hue, saturation, lightness] = arguments.values;
    let hue = angle(hue)?.rem_euclid(360.0);
    let saturation = percent(saturation)?;
    let lightness = percent(lightness)?;
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let second = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (red, green, blue) = match hue {
        hue if hue < 60.0 => (chroma, second, 0.0),
        hue if hue < 120.0 => (second, chroma, 0.0),
        hue if hue < 180.0 => (0.0, chroma, second),
        hue if hue < 240.0 => (0.0, second, chroma),
        hue if hue < 300.0 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let lift = lightness - chroma / 2.0;
    Some(Colour {
        red: (red + lift) * 255.0,
        green: (green + lift) * 255.0,
        blue: (blue + lift) * 255.0,
        alpha: arguments.alpha()?,
    })
}

/// A hue in degrees: a number, or one with `deg`, `turn`, `rad` or `grad`.
fn angle(value: &str) -> Option<f64> {
    let units = [
        ("deg", 1.0),
        ("grad", 0.9),
        ("rad", 180.0 / std::f64::consts::PI),
        ("turn", 360.0),
    ];
    for (unit, degrees) in units {
        if let Some(amount) = value.strip_suffix(unit) {
            let degrees = number(amount)? * degrees;
            return degrees.is_finite().then_some(degrees);
        }
    }
    number(value)
}

/// A CSS number: digits, perhaps signed, with a decimal point or an
/// exponent, and finite; never `inf` or `NaN`, which Rust would read, nor an
/// exponent past `f64`'s range, which Rust reads as infinite.
fn number(text: &str) -> Option<f64> {
    let plain = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'+' | b'e' | b'E'));
    if !plain || !text.bytes().any(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|number: &f64| number.is_finite())
}

/// A channel or an alpha times 255, rounded to a byte.
fn byte(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// `value` with at most `places` decimals and no trailing zeros: `50`,
/// `7.8`, `0.502`.
fn decimal(value: f64, places: usize) -> String {
    let written = format!("{value:.places$}");
    let written = if written.contains('.') {
        written.trim_end_matches('0').trim_end_matches('.')
    } else {
        &written
    };
    if written == "-0" {
        "0".to_owned()
    } else {
        written.to_owned()
    }
}

#[cfg(test)]
mod tests;
