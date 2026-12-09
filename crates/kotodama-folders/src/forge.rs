//! The forges the Extension knows, and the repository on one that a project's remote names, read
//! from its git config when the project is found, so that answering the Selected text never
//! reads a file.
//!
//! # Owns
//!
//! - [`Forge`]: GitHub, GitLab and Codeberg, and the addresses of their repositories and issues.
//! - [`Repository`]: a repository on a forge, from a remote's URL in any form git writes one.
//! - [`remote`]: which remote of a git config names the repository, as `gh` picks one.
//!
//! # Not here
//!
//! - Finding the git config of each project: `projects.rs`.
//! - Reading a git reference in the Selected text: `reference.rs`.

/// A forge whose issues, pull requests and commits the Extension opens. They are ordered as a
/// reference to a repository known on more than one picks among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Forge {
    GitHub,
    GitLab,
    Codeberg,
}

impl Forge {
    /// Its name as the user reads it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Forge::GitHub => "GitHub",
            Forge::GitLab => "GitLab",
            Forge::Codeberg => "Codeberg",
        }
    }

    fn host(self) -> &'static str {
        match self {
            Forge::GitHub => "github.com",
            Forge::GitLab => "gitlab.com",
            Forge::Codeberg => "codeberg.org",
        }
    }

    /// The forge at `host`, in any case, with `www.` or as the host of its SSH over port 443.
    #[must_use]
    pub fn from_host(host: &str) -> Option<Forge> {
        let host = host.to_ascii_lowercase();
        match host.strip_prefix("www.").unwrap_or(&host) {
            "github.com" | "ssh.github.com" => Some(Forge::GitHub),
            "gitlab.com" | "altssh.gitlab.com" => Some(Forge::GitLab),
            "codeberg.org" => Some(Forge::Codeberg),
            _ => None,
        }
    }

    /// Whether a repository's path on it has `parts` parts: an owner and a name, or on GitLab
    /// a group, any subgroups and a name.
    fn takes(self, parts: usize) -> bool {
        match self {
            Forge::GitHub | Forge::Codeberg => parts == 2,
            Forge::GitLab => parts >= 2,
        }
    }
}

/// A repository on a forge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub forge: Forge,
    /// Its path on the forge, such as `SuplenC/kotodama`, in the case it was written in.
    pub path: String,
}

impl Repository {
    /// The repository on a forge that a remote's URL names: `git@github.com:o/r.git`,
    /// `https://github.com/o/r`, `ssh://git@github.com/o/r.git` and the other forms git takes.
    /// A user name or a token in the URL is left out. `None` for a remote on no known forge,
    /// a local path, or a path that isn't a repository's.
    #[must_use]
    pub fn from_remote(url: &str) -> Option<Self> {
        let (host, path) = host_and_path(url.trim())?;
        Repository::new(Forge::from_host(host)?, path)
    }

    /// `path` on `forge`, without the slashes around it or a trailing `.git`, if it is a
    /// repository's path there.
    #[must_use]
    pub fn new(forge: Forge, path: &str) -> Option<Self> {
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        let mut parts = 0;
        for part in path.split('/') {
            if !is_path_part(part) {
                return None;
            }
            parts += 1;
        }
        forge.takes(parts).then(|| Repository {
            forge,
            path: path.to_owned(),
        })
    }

    /// Its web page.
    #[must_use]
    pub fn url(&self) -> String {
        format!("https://{}/{}", self.forge.host(), self.path)
    }

    /// The web page of its issue `number`. GitHub and Codeberg take a pull request's number
    /// there too, and redirect to the pull request.
    #[must_use]
    pub fn issue(&self, number: u64) -> String {
        match self.forge {
            Forge::GitLab => format!("{}/-/issues/{number}", self.url()),
            Forge::GitHub | Forge::Codeberg => format!("{}/issues/{number}", self.url()),
        }
    }
}

/// Whether `part` can be one part of a repository's path: what forges allow in an owner's, a
/// group's or a repository's name, never `.` or `..`.
pub(crate) fn is_path_part(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// The host and the path of a remote's URL: `scheme://[user@]host[:port]/path`, or git's
/// scp-like `[user@]host:path`. Only the schemes that reach a forge count; a local path has no
/// host.
fn host_and_path(url: &str) -> Option<(&str, &str)> {
    let (host, path) = if let Some((scheme, rest)) = url.split_once("://") {
        if !REMOTE_SCHEMES.iter().any(|known| scheme.eq_ignore_ascii_case(known)) {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        (host.split_once(':').map_or(host, |(host, _)| host), path)
    } else {
        let (authority, path) = url.split_once(':')?;
        // A colon after a slash is a local path's, as git reads it.
        if authority.contains('/') {
            return None;
        }
        (authority.rsplit_once('@').map_or(authority, |(_, host)| host), path)
    };
    (!host.is_empty()).then_some((host, path))
}

/// The schemes of a remote's URL that can reach a forge.
const REMOTE_SCHEMES: [&str; 6] = ["https", "http", "ssh", "git", "git+ssh", "ssh+git"];

/// The repository on a forge that a git config's remotes name: of the remotes on a forge, the
/// one `gh` would pick, `upstream`, then `github`, then `origin`, then the first.
#[must_use]
pub fn remote(config: &str) -> Option<Repository> {
    let mut best: Option<(u8, Repository)> = None;
    let mut remote_name: Option<&str> = None;
    for line in config.lines() {
        let line = line.trim();
        if let Some(header) = line.strip_prefix('[') {
            remote_name = header.split_once(']').and_then(|(header, _)| remote_section(header));
            continue;
        }
        let Some(name) = remote_name else {
            continue;
        };
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("url") {
            continue;
        }
        let Some(repository) = Repository::from_remote(config_value(value)) else {
            continue;
        };
        let rank = preference(name);
        if best.as_ref().is_none_or(|(best, _)| rank > *best) {
            best = Some((rank, repository));
        }
    }
    best.map(|(_, repository)| repository)
}

/// The remote's name, if `header`, what is between a section's brackets, is `remote "<name>"`.
fn remote_section(header: &str) -> Option<&str> {
    let (section, name) = header.trim().split_once(char::is_whitespace)?;
    if !section.eq_ignore_ascii_case("remote") {
        return None;
    }
    name.trim().strip_prefix('"')?.strip_suffix('"')
}

/// How much `gh` prefers a remote of this name.
fn preference(name: &str) -> u8 {
    match name.to_ascii_lowercase().as_str() {
        "upstream" => 3,
        "github" => 2,
        "origin" => 1,
        _ => 0,
    }
}

/// A config value as git reads it: what is between its quotes, or up to a comment.
fn config_value(value: &str) -> &str {
    let value = value.trim();
    if let Some(quoted) = value.strip_prefix('"') {
        return quoted.split_once('"').map_or(quoted, |(inside, _)| inside);
    }
    value.split(['#', ';']).next().unwrap_or_default().trim()
}

#[cfg(test)]
mod tests;
