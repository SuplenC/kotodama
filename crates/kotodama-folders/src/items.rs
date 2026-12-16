//! The Items projects and scripts become, the Reading of a git reference in the Selected text,
//! the View that asks which repository a bare `#123` is in, and the ids of their Actions.
//!
//! # Owns
//!
//! - Each Item's id, identity, title, subtitle, keywords and Actions.
//!
//! # Not here
//!
//! - What an Action runs: `main.rs`, with the commands from `settings.rs`.
//! - Finding the projects and scripts: `projects.rs` and `scripts.rs`.
//! - Reading a git reference: `reference.rs`.

use std::path::Path;

use kotodama_protocol::Action;
use kotodama_protocol::Argument;
use kotodama_protocol::Item;
use kotodama_protocol::ItemKind;
use kotodama_protocol::Reading;
use kotodama_protocol::View;
use kotodama_protocol::ViewContent;

use crate::forge::Forge;
use crate::forge::Repository;
use crate::projects::Project;
use crate::reference::Page;
use crate::reference::Reference;
use crate::reference::Thing;
use crate::scripts::Script;
use crate::settings::Settings;

/// A project's primary Action: a terminal in its folder, or what the config opens instead.
pub const OPEN: &str = "open";
/// A terminal in a project's folder.
pub const SHELL: &str = "shell";
/// Lazygit on a project, offered when lazygit is there to run.
pub const LAZYGIT: &str = "lazygit";
/// The file manager on a project's folder.
pub const FILE_MANAGER: &str = "file-manager";
/// A project's or a script's path to the clipboard.
pub const COPY_PATH: &str = "copy-path";
/// A script's primary Action.
pub const RUN: &str = "run";
/// The Argument a script with `args=prompt` asks for.
pub const ARGUMENTS: &str = "Arguments";
/// A git reference's URL to the clipboard.
pub const COPY_URL: &str = "copy-url";
/// A bare `#123`'s primary Action: the View of the repositories it may be in.
pub const CHOOSE_REPOSITORY: &str = "choose-repository";

/// The id of the Reading of a git reference. The Selected text is one reference at most, and the
/// id of a project or a script is an absolute path, so no other Item has it; nor does it hold
/// anything of the text.
pub const READING: &str = "git-reference";
/// The sort of [`READING`], as the protocol's `READING_SORTS` names it.
const SORT: &str = "git";
/// The View that asks which repository a bare `#123` is in.
pub const REPOSITORIES: &str = "repositories";
/// The start of the id of a row of [`REPOSITORIES`], which the repository's address ends.
pub const REPOSITORY_ROW: &str = "repository:";
/// What a git reference opens in.
const BROWSER_ICON: &str = "web-browser";

/// An Item's id: its path, which no other project or script has.
pub fn id(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `path` with the home folder shown as `~`.
fn shown(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.to_string_lossy()),
        None => path.to_string_lossy().into_owned(),
    }
}

/// The Item of a project, `home` shown as `~` in its subtitle, with the Actions `settings` offer.
pub fn project(project: &Project, home: Option<&Path>, settings: &Settings) -> Item {
    let mut actions = vec![Action::new(OPEN, "Open"), Action::new(SHELL, "Open Terminal Here")];
    if settings.lazygit.is_some() {
        actions.push(Action::new(LAZYGIT, "Open in Lazygit"));
    }
    actions.push(Action::new(FILE_MANAGER, "Open in File Manager"));
    actions.push(Action::new(COPY_PATH, "Copy Path"));
    Item {
        id: id(&project.path),
        kind: ItemKind::Project {
            path: project.path.clone(),
        },
        // The folder, as any Extension that lists it names it.
        identity: Some(format!("folder:{}", project.path.to_string_lossy())),
        title: project.name.clone(),
        subtitle: Some(shown(&project.path, home)),
        icon: Some("folder".to_owned()),
        names: Vec::new(),
        keywords: Vec::new(),
        hidden: false,
        app_only: false,
        weak_keywords: Vec::new(),
        yields: false,
        actions,
    }
}

/// The Item of a script, `home` shown as `~` in its subtitle. It asks for arguments when its
/// header says so.
pub fn script(script: &Script, home: Option<&Path>) -> Item {
    // A `.desktop` file is a file here too: the app the apps Extension offers is a different
    // thing.
    let identity = format!("file:{}", script.path.to_string_lossy());
    let arguments = if script.header.prompt {
        vec![Argument::new(ARGUMENTS)]
    } else {
        Vec::new()
    };
    let run = if script.header.terminal {
        "Run in Terminal"
    } else {
        "Run in Background"
    };
    Item {
        id: id(&script.path),
        kind: ItemKind::File {
            path: script.path.clone(),
        },
        identity: Some(identity),
        title: script.title(),
        subtitle: Some(shown(&script.path, home)),
        icon: Some("utilities-terminal".to_owned()),
        names: Vec::new(),
        hidden: false,
        app_only: false,
        weak_keywords: Vec::new(),
        yields: false,
        // Found by its file's name when its header renames it.
        keywords: if script.header.name.is_some() {
            vec![script.stem.clone()]
        } else {
            Vec::new()
        },
        actions: vec![
            Action::new(RUN, run).arguments(arguments),
            Action::new(COPY_PATH, "Copy Path"),
        ],
    }
}

/// The Reading of a git reference: Enter opens it, or asks which repository a bare `#123` is in.
/// It has no identity, so nothing of it is kept by the History.
#[must_use]
pub fn reading(reference: &Reference) -> Reading {
    let item = match reference {
        Reference::Page(page) => opened(page),
        Reference::Number(number) => {
            let text = format!("#{number}");
            reference_item(
                ItemKind::Text { text: text.clone() },
                text,
                "Issue or pull request in one of the projects",
                &["issue", "pull"],
                vec![Action::new(CHOOSE_REPOSITORY, "Choose Repository")],
            )
        }
        Reference::Commit(sha) => {
            // GitHub's search for commits finds a SHA in any public repository.
            let url = format!("https://github.com/search?q={sha}&type=commits");
            reference_item(
                ItemKind::Url { url },
                sha.clone(),
                "Commit, searched for on GitHub",
                &["commit", "github"],
                vec![Action::new(OPEN, "Search on GitHub"), Action::new(COPY_URL, "Copy URL")],
            )
        }
    };
    Reading {
        item,
        sort: SORT.to_owned(),
    }
}

/// The Item of a page on a forge, which Enter opens.
fn opened(page: &Page) -> Item {
    let words: &[&str] = match page.thing {
        Thing::Issue => &["issue"],
        Thing::PullRequest => &["pull"],
        Thing::MergeRequest => &["merge"],
        Thing::IssueOrPullRequest => &["issue", "pull"],
        Thing::Commit => &["commit"],
    };
    let mut keywords = vec![forge_word(page.forge)];
    keywords.extend_from_slice(words);
    reference_item(
        ItemKind::Url { url: page.url.clone() },
        page.title.clone(),
        &format!("{} on {}", page.thing.name(), page.forge.name()),
        &keywords,
        vec![
            Action::new(OPEN, format!("Open on {}", page.forge.name())),
            Action::new(COPY_URL, "Copy URL"),
        ],
    )
}

fn forge_word(forge: Forge) -> &'static str {
    match forge {
        Forge::GitHub => "github",
        Forge::GitLab => "gitlab",
        Forge::Codeberg => "codeberg",
    }
}

/// The Item of a Reading, found by `git` and `keywords` once the user types.
fn reference_item(kind: ItemKind, title: String, subtitle: &str, keywords: &[&str], actions: Vec<Action>) -> Item {
    Item {
        id: READING.to_owned(),
        kind,
        identity: None,
        title,
        subtitle: Some(subtitle.to_owned()),
        icon: Some(BROWSER_ICON.to_owned()),
        names: Vec::new(),
        keywords: std::iter::once("git")
            .chain(keywords.iter().copied())
            .map(str::to_owned)
            .collect(),
        hidden: false,
        app_only: false,
        weak_keywords: Vec::new(),
        yields: false,
        actions,
    }
}

/// The View that asks which of `repositories` the issue or pull request `number` is in, in
/// their order, each with the project that stands for it.
#[must_use]
pub fn repositories(number: u64, repositories: &[(&Repository, &Project)]) -> View {
    let items = repositories
        .iter()
        .map(|(repository, project)| Item {
            id: format!("{REPOSITORY_ROW}{}", repository.url()),
            kind: ItemKind::Url {
                url: repository.issue(number),
            },
            identity: None,
            title: repository.path.clone(),
            subtitle: Some(format!("{} · {}", repository.forge.name(), project.name)),
            icon: Some("folder".to_owned()),
            names: Vec::new(),
            keywords: vec![project.name.clone()],
            hidden: false,
            app_only: false,
            weak_keywords: Vec::new(),
            yields: false,
            actions: vec![
                Action::new(OPEN, format!("Open on {}", repository.forge.name())),
                Action::new(COPY_URL, "Copy URL"),
            ],
        })
        .collect();
    View {
        id: REPOSITORIES.to_owned(),
        title: format!("#{number} in"),
        content: ViewContent::List {
            items,
            filters_itself: false,
            filter: String::new(),
        },
    }
}
