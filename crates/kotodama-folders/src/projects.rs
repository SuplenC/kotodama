//! Finding projects: the git repositories in the projects folders, with their
//! worktrees and submodules, named as `tms` (jrmoulton/tmux-sessionizer)
//! names its tmux sessions, so the menu and `tms` land in the same ones.
//!
//! `tms`'s rules, from its `repos.rs` and `session.rs`, with `list_worktrees`
//! and `search_submodules` on:
//!
//! - A folder is searched breadth first, down to its depth. A repository stops the search: nothing
//!   inside it is searched.
//! - A repository is a folder with a `.git` entry, or a bare one: a `HEAD` file and `objects` and
//!   `refs` folders.
//! - A linked worktree found by the search is left out; it shows under its repository instead, as
//!   `<repository>#<worktree id>`.
//! - A repository is named after its folder. Names found more than once take as many parent folders
//!   as tell them apart (`to/proj2/test`).
//! - A checked-out submodule is `<repository>>`, then its folder's name.
//! - The tmux session is the name with every `.` made `_`.
//!
//! Each repository's remote on a forge is read from its git config as it is found: one small file
//! per repository and submodule, none per worktree, which shares its repository's. A config that
//! isn't a regular file of UTF-8 text up to [`CONFIG_LIMIT`] names no remote.
//!
//! # Owns
//!
//! - The search of the projects folders, and the folders whose changes can add or remove a project.
//! - Repositories, worktrees and submodules, their names and their remotes on a forge.
//! - The projects on a forge, by when they were last worked in.
//!
//! # Not here
//!
//! - Watching the folders and searching again: `scan.rs`.
//! - Opening a project: `main.rs`, with the commands from `settings.rs`.
//! - Which remote of a git config names the repository: `forge.rs`.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::io::Read;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::forge;
use crate::forge::Forge;
use crate::forge::Repository;

/// A folder to find projects in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectFolder {
    pub path: PathBuf,
    /// How many levels below `path` a repository may be; 0 checks only
    /// `path` itself.
    pub depth: usize,
}

/// One project: a repository, a worktree or a submodule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// What `tms` shows, such as `kotodama`, `kotodama#main` or `app>lib`.
    pub name: String,
    pub path: PathBuf,
    /// The repository on a forge its remote names, if one does.
    pub remote: Option<Repository>,
}

impl Project {
    /// The tmux session name: tmux won't take a `.` in one.
    pub fn session(&self) -> String {
        self.name.replace('.', "_")
    }
}

/// What a search found.
#[derive(Debug, Default)]
pub struct Found {
    pub projects: Vec<Project>,
    /// The folders whose changes can add or remove a project: those searched,
    /// and each repository's own, where worktrees and submodules appear.
    pub dirs: Vec<PathBuf>,
}

/// Finds the projects in `folders`, which are searched together, as `tms`
/// searches its search directories, so a name found in two of them is told
/// apart.
pub fn find(folders: &[ProjectFolder]) -> Found {
    let mut found = Found::default();
    for (name, mut repositories) in search(folders, &mut found) {
        let named: Vec<Project> = if repositories.len() == 1 {
            let (path, remote) = repositories.pop().unwrap_or_default();
            vec![Project { name, path, remote }]
        } else {
            tell_apart(repositories)
        };
        for project in named {
            submodules(&project, &mut found);
            found.projects.push(project);
        }
    }
    found
}

/// A repository's or a worktree's folder, and the repository on a forge its remote names.
type Located = (PathBuf, Option<Repository>);

/// Searches `folders` breadth first for repositories and their worktrees, adding the folders it
/// goes through to `found`. Returns their paths and remotes by name, in the order found, as `tms`
/// groups them before telling equal names apart.
fn search(folders: &[ProjectFolder], found: &mut Found) -> BTreeMap<String, Vec<Located>> {
    let mut seen = HashSet::new();
    let mut by_name: BTreeMap<String, Vec<Located>> = BTreeMap::new();
    let mut queue: VecDeque<(PathBuf, usize)> = folders
        .iter()
        .map(|folder| (folder.path.clone(), folder.depth))
        .collect();
    while let Some((path, depth)) = queue.pop_front() {
        let Ok(entries) = fs::read_dir(&path) else {
            continue;
        };
        let mut names: Vec<(OsString, Kind)> = entries
            .flatten()
            .filter_map(|entry| {
                let kind = match entry.file_type().ok()? {
                    kind if kind.is_dir() => Kind::Dir,
                    kind if kind.is_file() => Kind::File,
                    _ => Kind::Other,
                };
                Some((entry.file_name(), kind))
            })
            .collect();
        names.sort();
        if let Some(git_dir) = git_dir(&path, &names) {
            found.dirs.push(path.clone());
            if !seen.insert(path.clone()) || is_linked_worktree(&path, &git_dir) {
                continue;
            }
            let Some(name) = path.file_name() else {
                continue;
            };
            let name = name.to_string_lossy().into_owned();
            let remote = remote(&git_dir);
            for (id, worktree) in worktrees(&git_dir) {
                found.dirs.push(worktree.clone());
                by_name
                    .entry(format!("{name}#{id}"))
                    .or_default()
                    .push((worktree, remote.clone()));
            }
            by_name.entry(name).or_default().push((path, remote));
            continue;
        }
        found.dirs.push(path.clone());
        if depth == 0 {
            continue;
        }
        for (name, kind) in names {
            let child = path.join(name);
            // A link to a folder is searched, as `tms` follows links; the
            // depth bounds a loop.
            if kind == Kind::Dir || (kind == Kind::Other && child.is_dir()) {
                queue.push_back((child, depth - 1));
            }
        }
    }
    by_name
}

/// What a folder entry is, without following a link.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Dir,
    File,
    Other,
}

/// Whether `path`, whose entries are `names`, is a repository, as `tms`
/// tells, and if so its git dir: the one its `.git` names, or for a bare one
/// the folder itself.
fn git_dir(path: &Path, names: &[(OsString, Kind)]) -> Option<PathBuf> {
    if names.iter().any(|(name, _)| name == ".git") {
        return Some(dot_git(path));
    }
    let has = |want: &str, kind: Kind| names.iter().any(|(name, k)| name == want && *k == kind);
    (has("HEAD", Kind::File) && has("objects", Kind::Dir) && has("refs", Kind::Dir)).then(|| path.to_owned())
}

/// The most of a git config read for its remotes. Git writes a few lines for each remote and each
/// branch it tracks, so a config takes this much only with thousands of them; anything bigger is
/// left unread rather than held in memory during a scan.
const CONFIG_LIMIT: u64 = 256 * 1024;

/// The repository on a forge that the remotes in the git config of `git_dir` name.
fn remote(git_dir: &Path) -> Option<Repository> {
    forge::remote(&read_config(&git_dir.join("config"))?)
}

/// The git config at `path`, if it is a regular file of UTF-8 text no bigger than
/// [`CONFIG_LIMIT`]. Opening a FIFO waits for a writer and a device may never end, either of which
/// would hold up the scan, so only a regular file is opened.
fn read_config(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > CONFIG_LIMIT {
        return None;
    }
    let mut text = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(CONFIG_LIMIT + 1)
        .read_to_end(&mut text)
        .ok()?;
    // A file that grew since it was looked at is as big as one that was.
    if text.len() as u64 > CONFIG_LIMIT {
        return None;
    }
    String::from_utf8(text).ok()
}

/// The git dir a repository's `.git` names: the folder itself, or the one a
/// `gitdir:` file points at.
fn dot_git(path: &Path) -> PathBuf {
    let dot_git = path.join(".git");
    match fs::read_to_string(&dot_git) {
        Ok(text) => match text.lines().next().and_then(|line| line.strip_prefix("gitdir:")) {
            Some(target) => normalize(&path.join(target.trim())),
            None => dot_git,
        },
        Err(_) => dot_git,
    }
}

/// A linked worktree's `.git` is a file naming a git dir with a `commondir`,
/// which leads back to its repository's. A submodule's, or one pointing at a
/// bare repository, has none.
fn is_linked_worktree(path: &Path, git_dir: &Path) -> bool {
    path.join(".git").is_file() && git_dir.join("commondir").is_file()
}

/// The worktrees of the repository whose git dir is `git_dir`, by id, in id
/// order. One whose folder is gone is left out.
fn worktrees(git_dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(git_dir.join("worktrees")) else {
        return Vec::new();
    };
    let mut worktrees: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let private = entry.path();
            let named = fs::read_to_string(private.join("gitdir")).ok()?;
            // `gitdir` names the worktree's `.git` file, absolute or relative
            // to the worktree's private git dir.
            let dot_git = normalize(&private.join(named.trim()));
            let worktree = dot_git.parent()?.to_owned();
            worktree
                .join(".git")
                .exists()
                .then(|| (entry.file_name().to_string_lossy().into_owned(), worktree))
        })
        .collect();
    worktrees.sort();
    worktrees
}

/// Names equal names apart as `tms`'s `deduplicate_sessions` does, so the
/// sessions match even where its rule is odd: every name takes the same
/// number of folders, enough to tell apart the pair that needs most, as
/// `tms` counts it.
fn tell_apart(mut paths: Vec<Located>) -> Vec<Project> {
    let mut depth = 1;
    let mut popped = Vec::with_capacity(paths.len());
    while let Some((current, remote)) = paths.pop() {
        let mut current_depth = 1;
        let mut equal = true;
        while equal {
            equal = false;
            if let Some(part) = current.iter().rev().nth(current_depth) {
                for (other, _) in &paths {
                    if other.iter().rev().nth(current_depth) == Some(part) {
                        current_depth += 1;
                        equal = true;
                        break;
                    }
                }
            }
        }
        depth = depth.max(current_depth);
        popped.push((current, remote));
    }
    popped
        .into_iter()
        .map(|(path, remote)| {
            let mut parts: Vec<String> = path
                .iter()
                .rev()
                .take(depth + 1)
                .map(|part| part.to_string_lossy().into_owned())
                .collect();
            parts.reverse();
            Project {
                name: parts.join("/"),
                path,
                remote,
            }
        })
        .collect()
}

/// Adds the checked-out submodules of `project`, and theirs, named after it.
fn submodules(project: &Project, found: &mut Found) {
    let Ok(text) = fs::read_to_string(project.path.join(".gitmodules")) else {
        return;
    };
    for path in submodule_paths(&text) {
        let path = project.path.join(path);
        found.dirs.push(path.clone());
        if !path.join(".git").exists() {
            continue;
        }
        let Some(folder) = path.file_name() else {
            continue;
        };
        let submodule = Project {
            name: format!("{}>{}", project.name, folder.to_string_lossy()),
            remote: remote(&dot_git(&path)),
            path,
        };
        submodules(&submodule, found);
        found.projects.push(submodule);
    }
}

/// The `path`s in a `.gitmodules` file.
fn submodule_paths(text: &str) -> Vec<&str> {
    let mut paths = Vec::new();
    let mut in_submodule = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_submodule = line.starts_with("[submodule");
            continue;
        }
        if !in_submodule {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("path")
        {
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .unwrap_or(value);
            if !value.is_empty() {
                paths.push(value);
            }
        }
    }
    paths
}

/// The projects on a forge, one for each repository, the one worked in last first, by
/// `last_work`, such as [`last_work`]. Of the projects of one repository, such as its worktrees,
/// the one worked in last stands for it.
#[must_use]
pub fn by_last_work<'a>(
    projects: impl IntoIterator<Item = &'a Project>,
    last_work: impl Fn(&Path) -> Option<SystemTime>,
) -> Vec<(&'a Repository, &'a Project)> {
    let mut by_repository: HashMap<(Forge, String), (Option<SystemTime>, &Repository, &Project)> = HashMap::new();
    for project in projects {
        let Some(repository) = &project.remote else {
            continue;
        };
        let worked = last_work(&project.path);
        let key = (repository.forge, repository.path.to_ascii_lowercase());
        match by_repository.get_mut(&key) {
            Some(best) if best.0 >= worked => {}
            Some(best) => *best = (worked, repository, project),
            None => {
                by_repository.insert(key, (worked, repository, project));
            }
        }
    }
    let mut found: Vec<_> = by_repository.into_values().collect();
    // Never worked in, as a bare repository, is last; then by path, so the order is the same
    // every time.
    found.sort_by(|(a_worked, a, _), (b_worked, b, _)| b_worked.cmp(a_worked).then_with(|| a.path.cmp(&b.path)));
    found
        .into_iter()
        .map(|(_, repository, project)| (repository, project))
        .collect()
}

/// When git last wrote the index of the project at `path`, which a commit, a checkout or a status
/// in it does: in `.git`, in the git dir a `.git` file names for a worktree or a submodule, or in
/// a bare repository itself. A project with a `.git` has its index there, never in its working
/// tree, where `index` is the user's own. It looks at up to three files on the project's disk,
/// so it runs off the protocol loop: `recency.rs`.
#[must_use]
pub fn last_work(path: &Path) -> Option<SystemTime> {
    let modified = |index: PathBuf| fs::metadata(index).and_then(|metadata| metadata.modified()).ok();
    let git = path.join(".git");
    match fs::metadata(&git) {
        Ok(metadata) if metadata.is_dir() => modified(git.join("index")),
        Ok(_) => modified(dot_git(path).join("index")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => modified(path.join("index")),
        Err(_) => None,
    }
}

/// `path` without `.` and with each `..` taking the folder before it, as
/// git resolves a relative `gitdir`.
fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

#[cfg(test)]
mod tests;
