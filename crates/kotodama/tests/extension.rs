//! Runs `kotodama extension check` on the example Extensions, on broken ones, on ones that read
//! the Selected text, on the Bundled extensions that read it, with texts of their own, and on
//! each scaffold `kotodama extension new` writes. The examples and scaffolds need bash, jq, Python
//! and Node 23.6 or later, and the Bundled extensions and the Rust scaffold cargo, all of which
//! the dev environment provides.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Output;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `kotodama` in the repository, where the examples' paths are relative ones, as an
/// author types them.
fn kotodama(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kotodama"))
        .args(args)
        .current_dir(repo())
        .output()
        .unwrap()
}

/// The report, with the exit status and the Extension's own stderr to read when it fails.
fn report(output: &Output) -> String {
    format!(
        "{}\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn passes(args: &[&str]) {
    let output = kotodama(args);
    let report = report(&output);
    assert!(output.status.success(), "{report}");
    assert!(report.contains("\nNo problems."), "{report}");
}

fn example(name: &str) -> String {
    format!("examples/{name}")
}

#[test]
fn the_shell_example_passes_the_check() {
    passes(&["extension", "check", &example("shell-extension")]);
}

#[test]
fn the_python_example_passes_the_check_with_a_query_and_an_action() {
    passes(&[
        "extension",
        "check",
        &example("python-extension"),
        "--query",
        "hello world",
        "--run",
        "upper:hello world",
    ]);
}

#[test]
fn the_typescript_example_passes_the_check_with_a_query_and_an_action() {
    passes(&[
        "extension",
        "check",
        &example("typescript-extension"),
        "--query",
        "0",
        "--run",
        "1970-01-01T00:00:00.000Z",
    ]);
}

/// An Extension in `dir` whose program is the bash script `script`, after a helper that sends
/// its argument as a frame.
fn broken(dir: &Path, script: &str) {
    fs::write(
        dir.join("manifest.toml"),
        "name = \"broken\"\ncommand = [\"./extension.sh\"]\n",
    )
    .unwrap();
    let program = dir.join("extension.sh");
    let send = r#"send() { printf '%d\n%s' "${#1}" "$1"; }"#;
    fs::write(
        &program,
        format!("#!/usr/bin/env bash\nexport LC_ALL=C\n{send}\n{script}\n"),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
}

fn fails(dir: &Path, expected: &str) {
    let output = kotodama(&["extension", "check", dir.to_str().unwrap()]);
    let report = report(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(report.contains(expected), "{report}");
}

#[test]
fn a_log_line_on_stdout_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    broken(dir.path(), "echo starting up\ncat >/dev/null");
    fails(dir.path(), "goes to stderr");
}

#[test]
fn an_item_without_actions_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    broken(
        dir.path(),
        r#"send '{"version":1,"minor":0,"formats":["json"]}'
send '{"add_items":{"items":[{"id":"a","kind":"broken.thing","title":"A","actions":[]}]}}'
cat >/dev/null"#,
    );
    fails(dir.path(), "Item `a` has no Actions");
}

#[test]
fn an_extension_that_outlives_its_stdin_is_warned_about() {
    let dir = tempfile::tempdir().unwrap();
    broken(
        dir.path(),
        r#"send '{"version":1,"minor":0,"formats":["json"]}'
send '{"add_items":{"items":[{"id":"a","kind":"broken.thing","title":"A","actions":[{"id":"o","title":"O"}]}]}}'
cat >/dev/null
sleep 10"#,
    );
    let output = kotodama(&["extension", "check", dir.path().to_str().unwrap()]);
    let report = report(&output);
    assert!(output.status.success(), "{report}");
    assert!(report.contains("still running"), "{report}");
}

/// The text `--selected-text` gives in the tests below, which no report may print.
const SELECTED: &str = "1234567 + 7654321";

/// An Extension in `dir` that signs up for a sum, and answers each Selected text with `answer`,
/// a bash command that may `send` frames.
fn reader(dir: &Path, answer: &str) {
    fs::write(
        dir.join("manifest.toml"),
        "name = \"sums\"\ncommand = [\"./extension.sh\"]\n[selected_text]\npatterns = ['^\\d+ \\+ \\d+$']\n",
    )
    .unwrap();
    let program = dir.join("extension.sh");
    let send = r#"send() { printf '%d\n%s' "${#1}" "$1"; }"#;
    let script = format!(
        r#"send '{{"version":1,"minor":0,"formats":["json"]}}'
while read -r length && read -r -N "$length" message; do
    case $message in *'"selected_text"'*) {answer} ;; esac
done"#
    );
    fs::write(
        &program,
        format!("#!/usr/bin/env bash\nexport LC_ALL=C\n{send}\n{script}\n"),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Checks the Extension in `dir` with `text` as the Selected text, and returns the report, which
/// never holds [`SELECTED`].
fn check_selected(dir: &Path, text: &str) -> (Output, String) {
    let output = kotodama(&["extension", "check", dir.to_str().unwrap(), "--selected-text", text]);
    let report = report(&output);
    assert!(
        !report.contains(SELECTED),
        "the report prints the Selected text:\n{report}"
    );
    (output, report)
}

#[test]
fn the_readings_of_the_selected_text_are_reported_by_id_and_sort() {
    let dir = tempfile::tempdir().unwrap();
    reader(
        dir.path(),
        r#"send '{"readings":{"selected_text":1,"done":true,"readings":[{"sort":"maths","item":{"id":"sum","kind":"sums.sum","title":"8888888","actions":[{"id":"copy","title":"Copy Result"}]}}]}}'"#,
    );

    let (output, report) = check_selected(dir.path(), SELECTED);

    assert!(output.status.success(), "{report}");
    assert!(
        report.contains("Selected text: 1 Reading: `sum`, of the sorts `maths`"),
        "{report}"
    );
    assert!(!report.contains("8888888"), "{report}");
}

#[test]
fn a_reading_the_daemon_refuses_fails_the_check() {
    let dir = tempfile::tempdir().unwrap();
    reader(
        dir.path(),
        r#"send '{"readings":{"selected_text":1,"done":true,"readings":[{"sort":"Maths!","item":{"id":"sum","kind":"sums.sum","title":"8888888","actions":[{"id":"copy","title":"Copy Result"}]}}]}}'"#,
    );

    let (output, report) = check_selected(dir.path(), SELECTED);

    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(report.contains("the sort `Maths!`"), "{report}");
}

#[test]
fn a_selected_text_never_answered_with_done_fails_the_check() {
    let dir = tempfile::tempdir().unwrap();
    reader(dir.path(), ":");

    let (output, report) = check_selected(dir.path(), SELECTED);

    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(report.contains("no `done` for the Selected text"), "{report}");
}

#[test]
fn a_selected_text_no_pattern_matches_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    reader(dir.path(), "exit 3");

    let (output, report) = check_selected(dir.path(), "a sum of words");

    assert!(output.status.success(), "{report}");
    assert!(report.contains("no [selected_text] pattern matches"), "{report}");
    assert!(report.contains("it exits once its stdin closes"), "{report}");
}

/// The Bundled extensions that sign up for the Selected text.
const READERS: [&str; 4] = ["calculator", "folders", "text-tools", "web-search"];

/// The workspace's target directory.
fn target_dir() -> PathBuf {
    env::var_os("CARGO_TARGET_DIR").map_or_else(
        || env::current_exe().unwrap().ancestors().nth(3).unwrap().to_owned(),
        PathBuf::from,
    )
}

/// The Bundled extension `name`, installed under `parent` as a package installs it: its
/// `manifest.toml` with its binary beside it. Returns its directory.
///
/// The binaries are built into a target directory of their own: built into the workspace's, the
/// binary each Bundled extension's own tests start would be replaced while they run. Every test
/// builds all of them with the same command, so the first builds and the others find them built.
fn bundled(parent: &Path, name: &str) -> String {
    let target = target_dir().join("bundled-check");
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo.args(["build", "--bins", "--offline", "--quiet"]);
    for reader in READERS {
        cargo.args(["--package", &format!("kotodama-{reader}")]);
    }
    let built = cargo
        .current_dir(repo())
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", report(&built));

    let dir = parent.join(name);
    fs::create_dir(&dir).unwrap();
    let crate_dir = repo().join("crates").join(format!("kotodama-{name}"));
    fs::copy(crate_dir.join("manifest.toml"), dir.join("manifest.toml")).unwrap();
    let program = format!("kotodama-{name}");
    fs::copy(target.join("debug").join(&program), dir.join(&program)).unwrap();
    dir.to_str().unwrap().to_owned()
}

/// Checks the Extension in `dir` with each of `texts` as the Selected text: it passes, answers
/// with the one Reading of the id and sort given beside the text, and no report prints the text.
fn reads(dir: &str, texts: &[(&str, &str, &str)]) {
    for &(text, id, sort) in texts {
        let output = kotodama(&["extension", "check", dir, "--selected-text", text]);
        let report = report(&output);
        assert!(output.status.success(), "{text:?}: {report}");
        assert!(report.contains("\nNo problems."), "{text:?}: {report}");
        assert!(
            report.contains(&format!("Selected text: 1 Reading: `{id}`, of the sorts `{sort}`")),
            "{text:?}: {report}"
        );
        assert!(!report.contains(text), "the report prints the Selected text:\n{report}");
    }
}

#[test]
fn the_calculator_passes_the_check_with_its_selected_texts() {
    let parent = tempfile::tempdir().unwrap();
    let dir = bundled(parent.path(), "calculator");
    reads(
        &dir,
        &[
            ("+475,237 -331,601", "maths-1", "maths"),
            ("12, 30, 7", "maths-1", "maths"),
            ("1700000000", "timestamp-1", "timestamp"),
        ],
    );
}

#[test]
fn web_search_passes_the_check_with_its_selected_texts() {
    let parent = tempfile::tempdir().unwrap();
    let dir = bundled(parent.path(), "web-search");
    // A regular file outside the Extension's directory, whose path the report's heading doesn't
    // hold.
    let file = fs::canonicalize(repo().join("README.md")).unwrap();
    reads(
        &dir,
        &[
            ("example.com", "reading:link", "link"),
            ("me@example.com", "reading:email", "email"),
            (file.to_str().unwrap(), "reading:path", "path"),
        ],
    );
}

#[test]
fn text_tools_passes_the_check_with_its_selected_texts() {
    let parent = tempfile::tempdir().unwrap();
    let dir = bundled(parent.path(), "text-tools");
    reads(
        &dir,
        &[
            (r#"{"a":[1,2]}"#, "selected:json", "json"),
            ("#ff8800", "selected:colour", "colour"),
            ("aGVsbG8gd29ybGQ=", "selected:base64", "base64"),
            ("caf%C3%A9", "selected:percent", "percent"),
        ],
    );
}

/// The check sends an empty config, and the folders Extension reads nothing before its config
/// names a folder: it says it can't do anything yet, so the Daemon would send it no Selected text.
/// Its Manifest's patterns and its handshake still pass.
#[test]
fn folders_passes_the_check_with_a_selected_text() {
    let parent = tempfile::tempdir().unwrap();
    let dir = bundled(parent.path(), "folders");
    let text = "SuplenC/kotodama#278";
    let output = kotodama(&["extension", "check", &dir, "--selected-text", text]);
    let report = report(&output);
    assert!(output.status.success(), "{report}");
    assert!(report.contains("\nNo problems, "), "{report}");
    assert!(report.contains("--selected-text does nothing"), "{report}");
    assert!(!report.contains(text), "the report prints the Selected text:\n{report}");
}

/// Writes the scaffold `notes` in `language` under `parent`, and returns its directory.
fn scaffold(parent: &Path, language: &str) -> String {
    let parent = parent.to_str().unwrap();
    let output = kotodama(&["extension", "new", "notes", "--lang", language, "--dir", parent]);
    assert!(output.status.success(), "{}", report(&output));
    format!("{parent}/notes")
}

#[test]
fn the_shell_scaffold_passes_the_check() {
    let parent = tempfile::tempdir().unwrap();
    let dir = scaffold(parent.path(), "shell");
    passes(&["extension", "check", &dir, "--run", "hello"]);
}

#[test]
fn the_python_scaffold_passes_the_check() {
    let parent = tempfile::tempdir().unwrap();
    let dir = scaffold(parent.path(), "python");
    passes(&["extension", "check", &dir, "--query", "hi there", "--run", "hi there"]);
}

#[test]
fn the_rust_scaffold_builds_and_passes_the_check() {
    let parent = tempfile::tempdir().unwrap();
    let dir = scaffold(parent.path(), "rust");
    // The scaffold depends on the crates as published on crates.io. This test builds it against
    // the ones in this checkout instead, which must meet the version it asks for, offline, and in
    // this workspace's target directory, whose build of them it reuses.
    let crates = repo().join("crates");
    let manifest = Path::new(&dir).join("Cargo.toml");
    let mut cargo_toml = fs::read_to_string(&manifest).unwrap();
    cargo_toml.push_str("\n[patch.crates-io]\n");
    for name in ["kotodama-extension", "kotodama-protocol"] {
        writeln!(cargo_toml, "{name} = {{ path = {:?} }}", crates.join(name)).unwrap();
    }
    fs::write(&manifest, cargo_toml).unwrap();

    let built = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "install",
            "--path",
            &dir,
            "--root",
            &dir,
            "--debug",
            "--offline",
            "--quiet",
        ])
        .env("CARGO_TARGET_DIR", target_dir())
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", report(&built));
    passes(&["extension", "check", &dir, "--run", "hello"]);
}
