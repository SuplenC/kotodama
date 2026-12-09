//! The forms an Action copies a text in, and the Action ids that name them.

use crate::RunError;

/// A form of a text an Action copies or pastes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Text,
    Upper,
    Lower,
    Title,
    Trim,
    Sort,
    Pretty,
    Minified,
    Hex,
    Rgb,
    Hsl,
}

/// What an Action id asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    Copy(Form),
    Paste(Form),
    Count,
}

impl Form {
    pub fn copy_id(self) -> &'static str {
        todo!("{self:?}")
    }

    pub fn paste_id(self) -> &'static str {
        todo!("{self:?}")
    }

    pub fn apply(self, text: &str) -> Result<String, RunError> {
        todo!("{self:?} {text}")
    }
}

impl Run {
    pub fn parse(id: &str) -> Option<Self> {
        todo!("{id}")
    }
}
