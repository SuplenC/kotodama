//! The transforms and counts of any text.

/// How long a text is, as a reader counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub characters: usize,
    pub words: usize,
    pub lines: usize,
}

pub fn upper(text: &str) -> String {
    todo!("{text}")
}

pub fn lower(text: &str) -> String {
    todo!("{text}")
}

pub fn title(text: &str) -> String {
    todo!("{text}")
}

pub fn trim(text: &str) -> &str {
    todo!("{text}")
}

pub fn sorted_lines(text: &str) -> Vec<&str> {
    todo!("{text}")
}

pub fn sort_lines(text: &str) -> String {
    todo!("{text}")
}

pub fn count(text: &str) -> Counts {
    todo!("{text}")
}

#[cfg(test)]
mod tests;
