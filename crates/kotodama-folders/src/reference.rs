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
    /// A page on a forge.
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
    /// The page's address, built from the forge, the repository and what the title names.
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
/// repositories of the projects, which say on which forge `group/app#3` is: GitHub, then GitLab,
/// then Codeberg when it is on more than one; without one, `owner/repo#3` is on GitHub.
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
/// a word spelt with the letters a to f, isn't taken for one; nor is a number with an exponent,
/// such as `1e10000`.
fn is_commit(text: &str) -> bool {
    is_sha(text)
        && text.bytes().any(|byte| byte.is_ascii_digit())
        && text.bytes().any(|byte| byte.is_ascii_lowercase())
        && !is_exponent(text)
}

/// Whether `text` is digits, one `e` and digits, as a number with an exponent is written.
fn is_exponent(text: &str) -> bool {
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    text.split_once('e')
        .is_some_and(|(mantissa, exponent)| is_digits(mantissa) && is_digits(exponent))
}

/// `path#number`, on the forge of the known repository at `path`, else on GitHub.
fn in_repository<'a>(path: &str, digits: &str, known: impl IntoIterator<Item = &'a Repository>) -> Option<Page> {
    let number = number(digits)?;
    if !path.split('/').all(is_path_part) {
        return None;
    }
    // A known repository is written as its remote writes it. Of one known on several forges,
    // the first forge's, and of its spellings the first, so the projects' order never decides.
    let repository = match known
        .into_iter()
        .filter(|repository| repository.path.eq_ignore_ascii_case(path))
        .min_by(|a, b| a.forge.cmp(&b.forge).then_with(|| a.path.cmp(&b.path)))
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
/// commit's. Its address is built again from what was read, so it opens the page its title
/// names: of what follows the number or SHA, only a request's own tab, such as `/files`, and a
/// plain `#fragment`, such as `#issuecomment-1`, are kept.
fn page(url: &str) -> Option<Page> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let (host, rest) = rest.split_once('/')?;
    let forge = Forge::from_host(host)?;
    let (rest, fragment) = rest
        .split_once('#')
        .map_or((rest, None), |(rest, fragment)| (rest, Some(fragment)));
    let path = rest.split_once('?').map_or(rest, |(path, _)| path);
    let parts: Vec<&str> = path.split('/').collect();
    // GitLab puts `-` between a repository, which may be in subgroups, and its pages.
    let (repository, kind, id, after) = match forge {
        Forge::GitHub | Forge::Codeberg => (parts.get(..2)?, *parts.get(2)?, *parts.get(3)?, parts.get(4..)),
        Forge::GitLab => {
            let dash = parts.iter().position(|part| *part == "-")?;
            (
                &parts[..dash],
                *parts.get(dash + 1)?,
                *parts.get(dash + 2)?,
                parts.get(dash + 3..),
            )
        }
    };
    let repository = Repository::new(forge, &repository.join("/"))?;
    let (thing, kind) = match (forge, kind) {
        (_, "commit") => (Thing::Commit, "commit"),
        (_, "issues") => (Thing::Issue, "issues"),
        (Forge::GitHub, "pull") => (Thing::PullRequest, "pull"),
        (Forge::Codeberg, "pulls") => (Thing::PullRequest, "pulls"),
        (Forge::GitLab, "merge_requests") => (Thing::MergeRequest, "merge_requests"),
        _ => return None,
    };
    let (title, id) = match thing {
        Thing::Commit if is_sha(id) => (format!("{}@{}", repository.path, &id[..SHORT_SHA]), id.to_owned()),
        Thing::Commit => return None,
        Thing::MergeRequest => {
            let number = number(id)?;
            (format!("{}!{number}", repository.path), number.to_string())
        }
        Thing::Issue | Thing::PullRequest | Thing::IssueOrPullRequest => {
            let number = number(id)?;
            (format!("{}#{number}", repository.path), number.to_string())
        }
    };
    let dash = if forge == Forge::GitLab { "/-" } else { "" };
    let mut url = format!("{}{dash}/{kind}/{id}", repository.url());
    if let Some(tab) = tab(forge, thing, after.unwrap_or_default()) {
        url.push('/');
        url.push_str(tab);
    }
    if let Some(fragment) = fragment.filter(|fragment| is_plain_fragment(fragment)) {
        url.push('#');
        url.push_str(fragment);
    }
    Some(Page {
        forge,
        thing,
        title,
        url,
    })
}

/// The tab of a pull or merge request that `after`, the parts of an address's path after its
/// number, names, with a `/` after it at most. Any other path is left out: it isn't the
/// request, and a browser resolves a `..` in it to another repository's page or anywhere on
/// the forge.
fn tab(forge: Forge, thing: Thing, after: &[&str]) -> Option<&'static str> {
    let tabs: &[&'static str] = match (forge, thing) {
        (Forge::GitHub, Thing::PullRequest) => &["files", "commits", "checks"],
        (Forge::Codeberg, Thing::PullRequest) => &["files", "commits"],
        (Forge::GitLab, Thing::MergeRequest) => &["diffs", "commits", "pipelines"],
        _ => return None,
    };
    let ([name] | [name, ""]) = after else {
        return None;
    };
    tabs.iter().copied().find(|tab| *tab == *name)
}

/// Whether `fragment`, what follows an address's `#`, is a plain anchor on the page, such as
/// `issuecomment-1` or `note_3`: letters, digits, `_` and `-`.
fn is_plain_fragment(fragment: &str) -> bool {
    !fragment.is_empty()
        && fragment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests;
