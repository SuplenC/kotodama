//! JSON objects and arrays, pretty-printed and minified.

/// How a JSON text is written out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Pretty,
    Minified,
}

/// A JSON object or array that parses.
#[derive(Clone, Copy, Debug)]
pub struct Json<'a>(&'a str);

pub fn parse(text: &str) -> Option<Json<'_>> {
    todo!("{text}")
}

impl<'a> Json<'a> {
    pub fn text(self) -> &'a str {
        self.0
    }

    pub fn format(self, style: Style, limit: usize) -> Option<String> {
        todo!("{style:?} {limit}")
    }

    pub fn head(self, style: Style, bytes: usize) -> String {
        todo!("{style:?} {bytes}")
    }

    pub fn is(self, style: Style) -> bool {
        todo!("{style:?}")
    }

    pub fn has_structure(self) -> bool {
        todo!()
    }
}

#[cfg(test)]
mod tests;
