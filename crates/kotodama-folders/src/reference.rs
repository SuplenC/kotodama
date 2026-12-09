//! Reading a git reference in the Selected text: `owner/repo#123`, the address of an issue, a
//! pull or merge request or a commit on a known forge, a bare `#123`, or a bare commit SHA. The
//! whole text is one reference, with whitespace around it at most; anything else is none.
//!
//! Nothing here reads a file or keeps the text: a reference is worked out from the text and the
//! repositories the projects' remotes name, which the Extension already holds.
//!
//! # Owns
//!
//! - [`read`]: the [`Reference`] the Selected text is, if any.
//!
//! # Not here
//!
//! - The forges, and a repository's addresses: `forge.rs`.
//! - The Reading a reference becomes: `items.rs`.

use std::fmt;

use crate::forge::Forge;
use crate::forge::Repository;
use crate::forge::is_path_part;

/// The most digits an issue or pull request number has.
const NUMBER_DIGITS: usize = 10;
/// The fewest hex digits git shows of a commit's SHA.
const SHORT_SHA: usize = 7;
/// The hex digits of a whole SHA-1.
const FULL_SHA: usize = 40;

/// What a git reference is.
///
/// Its `Debug` prints nothing it was read from.
pub enum Reference {
    /// A page on a forge, opened as it is.
    Page(Page),
    /// `#123`: an issue or pull request in a repository the user picks.
    Number(u64),
    /// A commit's SHA, on no forge in particular.
    Commit(String),
}

impl fmt::Debug for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reference::Page(page) => f.debug_tuple("Page").field(page).finish(),
            Reference::Number(_) => f.write_str("Number(<redacted>)"),
            Reference::Commit(_) => f.write_str("Commit(<redacted>)"),
        }
    }
}

/// A page on a forge.
///
/// Its `Debug` prints the forge and the thing alone.
pub struct Page {
    pub forge: Forge,
    pub thing: Thing,
    /// The reference as the forge writes it, such as `owner/repo#123` or `group/app!7`.
    pub title: String,
    pub url: String,
}

impl fmt::Debug for Page {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Page")
            .field("forge", &self.forge)
            .field("thing", &self.thing)
            .finish_non_exhaustive()
    }
}

/// What a page on a forge shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Issue,
    PullRequest,
    MergeRequest,
    /// `owner/repo#123` on GitHub or Codeberg, where an issue and a pull request share numbers.
    IssueOrPullRequest,
    Commit,
}

impl Thing {
    /// Its name as the user reads it, at the start of a sentence.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Thing::Issue => "Issue",
            Thing::PullRequest => "Pull request",
            Thing::MergeRequest => "Merge request",
            Thing::IssueOrPullRequest => "Issue or pull request",
            Thing::Commit => "Commit",
        }
    }
}

/// The git reference `text` is, whole but for the whitespace around it. `known` are the
/// repositories of the projects, which say on which forge `group/app#3` is; without one,
/// `owner/repo#3` is on GitHub.
pub fn read<'a>(text: &str, known: impl IntoIterator<Item = &'a Repository>) -> Option<Reference> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    if let Some(digits) = text.strip_prefix('#') {
        return number(digits).map(Reference::Number);
    }
    if text.contains("://") {
        return page(text).map(Reference::Page);
    }
    if let Some((path, digits)) = text.rsplit_once('#') {
        return in_repository(path, digits, known).map(Reference::Page);
    }
    is_commit(text).then(|| Reference::Commit(text.to_owned()))
}

/// An issue or pull request number: digits, not starting with 0.
fn number(digits: &str) -> Option<u64> {
    if digits.is_empty()
        || digits.len() > NUMBER_DIGITS
        || digits.starts_with('0')
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    digits.parse().ok()
}

/// Whether `text` is as much of a commit's SHA as git shows: lowercase hex digits.
fn is_sha(text: &str) -> bool {
    (SHORT_SHA..=FULL_SHA).contains(&text.len()) && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `text` alone is a commit's SHA. It needs a letter and a digit, so a plain number, or
/// a word spelt with the letters a to f, isn't taken for one.
fn is_commit(text: &str) -> bool {
    is_sha(text) && text.bytes().any(|byte| byte.is_ascii_digit()) && text.bytes().any(|byte| byte.is_ascii_lowercase())
}

/// `path#number`, on the forge of the known repository at `path`, else on GitHub.
fn in_repository<'a>(path: &str, digits: &str, known: impl IntoIterator<Item = &'a Repository>) -> Option<Page> {
    let number = number(digits)?;
    if !path.split('/').all(is_path_part) {
        return None;
    }
    // A known repository is written as its remote writes it.
    let repository = match known
        .into_iter()
        .find(|repository| repository.path.eq_ignore_ascii_case(path))
    {
        Some(repository) => repository.clone(),
        None => Repository::new(Forge::GitHub, path)?,
    };
    let forge = repository.forge;
    Some(Page {
        forge,
        thing: match forge {
            Forge::GitLab => Thing::Issue,
            Forge::GitHub | Forge::Codeberg => Thing::IssueOrPullRequest,
        },
        title: format!("{}#{number}", repository.path),
        url: repository.issue(number),
    })
}

/// The page a forge's address shows, if it is an issue's, a pull or merge request's or a
/// commit's. Anything after its number or SHA, such as `/files` or `#issuecomment-1`, is kept
/// in the address and left out of the title.
fn page(url: &str) -> Option<Page> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let (host, path) = rest.split_once('/')?;
    let forge = Forge::from_host(host)?;
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    // GitLab puts `-` between a repository, which may be in subgroups, and its pages.
    let (repository, kind, id) = match forge {
        Forge::GitHub | Forge::Codeberg => (parts.get(..2)?, *parts.get(2)?, *parts.get(3)?),
        Forge::GitLab => {
            let dash = parts.iter().position(|part| *part == "-")?;
            (&parts[..dash], *parts.get(dash + 1)?, *parts.get(dash + 2)?)
        }
    };
    let repository = Repository::new(forge, &repository.join("/"))?;
    let thing = match (forge, kind) {
        (_, "commit") => Thing::Commit,
        (_, "issues") => Thing::Issue,
        (Forge::GitHub, "pull") | (Forge::Codeberg, "pulls") => Thing::PullRequest,
        (Forge::GitLab, "merge_requests") => Thing::MergeRequest,
        _ => return None,
    };
    let title = match thing {
        Thing::Commit if is_sha(id) => format!("{}@{}", repository.path, &id[..SHORT_SHA]),
        Thing::Commit => return None,
        Thing::MergeRequest => format!("{}!{}", repository.path, number(id)?),
        Thing::Issue | Thing::PullRequest | Thing::IssueOrPullRequest => {
            format!("{}#{}", repository.path, number(id)?)
        }
    };
    Some(Page {
        forge,
        thing,
        title,
        url: url.to_owned(),
    })
}

#[cfg(test)]
mod tests;
