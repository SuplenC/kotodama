//! Drives the Folder source the way the Daemon does: over its stdio, with
//! its home folder in a temporary directory. Commands the Actions run are
//! small scripts that write down how they were started. Needs `git`, which
//! the dev environment provides.

#[path = "support/git.rs"]
mod git;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fmt::Write;
use std::fs;
use std::ops::Deref;
use std::ops::DerefMut;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use kotodama_extension::testing::Spawned;
use kotodama_protocol::*;
use tempfile::TempDir;

use crate::git::repo;

/// Long enough for a change on disk to be noticed and settle.
const WAIT: Duration = Duration::from_secs(5);

/// The Extension is declared first, so it is killed before its home goes.
struct Folders {
    extension: Spawned,
    home: TempDir,
}

impl Deref for Folders {
    type Target = Spawned;
    fn deref(&self) -> &Spawned {
        &self.extension
    }
}

impl DerefMut for Folders {
    fn deref_mut(&mut self) -> &mut Spawned {
        &mut self.extension
    }
}

impl Folders {
    /// Starts the Extension with `home` as its home folder.
    fn start(home: TempDir) -> Self {
        let path = std::env::var_os("PATH").unwrap_or_default();
        Folders::start_with_path(home, &path)
    }

    /// Starts the Extension with `home` as its home folder and `path` as its `PATH`.
    fn start_with_path(home: TempDir, path: &OsStr) -> Self {
        let extension = Spawned::start(
            Command::new(env!("CARGO_BIN_EXE_kotodama-folders"))
                .env("HOME", home.path())
                .env("PATH", path)
                .env("KOTODAMA_LAUNCH_PREFIX", ""),
            WAIT,
        );
        Folders { extension, home }
    }

    /// Starts the Extension and sends it `config`.
    fn configured(home: TempDir, config: &str) -> Self {
        let mut folders = Folders::start(home);
        folders.configure(config);
        folders
    }

    /// Sends `config`, TOML for the `[extensions.folders]` table.
    fn configure(&mut self, config: &str) {
        let table: toml::Table = toml::from_str(config).unwrap();
        self.send(ToExtension::Config(table_from(table)));
    }

    fn path(&self) -> &Path {
        self.home.path()
    }

    /// The Items of the next message, which must be `add_items`, by title.
    fn added(&self) -> BTreeMap<String, Item> {
        self.extension
            .added()
            .into_iter()
            .map(|item| (item.title.clone(), item))
            .collect()
    }

    /// Runs `action` on `item` with `arguments`, and returns the outcome.
    fn run_with(&mut self, item: &Item, action: &str, arguments: &[(&str, &str)]) -> Outcome {
        let arguments = arguments
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect();
        self.start_run(7, action, item.to_ref(), arguments);
        self.outcome(7, |message| matches!(message, FromExtension::JobProgress(_)))
    }

    fn run(&mut self, item: &Item, action: &str) -> Outcome {
        self.run_with(item, action, &[])
    }

    fn job(&self) -> Job {
        match self.recv() {
            FromExtension::JobProgress(job) => job,
            other => panic!("expected job_progress, got {other:?}"),
        }
    }
}

fn table_from(table: toml::Table) -> Table {
    table.into_iter().map(|(key, value)| (key, value_from(value))).collect()
}

fn value_from(value: toml::Value) -> Value {
    match value {
        toml::Value::String(s) => Value::String(s),
        toml::Value::Integer(i) => Value::Integer(i),
        toml::Value::Float(f) => Value::Float(f),
        toml::Value::Boolean(b) => Value::Bool(b),
        toml::Value::Array(values) => Value::Array(values.into_iter().map(value_from).collect()),
        toml::Value::Table(table) => Value::Table(table_from(table)),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
    }
}

/// A home folder, canonical so paths compare equal.
fn home() -> TempDir {
    tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap()
}

fn executable(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A command that writes its working directory and arguments, one per line,
/// to `out`.
fn recorder(dir: &Path, out: &Path) -> PathBuf {
    let path = dir.join("bin/recorder");
    executable(
        &path,
        &format!(
            "#!/bin/sh\n{{ pwd; printf '%s\\n' \"$@\"; }} > '{}.tmp'\nmv '{0}.tmp' '{0}'\n",
            out.display()
        ),
    );
    path
}

/// What the recorder wrote, once it has.
fn recorded(out: &Path) -> Vec<String> {
    let start = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(out) {
            return text.lines().map(str::to_owned).collect();
        }
        assert!(start.elapsed() < WAIT, "nothing ran");
        thread::sleep(Duration::from_millis(20));
    }
}

fn action_ids(item: &Item) -> Vec<&str> {
    item.actions.iter().map(|action| action.id.as_str()).collect()
}

/// `dir` first, then the tests' own `PATH`.
fn path_before(dir: &Path) -> OsString {
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(dir.to_owned()).chain(std::env::split_paths(&inherited))).unwrap()
}

#[test]
fn nothing_is_sent_before_the_config_and_folders_come_from_it() {
    let home = home();
    repo(&home.path().join("Projects/kotodama"));
    let bin = home.path().join("bin");
    executable(&bin.join("lazygit"), "#!/bin/sh\n");
    let mut folders = Folders::start_with_path(home, bin.as_os_str());
    folders.quiet();

    folders.configure(r#"folders = [{ path = "~/Projects", kind = "projects" }]"#);
    let items = folders.added();
    let project = &items["kotodama"];
    let path = folders.path().join("Projects/kotodama");
    assert_eq!(project.id, path.to_string_lossy());
    assert_eq!(project.kind, ItemKind::Project { path: path.clone() });
    assert_eq!(
        project.identity.as_deref(),
        Some(format!("folder:{}", path.display()).as_str())
    );
    assert_eq!(project.subtitle.as_deref(), Some("~/Projects/kotodama"));
    assert_eq!(
        action_ids(project),
        ["open", "shell", "lazygit", "file-manager", "copy-path"]
    );
}

#[test]
fn the_extension_is_usable_only_with_something_in_its_folders() {
    let home = home();
    let mut folders = Folders::configured(home, "");
    let (no_folders, why) = folders.status();

    folders.configure(r#"folders = [{ path = "~/Projects", kind = "projects" }]"#);
    let (empty, empty_why) = folders.status();
    repo(&folders.path().join("Projects/kotodama"));

    assert!(!no_folders);
    assert!(why.is_some_and(|why| why.contains("folders")));
    assert!(!empty);
    assert!(empty_why.is_some_and(|why| why.contains("No projects")));
    assert_eq!(folders.status(), (true, None));
}

#[test]
fn without_lazygit_on_the_path_a_project_has_no_lazygit_action() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let empty = home.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let mut folders = Folders::start_with_path(home, empty.as_os_str());

    folders.configure(r#"folders = [{ path = "~/Projects", kind = "projects" }]"#);
    let project = folders.added()["app"].clone();

    assert_eq!(action_ids(&project), ["open", "shell", "file-manager", "copy-path"]);
    match folders.run(&project, "lazygit") {
        Outcome::Failed { message } => assert!(message.contains("lazygit")),
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn a_lazygit_command_in_the_config_offers_the_action_without_lazygit_on_the_path() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let empty = home.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let mut folders = Folders::start_with_path(home, empty.as_os_str());

    folders.configure(
        r#"
        folders = [{ path = "~/Projects", kind = "projects" }]
        lazygit = ["gitui"]
        "#,
    );

    assert_eq!(
        action_ids(&folders.added()["app"]),
        ["open", "shell", "lazygit", "file-manager", "copy-path"]
    );
}

#[test]
fn by_default_a_project_opens_a_terminal_in_its_folder_through_xdg_terminal_exec() {
    let home = home();
    let bin = home.path().join("bin");
    let out = home.path().join("out");
    let recorder = recorder(home.path(), &out);
    executable(
        &bin.join("xdg-terminal-exec"),
        &format!("#!/bin/sh\nexec '{}' \"$@\"\n", recorder.display()),
    );
    repo(&home.path().join("Projects/app"));
    let path = path_before(&bin);
    let mut folders = Folders::start_with_path(home, &path);
    folders.configure(r#"folders = [{ path = "~/Projects", kind = "projects" }]"#);
    let project = folders.added()["app"].clone();
    let dir = folders.path().join("Projects/app");

    for action in ["open", "shell"] {
        assert_eq!(folders.run(&project, action), Outcome::Close);

        assert_eq!(
            recorded(&out),
            [dir.to_str().unwrap().to_owned(), format!("--dir={}", dir.display())]
        );
        fs::remove_file(&out).unwrap();
    }
}

#[test]
fn by_default_a_script_runs_through_xdg_terminal_exec_and_waits_after_it_exits() {
    let home = home();
    let bin = home.path().join("bin");
    let out = home.path().join("out");
    let shown = home.path().join("shown");
    // The terminal runs its command with nothing to read, so the wait for Enter ends at once, and
    // what the window would show goes to `shown`.
    executable(
        &bin.join("xdg-terminal-exec"),
        &format!(
            "#!/bin/sh\n\"$@\" < /dev/null > '{0}.tmp'\nmv '{0}.tmp' '{0}'\n",
            shown.display()
        ),
    );
    executable(
        &home.path().join("Scripts/greet"),
        &format!(
            "#!/bin/sh\n# kotodama: args=prompt\n{{ pwd; printf '%s\\n' \"$@\"; }} > '{}'\nexit 4\n",
            out.display()
        ),
    );
    let path = path_before(&bin);
    let mut folders = Folders::start_with_path(home, &path);
    folders.configure(r#"folders = [{ path = "~/Scripts", kind = "scripts" }]"#);
    let item = folders.added()["greet"].clone();

    let argument = item.actions[0].arguments[0].name.clone();
    assert_eq!(
        folders.run_with(&item, "run", &[(&argument, "one 'two words'")]),
        Outcome::Close
    );

    assert_eq!(
        recorded(&shown).last().map(String::as_str),
        Some("[Exited with status 4. Press Enter to close.]")
    );
    assert_eq!(
        recorded(&out),
        [folders.path().join("Scripts").to_str().unwrap(), "one", "two words"]
    );
}

#[test]
fn opening_a_project_runs_the_command_with_its_tms_session_in_its_folder() {
    let home = home();
    let out = home.path().join("out");
    let recorder = recorder(home.path(), &out);
    repo(&home.path().join("Projects/kotodama.nvim"));
    let mut folders = Folders::configured(
        home,
        &format!(
            r#"
            folders = [{{ path = "~/Projects", kind = "projects" }}]
            open = ["{}", "-s", "{{session}}", "-c", "{{path}}"]
            "#,
            recorder.display()
        ),
    );
    let project = folders.added()["kotodama.nvim"].clone();

    assert_eq!(folders.run(&project, "open"), Outcome::Close);
    let path = folders.path().join("Projects/kotodama.nvim");
    assert_eq!(
        recorded(&out),
        [
            path.to_str().unwrap(),
            "-s",
            "kotodama_nvim",
            "-c",
            path.to_str().unwrap()
        ]
    );
}

#[test]
fn each_project_action_runs_its_own_command() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let mut config = String::from(r#"folders = [{ path = "~/Projects", kind = "projects" }]"#);
    for key in ["shell", "lazygit", "file_manager", "copy_path"] {
        let recorder = recorder(&home.path().join(key), &home.path().join(format!("{key}.out")));
        write!(
            config,
            "\n{key} = [\"{}\", \"{key}\", \"{{path}}\"]",
            recorder.display()
        )
        .unwrap();
    }
    let mut folders = Folders::configured(home, &config);
    let project = folders.added()["app"].clone();
    let path = folders.path().join("Projects/app");

    for (action, key) in [
        ("shell", "shell"),
        ("lazygit", "lazygit"),
        ("file-manager", "file_manager"),
        ("copy-path", "copy_path"),
    ] {
        assert_eq!(folders.run(&project, action), Outcome::Close);
        assert_eq!(
            recorded(&folders.path().join(format!("{key}.out"))),
            [path.to_str().unwrap(), key, path.to_str().unwrap()]
        );
    }
}

#[test]
fn a_command_that_isnt_installed_fails_with_a_message() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let mut folders = Folders::configured(
        home,
        r#"
        folders = [{ path = "~/Projects", kind = "projects" }]
        open = ["kotodama-no-such-terminal"]
        "#,
    );
    let project = folders.added()["app"].clone();
    match folders.run(&project, "open") {
        Outcome::Failed { message } => assert!(message.contains("kotodama-no-such-terminal")),
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn executable_files_are_scripts_titled_by_their_subfolders() {
    let home = home();
    let scripts = home.path().join("Scripts");
    executable(&scripts.join("backup.sh"), "#!/bin/sh\n");
    executable(&scripts.join("work/deploy.sh"), "#!/bin/sh\n");
    executable(&scripts.join("work/db/vacuum"), "#!/bin/sh\n");
    executable(&scripts.join(".hidden.sh"), "#!/bin/sh\n");
    executable(&scripts.join(".git/hooks/pre-commit"), "#!/bin/sh\n");
    fs::write(scripts.join("notes.txt"), "not executable").unwrap();
    executable(
        &scripts.join("named.sh"),
        "#!/bin/sh\n# kotodama: name=Deploy staging\n",
    );
    executable(&scripts.join("app.desktop"), "[Desktop Entry]\n");

    let folders = Folders::configured(home, r#"folders = [{ path = "~/Scripts", kind = "scripts" }]"#);
    let items = folders.added();
    assert_eq!(
        items.keys().collect::<Vec<_>>(),
        ["Deploy staging", "app", "backup", "work › db › vacuum", "work › deploy"]
    );
    let backup = &items["backup"];
    let path = folders.path().join("Scripts/backup.sh");
    assert_eq!(backup.kind, ItemKind::File { path: path.clone() });
    assert_eq!(
        backup.identity.as_deref(),
        Some(format!("file:{}", path.display()).as_str())
    );
    assert_eq!(backup.subtitle.as_deref(), Some("~/Scripts/backup.sh"));
    assert_eq!(action_ids(backup), ["run", "copy-path"]);
    assert!(backup.actions[0].arguments.is_empty());
    // Found by its file's name too.
    assert_eq!(items["Deploy staging"].keywords, ["named"]);
    // A desktop entry is a file like any other, not the apps Extension's app.
    assert_eq!(
        items["app"].identity.as_deref(),
        Some(format!("file:{}", folders.path().join("Scripts/app.desktop").display()).as_str())
    );
}

#[test]
fn a_script_runs_in_the_terminal_in_its_folder() {
    let home = home();
    let out = home.path().join("out");
    let recorder = recorder(home.path(), &out);
    let script = home.path().join("Scripts/work/backup.sh");
    executable(&script, "#!/bin/sh\n");
    let mut folders = Folders::configured(
        home,
        &format!(
            r#"
            folders = [{{ path = "~/Scripts", kind = "scripts" }}]
            terminal = ["{}", "--hold", "-e"]
            "#,
            recorder.display()
        ),
    );
    let item = folders.added()["work › backup"].clone();

    assert_eq!(folders.run(&item, "run"), Outcome::Close);
    assert_eq!(
        recorded(&out),
        [
            folders.path().join("Scripts/work").to_str().unwrap(),
            "--hold",
            "-e",
            script.to_str().unwrap()
        ]
    );
}

#[test]
fn a_script_that_asks_for_arguments_gets_them_split_as_a_shell_would() {
    let home = home();
    let out = home.path().join("out");
    executable(
        &home.path().join("Scripts/greet"),
        &format!(
            "#!/bin/sh\n# kotodama: args=prompt\nfor arg in \"$@\"; do echo \"$arg\"; done > '{}'\n",
            out.display()
        ),
    );
    // `env` runs the script itself, as a terminal would.
    let mut folders = Folders::configured(
        home,
        r#"
        folders = [{ path = "~/Scripts", kind = "scripts" }]
        terminal = ["env"]
        "#,
    );
    let item = folders.added()["greet"].clone();
    let run = &item.actions[0];
    assert_eq!(run.arguments.len(), 1);
    assert!(!run.arguments[0].optional, "a required Argument opens a form");

    let argument = run.arguments[0].name.clone();
    assert_eq!(
        folders.run_with(&item, "run", &[(&argument, r#"one "two words" 'three'"#)]),
        Outcome::Close
    );
    assert_eq!(recorded(&out), ["one", "two words", "three"]);

    match folders.run_with(&item, "run", &[(&argument, "\"open")]) {
        Outcome::Failed { .. } => {}
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn a_background_script_is_a_job_that_ends_with_its_last_line() {
    let home = home();
    executable(
        &home.path().join("Scripts/ok.sh"),
        "#!/bin/sh\n# kotodama: terminal=false name=Sync\necho working\necho synced 3 files\n",
    );
    executable(
        &home.path().join("Scripts/fail.sh"),
        "#!/bin/sh\n# kotodama: terminal=false\necho oops >&2\nexit 3\n",
    );
    let mut folders = Folders::configured(
        home,
        r#"
        folders = [{ path = "~/Scripts", kind = "scripts" }]
        terminal = ["kotodama-no-such-terminal"]
        "#,
    );
    let items = folders.added();
    assert_eq!(items["Sync"].actions[0].title, "Run in Background");

    folders.send(ToExtension::RunAction {
        invocation: 1,
        action: "run".into(),
        item: items["Sync"].to_ref(),
        arguments: BTreeMap::new(),
    });
    let started = folders.job();
    assert_eq!((started.title.as_str(), started.state), ("Sync", JobState::Running));
    assert!(matches!(
        folders.recv(),
        FromExtension::ActionDone {
            invocation: 1,
            outcome: Outcome::Close
        }
    ));
    let done = folders.job();
    assert_eq!(done.id, started.id);
    assert_eq!(done.state, JobState::Succeeded);
    assert_eq!(done.message.as_deref(), Some("synced 3 files"));

    assert_eq!(folders.run(&items["fail"], "run"), Outcome::Close);
    let failed = folders.job();
    assert_eq!(failed.state, JobState::Failed);
    assert_eq!(failed.message.as_deref(), Some("Exited with status 3: oops"));
}

#[test]
fn new_projects_and_scripts_appear_and_removed_ones_go_without_a_restart() {
    let home = home();
    fs::create_dir_all(home.path().join("Projects/work")).unwrap();
    fs::create_dir_all(home.path().join("Scripts")).unwrap();
    let folders = Folders::configured(
        home,
        r#"
        folders = [
          { path = "~/Projects", kind = "projects", depth = 2 },
          { path = "~/Scripts", kind = "scripts" },
          { path = "~/Later", kind = "scripts" },
        ]
        "#,
    );
    folders.quiet();

    repo(&folders.path().join("Projects/work/api"));
    assert_eq!(folders.added().keys().collect::<Vec<_>>(), ["api"]);

    executable(&folders.path().join("Scripts/tools/backup.sh"), "#!/bin/sh\n");
    assert_eq!(folders.added().keys().collect::<Vec<_>>(), ["tools › backup"]);

    // A header edit renames it.
    executable(
        &folders.path().join("Scripts/tools/backup.sh"),
        "#!/bin/sh\n# kotodama: name=Back up\n",
    );
    assert_eq!(folders.added().keys().collect::<Vec<_>>(), ["tools › Back up"]);

    // A folder that didn't exist yet.
    executable(&folders.path().join("Later/hello"), "#!/bin/sh\n");
    assert_eq!(folders.added().keys().collect::<Vec<_>>(), ["hello"]);

    fs::remove_dir_all(folders.path().join("Projects/work/api")).unwrap();
    assert_eq!(
        folders.removed(),
        [folders.path().join("Projects/work/api").to_string_lossy()]
    );
}

#[test]
fn a_config_without_folders_takes_every_item_away() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let mut folders = Folders::configured(home, r#"folders = [{ path = "~/Projects", kind = "projects" }]"#);
    assert_eq!(folders.added().len(), 1);

    folders.configure("");
    assert_eq!(
        folders.removed(),
        [folders.path().join("Projects/app").to_string_lossy()]
    );
}

/// A home with a fake `xdg-open` that records what it opens in `opened`, and the Extension on it,
/// configured with `~/Projects`.
fn with_opener(home: TempDir) -> (Folders, PathBuf) {
    let bin = home.path().join("bin");
    let out = home.path().join("opened");
    let recorder = recorder(home.path(), &out);
    executable(
        &bin.join("xdg-open"),
        &format!("#!/bin/sh\nexec '{}' \"$@\"\n", recorder.display()),
    );
    let path = path_before(&bin);
    let mut folders = Folders::start_with_path(home, &path);
    folders.configure(r#"folders = [{ path = "~/Projects", kind = "projects" }]"#);
    (folders, out)
}

/// The URL the fake `xdg-open` was given, once it ran; it is ready for the next.
fn opened(out: &Path) -> String {
    let url = recorded(out).last().cloned().unwrap();
    fs::remove_file(out).unwrap();
    url
}

/// A repository at `~/Projects/<name>` with `remotes`, each a name and a URL.
fn repo_with_remotes(home: &Path, name: &str, remotes: &[(&str, &str)]) -> PathBuf {
    let dir = home.join("Projects").join(name);
    repo(&dir);
    for (remote, url) in remotes {
        git::git(&dir, &["remote", "add", remote, url]);
    }
    dir
}

/// Sends `text` as the Selected text of opening `id`, and returns the Readings of the one batch
/// that answers it, which says it is the last.
fn readings(folders: &mut Folders, id: u64, text: &str) -> Vec<Reading> {
    folders.send(ToExtension::SelectedText { id, text: text.into() });
    match folders.recv() {
        FromExtension::Readings {
            selected_text,
            readings,
            done,
        } => {
            assert_eq!(selected_text, id);
            assert!(done, "one batch answers it");
            readings
        }
        other => panic!("expected readings, got {other:?}"),
    }
}

/// The one Reading `text` has, of the sort `git`, whose id holds nothing of the text.
fn reading(folders: &mut Folders, text: &str) -> Item {
    let mut readings = readings(folders, 9, text);
    assert_eq!(readings.len(), 1, "{text:?} has one Reading");
    let reading = readings.remove(0);
    assert_eq!(reading.sort, "git");
    assert!(READING_SORTS.contains(&reading.sort.as_str()));
    let trimmed = text.trim();
    for part in trimmed.split(['/', '#', ':', '.']).filter(|part| part.len() > 1) {
        assert!(!reading.item.id.contains(part), "the id holds {part:?}");
    }
    reading.item
}

fn copied(outcome: Outcome) -> String {
    match outcome {
        Outcome::Copy(Clipboard::Text(text)) => text,
        other => panic!("expected a copy, got {other:?}"),
    }
}

#[test]
fn owner_repo_number_opens_its_issue_on_github_and_copies_its_url() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let (mut folders, out) = with_opener(home);
    folders.added();

    let item = reading(&mut folders, "  SuplenC/kotodama#42\n");

    let url = "https://github.com/SuplenC/kotodama/issues/42";
    assert_eq!(item.kind, ItemKind::Url { url: url.into() });
    assert_eq!(item.title, "SuplenC/kotodama#42");
    assert_eq!(item.subtitle.as_deref(), Some("Issue or pull request on GitHub"));
    assert_eq!(item.identity, None);
    assert_eq!(action_ids(&item), ["open", "copy-url"]);
    assert_eq!(item.actions[0].title, "Open on GitHub");
    assert!(item.keywords.iter().any(|keyword| keyword == "git"));
    assert_eq!(folders.run(&item, "open"), Outcome::Close);
    assert_eq!(opened(&out), url);
    assert_eq!(copied(folders.run(&item, "copy-url")), url);
}

#[test]
fn the_url_of_an_issue_pull_request_or_commit_opens_the_page_it_names() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let (mut folders, out) = with_opener(home);
    folders.added();
    let url = "https://gitlab.com/group/sub/app/-/merge_requests/7#note_1";

    let item = reading(&mut folders, &format!("{url}\n"));

    assert_eq!(item.title, "group/sub/app!7");
    assert_eq!(item.subtitle.as_deref(), Some("Merge request on GitLab"));
    assert_eq!(item.actions[0].title, "Open on GitLab");
    assert_eq!(folders.run(&item, "open"), Outcome::Close);
    assert_eq!(opened(&out), url);
}

#[test]
fn a_url_that_leads_past_its_page_opens_and_copies_the_page_its_row_names() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let (mut folders, out) = with_opener(home);
    folders.added();

    let item = reading(
        &mut folders,
        "https://github.com/o/r/issues/1/../../../../evil/repo/issues/2?x=1",
    );

    let url = "https://github.com/o/r/issues/1";
    assert_eq!(item.title, "o/r#1");
    assert_eq!(item.kind, ItemKind::Url { url: url.into() });
    assert_eq!(folders.run(&item, "open"), Outcome::Close);
    assert_eq!(opened(&out), url);
    assert_eq!(copied(folders.run(&item, "copy-url")), url);
}

#[test]
fn a_bare_commit_sha_searches_github_for_it() {
    let home = home();
    repo(&home.path().join("Projects/app"));
    let (mut folders, out) = with_opener(home);
    folders.added();

    let item = reading(&mut folders, " 0053d5e\n");

    let url = "https://github.com/search?q=0053d5e&type=commits";
    assert_eq!(item.title, "0053d5e");
    assert_eq!(item.kind, ItemKind::Url { url: url.into() });
    assert_eq!(action_ids(&item), ["open", "copy-url"]);
    assert_eq!(item.actions[0].title, "Search on GitHub");
    assert_eq!(folders.run(&item, "open"), Outcome::Close);
    assert_eq!(opened(&out), url);
    assert_eq!(copied(folders.run(&item, "copy-url")), url);
}

#[test]
fn a_bare_number_picks_among_the_projects_on_a_forge_the_one_worked_in_last_first() {
    let home = home();
    let older = repo_with_remotes(home.path(), "older", &[("origin", "git@github.com:me/older.git")]);
    let newer = repo_with_remotes(
        home.path(),
        "newer",
        &[
            ("origin", "git@github.com:me/newer.git"),
            ("upstream", "https://gitlab.com/them/newer.git"),
        ],
    );
    git::git(&newer, &["worktree", "add", "-q", "-b", "side", "../newer-side"]);
    repo_with_remotes(
        home.path(),
        "elsewhere",
        &[("origin", "git@example.com:me/elsewhere.git")],
    );
    repo(&home.path().join("Projects/local"));
    let now = std::time::SystemTime::now();
    let index = |dir: &Path| fs::File::options().write(true).open(dir.join(".git/index")).unwrap();
    index(&older).set_modified(now - Duration::from_secs(3600)).unwrap();
    index(&newer).set_modified(now - Duration::from_secs(60)).unwrap();
    let (mut folders, out) = with_opener(home);
    folders.added();

    let item = reading(&mut folders, "#123");
    assert_eq!(item.kind, ItemKind::Text { text: "#123".into() });
    assert_eq!(item.title, "#123");
    assert_eq!(action_ids(&item), ["choose-repository"]);
    folders.start_run(7, "choose-repository", item.to_ref(), BTreeMap::new());
    let view = match folders.recv() {
        FromExtension::PushView(view) => view,
        other => panic!("expected push_view, got {other:?}"),
    };
    assert_eq!(folders.outcome(7, |_| false), Outcome::KeepOpen);

    let ViewContent::List {
        items, filters_itself, ..
    } = &view.content
    else {
        panic!("expected a list View");
    };
    assert!(!filters_itself);
    assert_eq!(
        items.iter().map(|item| item.title.as_str()).collect::<Vec<_>>(),
        ["them/newer", "me/older"]
    );
    assert_eq!(
        items[0].kind,
        ItemKind::Url {
            url: "https://gitlab.com/them/newer/-/issues/123".into()
        }
    );
    for row in items {
        assert!(!row.id.contains("123"), "a row's id holds the number");
        assert_eq!(action_ids(row), ["open", "copy-url"]);
    }
    folders.start_run(8, "open", items[1].to_ref(), BTreeMap::new());
    assert_eq!(folders.recv(), FromExtension::PopView { view: view.id.clone() });
    assert_eq!(folders.outcome(8, |_| false), Outcome::Close);
    assert_eq!(opened(&out), "https://github.com/me/older/issues/123");
}

#[test]
fn a_bare_number_has_no_reading_without_a_project_on_a_forge() {
    let home = home();
    repo_with_remotes(home.path(), "app", &[("origin", "git@example.com:me/app.git")]);
    let (mut folders, _out) = with_opener(home);
    folders.added();

    assert!(readings(&mut folders, 3, "#123").is_empty());
}

#[test]
fn text_that_is_no_git_reference_is_answered_with_no_reading() {
    let home = home();
    repo_with_remotes(home.path(), "app", &[("origin", "git@github.com:me/app.git")]);
    let (mut folders, _out) = with_opener(home);
    folders.added();

    for (id, text) in [
        (1, "1234567"),
        (2, "deadbeef"),
        (3, "#0"),
        (4, "see #12"),
        (5, "hello"),
        (6, "1e10000"),
    ] {
        assert!(readings(&mut folders, id, text).is_empty(), "{text:?}");
    }
}

#[test]
fn the_patterns_send_only_text_that_is_a_git_reference_on_its_own() {
    let manifest = Manifest::from_toml(include_str!("../manifest.toml")).unwrap();
    let found = kotodamad::discovery::Found::new(manifest, PathBuf::new()).expect("the patterns compile");
    let sent = |text: &str| found.patterns.iter().any(|pattern| pattern.is_match(text));

    for text in [
        "SuplenC/kotodama#42",
        "  g/sub/app#4\n",
        "#123",
        " #1 ",
        "0053d5e",
        "deadbee1",
        "0053d5e6f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6",
        "https://github.com/o/r/issues/5",
        "https://github.com/o/r/pull/6/files",
        "https://github.com/o/r/commit/0053d5e6",
        "https://gitlab.com/g/sub/r/-/merge_requests/8",
        "https://codeberg.org/o/r/pulls/9\n",
        "https://github.com/o/r/issues/5#issuecomment-123",
        "https://github.com/o/r/pull/6/checks?tab=x#top",
        "https://github.com/o/r/pull/6/commits/",
        "https://gitlab.com/g/r/-/merge_requests/8/diffs#note_3",
        "https://codeberg.org/o/r/pulls/9/files",
    ] {
        assert!(sent(text), "{text:?} isn't sent");
    }
    for text in [
        "see SuplenC/kotodama#42",
        "fix #12 now",
        "#0",
        "1234567",
        "deadbeef",
        "a1b2c3",
        "0053D5E6",
        "0053d5e6f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d",
        "0053d5e6f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c60053d5e6f1a2b3c4d5e6f7a8b9c0d1e",
        "commit 0053d5e",
        "https://github.com/o/r",
        "https://example.com/o/r/issues/1",
        "https://github.com/o/r/issues/1/../../../../evil/repo/issues/2",
        "https://github.com/o/r/issues/1/%2e%2e/%2e%2e/%2e%2e/%2e%2e/evil/repo/issues/2",
        "https://github.com/o/r/pull/6/../../../../login/oauth/authorize?client_id=x",
        "https://gitlab.com/g/r/-/issues/1/../../../../../evil/r/-/issues/2",
        "https://codeberg.org/o/r/pulls/9/../../../evil/r/pulls/2",
        "https://github.com/o/r/issues/5/files",
        "https://github.com/o/r/issues/5#a/../../evil",
        "https://github.com@evil.example/o/r/issues/1",
        "https://user@github.com/o/r/issues/1",
        "https://github.com.evil.example/o/r/issues/1",
        "https://evil.example/github.com/o/r/issues/1",
        "https://github.com:443/o/r/issues/1",
        "https://gitlab.com:443/g/r/-/issues/1",
        "https://codeberg.org:443/o/r/issues/1",
        "and/or",
        "The quick brown fox",
    ] {
        assert!(!sent(text), "{text:?} is sent");
    }
}

#[test]
fn the_patterns_send_a_sha_of_7_to_40_hex_digits_with_a_letter_and_a_digit() {
    let manifest = Manifest::from_toml(include_str!("../manifest.toml")).unwrap();
    let found = kotodamad::discovery::Found::new(manifest, PathBuf::new()).expect("the patterns compile");
    let sent = |text: &str| found.patterns.iter().any(|pattern| pattern.is_match(text));

    for length in 1..=80 {
        for split in 0..=length {
            for (first, second) in [("1", "a"), ("a", "1"), ("0", "f")] {
                let text = format!("{}{}", first.repeat(split), second.repeat(length - split));
                let both = split > 0 && split < length;

                assert_eq!(sent(&text), both && (7..=40).contains(&length), "{text:?}");
            }
            if split < length {
                let text = format!("{}1{}", "a".repeat(split), "a".repeat(length - split - 1));

                assert_eq!(sent(&text), length > 1 && (7..=40).contains(&length), "{text:?}");
            }
        }
    }
}
