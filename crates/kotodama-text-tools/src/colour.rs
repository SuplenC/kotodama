//! Colour codes, read and written in CSS's notations.

/// How a colour code is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notation {
    Hex,
    Rgb,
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

pub fn parse(text: &str) -> Option<(Colour, Notation)> {
    todo!("{text}")
}

impl Colour {
    pub fn format(self, notation: Notation) -> String {
        todo!("{notation:?} {self:?}")
    }
}

#[cfg(test)]
mod tests;
