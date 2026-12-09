//! Drives the web search Extension the way the Daemon does, over its stdio.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::process::Stdio;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;

use kotodama_extension::testing::Spawned;
use kotodama_protocol::*;

const WAIT: Duration = Duration::from_secs(10);

/// Starts the Extension with `path` first on its `PATH`, and sends it
/// `config`.
fn start(config: &str, path: &Path) -> Spawned {
    start_in(config, path, &[])
}

/// Starts the Extension as [`start`] does, with `env` set too.
fn start_in(config: &str, path: &Path, env: &[(&str, &str)]) -> Spawned {
    start_with(config, &mut command(path, env))
}

/// Starts the Extension as [`start`] does, keeping what it logs for [`log`].
fn start_logged(config: &str, path: &Path) -> Spawned {
    start_with(config, command(path, &[]).stderr(Stdio::piped()))
}

/// The Extension's command, with `path` first on its `PATH` and `env` set. It starts what it
/// opens as its own child, never as a service of the session, so the fake `xdg-open` on `path`
/// is what runs.
fn command(path: &Path, env: &[(&str, &str)]) -> Command {
    let search = std::env::var("PATH").unwrap_or_default();
    let mut command = Command::new(env!("CARGO_BIN_EXE_kotodama-web-search"));
    command
        .env("PATH", format!("{}:{search}", path.display()))
        .env("KOTODAMA_LAUNCH_PREFIX", "")
        .env_remove("KOTODAMA_LAUNCH_AS_SERVICE")
        .env_remove("LANGUAGE")
        .envs(env.iter().copied());
    command
}

fn start_with(config: &str, command: &mut Command) -> Spawned {
    let mut web = Spawned::start(command, WAIT);
    web.send(ToExtension::Config(toml::from_str(config).expect("parse the config")));
    web
}

/// What the Extension logged, once it has exited.
fn log(mut web: Spawned) -> String {
    web.hang_up();
    let mut stderr = String::new();
    web.child
        .stderr
        .take()
        .expect("stderr is piped")
        .read_to_string(&mut stderr)
        .expect("read the log");
    stderr
}

fn ask(web: &mut Spawned, id: u64, query: &str) -> Vec<LiveResult> {
    web.send(ToExtension::LiveQuery {
        id,
        query: query.into(),
        prefix: None,
    });
    match web.recv() {
        FromExtension::LiveResults {
            live_query,
            results,
            done: true,
        } if live_query == id => results,
        other => panic!("expected live_results for {id}, got {other:?}"),
    }
}

/// Makes `path` a named pipe, and reads it on a thread: what a program
/// writes there arrives whole, once it closes the pipe. A plain file can be
/// read between the shell creating it and writing to it.
fn written(path: &Path) -> Receiver<String> {
    let made = Command::new("mkfifo").arg(path).status().expect("run mkfifo");
    assert!(made.success(), "mkfifo {}", path.display());
    let (sender, receiver) = mpsc::channel();
    let path = path.to_owned();
    thread::spawn(move || {
        let _ = sender.send(fs::read_to_string(path).expect("read the pipe"));
    });
    receiver
}

fn titles(results: &[LiveResult]) -> Vec<&str> {
    results.iter().map(|r| r.item.title.as_str()).collect()
}

#[test]
fn a_query_is_answered_with_a_search_of_each_default_engine() {
    let dir = tempfile::tempdir().unwrap();
    let mut web = start("", dir.path());
    let results = ask(&mut web, 1, "rust book");
    assert_eq!(
        titles(&results),
        [
            "Search DuckDuckGo for rust book",
            "Search Google for rust book",
            "Search Wikipedia for rust book"
        ]
    );
    assert!(results.iter().all(|r| !r.answer && r.item.kind.name() == "url"));
}

#[test]
fn engines_come_from_the_config_and_an_address_comes_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut web = start(
        r#"engines = [{ name = "Crates", url = "https://crates.io/search?q={query}" }]"#,
        dir.path(),
    );
    let results = ask(&mut web, 7, "crates.io");
    assert_eq!(titles(&results), ["Open crates.io", "Search Crates for crates.io"]);
    assert!(results[0].answer);
    assert_eq!(
        results[1].item.kind,
        ItemKind::Url {
            url: "https://crates.io/search?q=crates.io".into()
        }
    );
}

#[test]
fn opening_a_row_runs_xdg_open_on_its_url() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("opened");
    let opener = dir.path().join("xdg-open");
    fs::write(
        &opener,
        format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\n", out.display()),
    )
    .unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
    let given = written(&out);
    let mut web = start("", dir.path());
    let row = ask(&mut web, 1, "żółw & co").remove(0).item;

    web.start_run(2, "open", row.to_ref(), BTreeMap::default());
    assert_eq!(web.outcome(2, |_| false), Outcome::Close);
    assert_eq!(
        given.recv_timeout(WAIT).expect("xdg-open ran"),
        "https://duckduckgo.com/?q=%C5%BC%C3%B3%C5%82w%20%26%20co\n"
    );

    web.start_run(3, "copy", row.to_ref(), BTreeMap::default());
    assert!(matches!(web.outcome(3, |_| false), Outcome::Failed { .. }));
}

#[test]
fn the_manifest_declares_a_fallback_that_may_answer() {
    let manifest = Manifest::from_toml(include_str!("../manifest.toml")).unwrap();
    assert_eq!(manifest.name, "web-search");
    let live = manifest.live_query.unwrap();
    assert!(live.fallback);
    assert_eq!(live.debounce_ms, 0);
}

/// Sends `text` as the Selected text of opening `id`, and returns the
/// Readings of the one batch that answers it, marked done.
fn read(web: &mut Spawned, id: u64, text: &str) -> Vec<Reading> {
    web.send(ToExtension::SelectedText { id, text: text.into() });
    match web.recv() {
        FromExtension::Readings {
            selected_text,
            readings,
            done: true,
        } if selected_text == id => readings,
        other => panic!("expected readings for {id}, got {other:?}"),
    }
}

/// Puts a fake `xdg-open` in `dir`, which writes its arguments to `opened`
/// there.
fn fake_opener(dir: &Path) {
    let opener = dir.join("xdg-open");
    fs::write(
        &opener,
        format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\n", dir.join("opened").display()),
    )
    .unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs `action` on `item` as `invocation`, and returns what the fake
/// `xdg-open` in `dir` was given.
fn open(web: &mut Spawned, dir: &Path, invocation: u64, action: &str, item: ItemRef) -> String {
    let out = dir.join("opened");
    let _ = fs::remove_file(&out);
    let given = written(&out);

    web.start_run(invocation, action, item, BTreeMap::default());

    assert_eq!(web.outcome(invocation, |_| false), Outcome::Close);
    given.recv_timeout(WAIT).expect("xdg-open ran")
}

fn plain_row(text: &str) -> ItemRef {
    ItemRef {
        id: "selected-text".into(),
        kind: ItemKind::Text { text: text.into() },
    }
}

#[test]
fn the_selected_text_is_read_as_a_link_an_email_or_a_path() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.md");
    fs::write(&file, "").unwrap();
    let mut web = start("", dir.path());

    let link = read(&mut web, 1, "example.com");
    let email = read(&mut web, 2, "me@example.com");
    let path = read(&mut web, 3, file.to_str().unwrap());

    assert_eq!(link.len(), 1);
    assert_eq!(
        (link[0].sort.as_str(), link[0].item.title.as_str()),
        ("link", "Open example.com")
    );
    assert_eq!(email.len(), 1);
    assert_eq!(email[0].sort, "email");
    assert_eq!(
        email[0].item.kind,
        ItemKind::Url {
            url: "mailto:me@example.com".into()
        }
    );
    assert_eq!(path.len(), 1);
    assert_eq!(path[0].sort, "path");
    assert_eq!(path[0].item.kind, ItemKind::File { path: file });
}

#[test]
fn a_path_from_home_is_read_in_the_home_directory() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("plan.txt"), "").unwrap();
    let home = dir.path().to_str().unwrap();
    let mut web = start_in("", dir.path(), &[("HOME", home)]);

    let readings = read(&mut web, 1, "~/plan.txt");

    assert_eq!(readings.len(), 1);
    assert_eq!(
        readings[0].item.kind,
        ItemKind::File {
            path: dir.path().join("plan.txt")
        }
    );
}

#[test]
fn text_that_is_no_link_email_or_path_is_answered_done_with_no_readings() {
    let dir = tempfile::tempdir().unwrap();
    let mut web = start("", dir.path());

    assert!(read(&mut web, 1, "main.rs").is_empty());
    assert!(read(&mut web, 2, &dir.path().join("missing").display().to_string()).is_empty());
}

#[test]
fn enter_on_a_reading_opens_it_and_its_second_action_copies_it() {
    let dir = tempfile::tempdir().unwrap();
    fake_opener(dir.path());
    let mut web = start("", dir.path());
    let link = read(&mut web, 1, "  example.com/żółw\n").remove(0).item;
    let email = read(&mut web, 2, "mailto:me@example.com").remove(0).item;

    let opened = open(&mut web, dir.path(), 3, "open", link.to_ref());
    web.start_run(4, link.actions[1].id.as_str(), link.to_ref(), BTreeMap::default());
    let copied = web.outcome(4, |_| false);
    web.start_run(5, email.actions[1].id.as_str(), email.to_ref(), BTreeMap::default());
    let copied_email = web.outcome(5, |_| false);

    assert_eq!(opened, "https://example.com/żółw\n");
    assert_eq!(
        copied,
        Outcome::Copy(Clipboard::Text("https://example.com/żółw".into()))
    );
    assert_eq!(copied_email, Outcome::Copy(Clipboard::Text("me@example.com".into())));
}

#[test]
fn the_actions_on_text_open_a_search_a_translation_and_a_definition() {
    let dir = tempfile::tempdir().unwrap();
    fake_opener(dir.path());
    let mut web = start_in("", dir.path(), &[("LC_ALL", ""), ("LC_MESSAGES", "pl_PL.UTF-8")]);

    let searched = open(&mut web, dir.path(), 1, "search", plain_row("tom & jerry"));
    let translated = open(&mut web, dir.path(), 2, "translate", plain_row("żółw"));
    let defined = open(&mut web, dir.path(), 3, "define", plain_row("serendipity"));

    assert_eq!(searched, "https://duckduckgo.com/?q=tom%20%26%20jerry\n");
    assert_eq!(
        translated,
        "https://translate.google.com/?sl=auto&tl=pl&text=%C5%BC%C3%B3%C5%82w&op=translate\n"
    );
    assert_eq!(defined, "https://pl.wiktionary.org/w/index.php?search=serendipity\n");
}

#[test]
fn the_actions_on_text_take_their_pages_from_the_config() {
    let dir = tempfile::tempdir().unwrap();
    fake_opener(dir.path());
    let config = r#"
        engines = [{ name = "Kagi", url = "https://kagi.com/search?q={query}" }]
        translate = "https://www.deepl.com/translator#auto/{language}/{query}"
        define = "https://www.dictionary.com/browse/{query}"
    "#;
    let mut web = start_in(config, dir.path(), &[("LC_ALL", "C"), ("LANG", "de_DE.UTF-8")]);

    let searched = open(&mut web, dir.path(), 1, "search", plain_row("x y"));
    let translated = open(&mut web, dir.path(), 2, "translate", plain_row("x y"));
    let defined = open(&mut web, dir.path(), 3, "define", plain_row("x y"));

    assert_eq!(searched, "https://kagi.com/search?q=x%20y\n");
    assert_eq!(translated, "https://www.deepl.com/translator#auto/en/x%20y\n");
    assert_eq!(defined, "https://www.dictionary.com/browse/x%20y\n");
}

#[test]
fn search_on_text_with_no_engine_fails_without_the_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut web = start("engines = []", dir.path());

    web.start_run(1, "search", plain_row("a secret"), BTreeMap::default());

    match web.outcome(1, |_| false) {
        Outcome::Failed { message } => assert!(!message.contains("secret"), "{message}"),
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn the_manifest_offers_search_translate_and_define_on_text_by_their_keywords() {
    let manifest = Manifest::from_toml(include_str!("../manifest.toml")).unwrap();
    let text = KindName::new("text").unwrap();

    let offered: Vec<(&str, &[String])> = manifest
        .contributed_actions
        .iter()
        .filter(|offered| offered.to == ContributedTo::Kind(text.clone()))
        .map(|offered| (offered.action.id.as_str(), offered.action.keywords.as_slice()))
        .collect();

    assert_eq!(
        offered.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        ["search", "translate", "define"]
    );
    for (id, keywords) in offered {
        assert!(keywords.iter().any(|keyword| keyword == id), "{id}: {keywords:?}");
    }
    assert!(manifest.selected_text.is_some());
}

#[test]
fn a_template_that_is_no_web_page_is_reported_and_the_default_used() {
    let dir = tempfile::tempdir().unwrap();
    fake_opener(dir.path());
    let config = r#"
        translate = "{query}"
        define = "file:///tmp/{query}"
        engines = [{ name = "Local", url = "{query}" }]
    "#;
    let mut web = start_logged(config, dir.path());

    let translated = open(&mut web, dir.path(), 1, "translate", plain_row("--help"));
    let defined = open(&mut web, dir.path(), 2, "define", plain_row("--help"));
    let searched = open(&mut web, dir.path(), 3, "search", plain_row("--help"));
    let log = log(web);

    assert!(translated.starts_with("https://translate.google.com/"), "{translated}");
    assert!(defined.starts_with("https://"), "{defined}");
    assert_eq!(searched, "https://duckduckgo.com/?q=--help\n");
    for setting in ["`translate`", "`define`", "engines[0]"] {
        assert!(log.contains(setting), "{setting} in {log:?}");
    }
    assert!(!log.contains("--help"), "{log:?}");
}

#[test]
fn the_pages_ask_for_the_first_language_in_language_before_the_locales() {
    let dir = tempfile::tempdir().unwrap();
    fake_opener(dir.path());
    let env = [("LANGUAGE", "zh_TW:zh"), ("LC_ALL", "pl_PL.UTF-8")];
    let mut web = start_in("", dir.path(), &env);

    let translated = open(&mut web, dir.path(), 1, "translate", plain_row("x"));
    let defined = open(&mut web, dir.path(), 2, "define", plain_row("x"));

    assert_eq!(
        translated,
        "https://translate.google.com/?sl=auto&tl=zh-TW&text=x&op=translate\n"
    );
    assert_eq!(defined, "https://zh.wiktionary.org/w/index.php?search=x\n");
}
