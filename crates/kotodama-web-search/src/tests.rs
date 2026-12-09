use std::path::PathBuf;

use kotodama_protocol::Reading;

use super::*;

const ADDRESSES: &[(&str, &str)] = &[
    ("example.com", "https://example.com"),
    ("  example.com ", "https://example.com"),
    ("github.com/SuplenC/kotodama", "https://github.com/SuplenC/kotodama"),
    ("sub.example.co.uk?q=1#top", "https://sub.example.co.uk?q=1#top"),
    ("example.com:8443/x", "https://example.com:8443/x"),
    ("https://example.com/a?b=c", "https://example.com/a?b=c"),
    ("HTTP://Example.com", "HTTP://Example.com"),
    ("localhost:8080", "http://localhost:8080"),
    ("localhost:3000/api", "http://localhost:3000/api"),
    ("192.168.1.10", "http://192.168.1.10"),
    ("127.0.0.1:8000/", "http://127.0.0.1:8000/"),
    ("żółw.pl", "https://żółw.pl"),
    ("пример.рф", "https://пример.рф"),
    ("kotodama.dev", "https://kotodama.dev"),
    ("http://localhost/", "http://localhost/"),
    ("https://intranet/wiki", "https://intranet/wiki"),
];

#[test]
fn domains_addresses_with_a_scheme_and_localhost_with_a_port_are_addresses() {
    for &(query, url) in ADDRESSES {
        assert_eq!(address(query).as_deref(), Some(url), "{query:?}");
    }
}

/// The Daemon sends what may be an address whatever else matches, by the
/// Manifest's triggers, so they must let every address through.
#[test]
fn the_manifest_triggers_send_every_address() {
    let manifest = kotodama_protocol::Manifest::from_toml(include_str!("../manifest.toml"));
    let triggers = manifest.unwrap().live_query.unwrap().triggers;
    let triggers: Vec<regex::Regex> = triggers
        .iter()
        .map(|trigger| regex::Regex::new(trigger).unwrap())
        .collect();
    for &(query, _) in ADDRESSES {
        assert!(triggers.iter().any(|t| t.is_match(query)), "{query:?}");
    }
}

#[test]
fn words_numbers_and_text_with_spaces_are_not_addresses() {
    let cases = [
        "",
        "weather",
        "foo.bar baz",
        "go to example.com",
        "3.14",
        "1.2.3",
        "256.1.1.1",
        "localhost",
        "localhost:",
        "localhost:99999",
        "example.com:port",
        "example.",
        ".com",
        "a..com",
        "-a.com",
        "main.c",
        "main.rs",
        "notes.md",
        "Cargo.toml",
        "index.js",
        "node.js",
        "setup.py",
        "example.unknowntld",
        "v1.2",
        "https://",
        "https:// example.com",
        "mailto:me@example.com",
        "ftp://example.com",
    ];
    for query in cases {
        assert_eq!(address(query), None, "{query:?}");
    }
}

fn titles(results: &[LiveResult]) -> Vec<&str> {
    results.iter().map(|r| r.item.title.as_str()).collect()
}

fn url_of(result: &LiveResult) -> &str {
    match &result.item.kind {
        ItemKind::Url { url } => url,
        kind => panic!("{kind:?}"),
    }
}

#[test]
fn a_query_gives_a_search_of_each_engine_in_order() {
    let results = results("rust book", &default_engines());
    assert_eq!(
        titles(&results),
        [
            "Search DuckDuckGo for rust book",
            "Search Google for rust book",
            "Search Wikipedia for rust book"
        ]
    );
    assert!(results.iter().all(|r| !r.answer));
    assert!(results.is_sorted_by(|a, b| a.score.get() > b.score.get()));
    assert_eq!(url_of(&results[0]), "https://duckduckgo.com/?q=rust%20book");
}

#[test]
fn queries_are_encoded_into_the_template() {
    let engines = [Engine::new("X", "https://x.example/s?q={query}&lang=pl")];
    let results = results("tom & jerry żółw", &engines);
    assert_eq!(
        url_of(&results[0]),
        "https://x.example/s?q=tom%20%26%20jerry%20%C5%BC%C3%B3%C5%82w&lang=pl"
    );
}

#[test]
fn an_address_opens_first_as_the_answer_and_is_searched_too() {
    let results = results("example.com", &default_engines()[..1]);
    assert_eq!(
        titles(&results),
        ["Open example.com", "Search DuckDuckGo for example.com"]
    );
    assert!(results[0].answer);
    assert_eq!(url_of(&results[0]), "https://example.com");
}

#[test]
fn a_blank_query_gives_nothing() {
    assert!(results("  ", &default_engines()).is_empty());
}

#[test]
fn open_runs_the_opener_on_the_items_url() {
    let item = results("x", &default_engines()).remove(0).item.to_ref();
    assert_eq!(
        command(OPEN, &item),
        Some(vec!["xdg-open".to_owned(), "https://duckduckgo.com/?q=x".to_owned()])
    );
    assert_eq!(command("copy", &item), None);
}

fn table(text: &str) -> Table {
    toml::from_str(text).unwrap()
}

#[test]
fn engines_come_from_the_config_in_order() {
    let engines = engines(&table(
        r#"engines = [
            { name = "Kagi", url = "https://kagi.com/search?q={query}" },
            { name = "Broken" },
            { name = "No query", url = "https://example.com" },
            { name = "Crates", url = "https://crates.io/search?q={query}" },
        ]"#,
    ));
    assert_eq!(
        engines,
        [
            Engine::new("Kagi", "https://kagi.com/search?q={query}"),
            Engine::new("Crates", "https://crates.io/search?q={query}"),
        ]
    );
}

#[test]
fn no_setting_gives_the_defaults_and_an_empty_list_none() {
    assert_eq!(engines(&Table::new()), default_engines());
    assert_eq!(engines(&table("engines = []")), []);
    assert_eq!(engines(&table("engines = 3")), default_engines());
}

const EMAILS: &[(&str, &str)] = &[
    ("me@example.com", "me@example.com"),
    (
        "  first.last+tag@mail.example.co.uk\n",
        "first.last+tag@mail.example.co.uk",
    ),
    ("MAILTO:me@example.com", "me@example.com"),
    ("x_y-z@żółw.pl", "x_y-z@żółw.pl"),
];

const NOT_EMAILS: &[&str] = &[
    "me@",
    "@example.com",
    "me@example",
    "me@@example.com",
    "me@-example.com",
    "me@example.c",
    "me@example.c0m",
    ".me@example.com",
    "me.@example.com",
    "a..b@x.com",
    "my name@example.com",
    "write to me@example.com",
];

/// Prose, code and numbers: none is a link, an email or a path, and the
/// Manifest's patterns never send it.
const PROSE: &[&str] = &[
    "weather",
    "hello world",
    "Go to example.com for more.",
    "e.g.",
    "3 + 4",
    "write to me@example.com today",
    "/r/rust is great",
    "a/b",
    "#123",
    "fn main() {}",
    "{\"a\": 1}",
    "line one\nexample.com",
];

/// The Reading of `text`, with any path in it checked on this thread.
fn reading(text: &str, home: Option<&Path>) -> Option<Reading> {
    match read(text, home) {
        Selected::Reading(reading) => Some(reading),
        Selected::Path(path) => path.check(),
        Selected::Nothing => None,
    }
}

#[test]
fn text_that_may_be_a_path_is_left_to_the_path_check_and_the_rest_is_read_at_once() {
    assert!(matches!(read("example.com", None), Selected::Reading(_)));
    assert!(matches!(read("me@example.com", None), Selected::Reading(_)));
    assert!(matches!(read("/nonexistent/notes.md", None), Selected::Path(_)));
    assert!(matches!(read("~/notes.md", Some(&home())), Selected::Path(_)));
    assert!(matches!(read("~/notes.md", None), Selected::Nothing));
    assert!(matches!(read("hello world", None), Selected::Nothing));
}

fn home() -> PathBuf {
    PathBuf::from("/nonexistent-home")
}

fn link_of(reading: &Reading) -> &str {
    match &reading.item.kind {
        ItemKind::Url { url } => url,
        kind => panic!("{kind:?}"),
    }
}

fn action_ids(reading: &Reading) -> Vec<&str> {
    reading.item.actions.iter().map(|action| action.id.as_str()).collect()
}

#[test]
fn an_address_is_read_as_a_link_that_opens_on_enter() {
    for &(text, url) in ADDRESSES {
        let reading = reading(text, Some(&home())).unwrap_or_else(|| panic!("{text:?}"));

        assert_eq!(reading.sort, "link", "{text:?}");
        assert_eq!(link_of(&reading), url, "{text:?}");
        assert_eq!(reading.item.subtitle.as_deref(), Some(url), "{text:?}");
        assert_eq!(action_ids(&reading), [OPEN, COPY], "{text:?}");
    }
}

#[test]
fn a_link_reading_is_titled_by_the_text_it_opens() {
    let reading = reading("  example.com\n", None).unwrap();

    assert_eq!(reading.item.title, "Open example.com");
    assert!(reading.item.keywords.iter().any(|keyword| keyword == "link"));
}

#[test]
fn a_link_readings_title_names_the_host_enter_goes_to_and_its_subtitle_the_whole_url() {
    let cases = [
        (
            "https://accounts.google.com@evil.example/",
            "Open evil.example",
            "https://accounts.google.com@evil.example/",
        ),
        (
            "https://me:secret@example.com:8443/x",
            "Open example.com:8443",
            "https://me:secret@example.com:8443/x",
        ),
        (
            "https://google.com\\@evil.example/",
            "Open google.com",
            "https://google.com\\@evil.example/",
        ),
        (
            "github.com/SuplenC/kotodama",
            "Open github.com",
            "https://github.com/SuplenC/kotodama",
        ),
        ("HTTP://Example.COM/A", "Open example.com", "HTTP://Example.COM/A"),
        ("localhost:3000/api", "Open localhost:3000", "http://localhost:3000/api"),
        ("пример.рф", "Open пример.рф", "https://пример.рф"),
        (
            "https://xn--e1afmkfd.xn--p1ai/",
            "Open xn--e1afmkfd.xn--p1ai",
            "https://xn--e1afmkfd.xn--p1ai/",
        ),
    ];

    for (text, title, subtitle) in cases {
        let reading = reading(text, None).unwrap_or_else(|| panic!("{text:?}"));

        assert_eq!(reading.item.title, title, "{text:?}");
        assert_eq!(reading.item.subtitle.as_deref(), Some(subtitle), "{text:?}");
        assert_eq!(link_of(&reading), subtitle, "{text:?}");
    }
}

/// A host that mixes scripts may pass for another: `аррӏе.com` is Cyrillic but for its
/// top-level domain, and reads as `apple.com`.
#[test]
fn a_link_whose_host_mixes_scripts_or_is_missing_is_not_read() {
    let texts = [
        "аррӏе.com",
        "https://gооgle.com/",
        "https://apple.com@аррӏе.com/",
        "пример.com",
        "https://user@/x",
    ];

    for text in texts {
        assert!(reading(text, None).is_none(), "{text:?}");
    }
}

const BIDI_CONTROLS: &[char] = &[
    '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
    '\u{200E}', '\u{200F}',
];

/// A right-to-left override turns `exe.pdf` around to show as `fdp.exe`, so no title or subtitle
/// may hold one.
#[test]
fn no_bidi_control_reaches_a_readings_title_or_subtitle() {
    let dir = tempfile::tempdir().unwrap();

    for &control in BIDI_CONTROLS {
        let file = dir.path().join(format!("invoice{control}fdp.txt"));
        std::fs::write(&file, "").unwrap();
        let texts = [
            format!("https://example.com/{control}gpj.exe"),
            format!("https://exa{control}mple.com/"),
            format!("example.com/{control}x"),
            format!("{control}me@example.com"),
            file.to_str().unwrap().to_owned(),
        ];

        for text in texts {
            let Some(reading) = reading(&text, None) else { continue };
            let subtitle = reading.item.subtitle.unwrap_or_default();

            assert!(!reading.item.title.contains(BIDI_CONTROLS), "{text:?}");
            assert!(!subtitle.contains(BIDI_CONTROLS), "{text:?}");
        }
    }
}

#[test]
fn an_email_address_is_read_as_a_mail_to_start() {
    for &(text, address) in EMAILS {
        let reading = reading(text, None).unwrap_or_else(|| panic!("{text:?}"));

        assert_eq!(reading.sort, "email", "{text:?}");
        assert_eq!(link_of(&reading), format!("mailto:{address}"), "{text:?}");
        assert_eq!(reading.item.title, format!("Email {address}"), "{text:?}");
        assert_eq!(action_ids(&reading), [OPEN, COPY], "{text:?}");
    }
}

#[test]
fn what_is_not_an_email_address_is_read_as_none() {
    for &text in NOT_EMAILS {
        assert_eq!(reading(text, None).map(|reading| reading.sort), None, "{text:?}");
    }
}

#[test]
fn an_absolute_path_that_exists_is_read_as_a_file_or_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.md");
    std::fs::write(&file, "").unwrap();
    let file_text = file.to_str().unwrap();
    let dir_text = dir.path().to_str().unwrap();

    let read_file = reading(&format!(" {file_text}\n"), None).unwrap();
    let read_dir = reading(dir_text, None).unwrap();

    assert_eq!(read_file.sort, "path");
    assert_eq!(read_file.item.kind, ItemKind::File { path: file.clone() });
    assert_eq!(read_file.item.title, format!("Open {file_text}"));
    assert_eq!(read_file.item.subtitle.as_deref(), Some(file_text));
    assert_eq!(action_ids(&read_file), [OPEN, COPY]);
    assert_eq!(read_dir.sort, "path");
    assert_eq!(
        read_dir.item.kind,
        ItemKind::Folder {
            path: dir.path().to_owned()
        }
    );
}

#[test]
fn a_path_from_the_home_directory_is_read_there() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("Documents")).unwrap();
    std::fs::write(home.path().join("Documents/plan.txt"), "").unwrap();

    let reading = reading("~/Documents/plan.txt", Some(home.path())).unwrap();

    let path = home.path().join("Documents/plan.txt");
    assert_eq!(reading.item.kind, ItemKind::File { path: path.clone() });
    assert_eq!(reading.item.title, "Open ~/Documents/plan.txt");
    assert_eq!(reading.item.subtitle.as_deref(), path.to_str());
}

#[test]
fn a_path_that_is_missing_relative_or_from_no_home_is_read_as_none() {
    let home = tempfile::tempdir().unwrap();
    let missing = home.path().join("missing.txt");
    std::fs::write(home.path().join("here.txt"), "").unwrap();

    assert!(reading(missing.to_str().unwrap(), Some(home.path())).is_none());
    assert!(reading("~/missing.txt", Some(home.path())).is_none());
    assert!(reading("~/here.txt", None).is_none());
    assert!(reading("here.txt", Some(home.path())).is_none());
    assert!(reading("~here.txt", Some(home.path())).is_none());
}

#[test]
fn only_a_regular_file_or_a_folder_is_read_as_a_path() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("fifo");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(made.success());
    let socket = dir.path().join("socket");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();

    for path in [Path::new("/dev/null"), Path::new("/dev/zero"), &fifo, &socket] {
        assert!(reading(path.to_str().unwrap(), None).is_none(), "{path:?}");
    }
}

/// Opening a launcher or a program runs it: a desktop environment's opener runs a local
/// `.desktop` file, and an executable may run in a terminal.
#[test]
fn a_desktop_file_or_an_executable_is_not_read_as_a_path() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, mode: u32| {
        let path = dir.path().join(name);
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path
    };
    let plain = file("notes.txt", 0o644);
    let launcher = file("x.desktop", 0o644);
    let shouting = file("Y.DESKTOP", 0o600);
    let program = file("run.sh", 0o755);
    let group_runs = file("tool", 0o610);
    let others_run = file("other", 0o601);
    let to_launcher = dir.path().join("innocent.txt");
    std::os::unix::fs::symlink(&launcher, &to_launcher).unwrap();
    let to_program = dir.path().join("readme");
    std::os::unix::fs::symlink(&program, &to_program).unwrap();

    assert!(reading(plain.to_str().unwrap(), None).is_some());
    for path in [
        launcher,
        shouting,
        program,
        group_runs,
        others_run,
        to_launcher,
        to_program,
    ] {
        assert!(reading(path.to_str().unwrap(), None).is_none(), "{path:?}");
    }
}

#[test]
fn a_symlink_is_read_as_what_it_points_to_under_its_own_name() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("notes.md");
    std::fs::write(&target, "").unwrap();
    let to_file = dir.path().join("link");
    std::os::unix::fs::symlink(&target, &to_file).unwrap();
    let to_dir = dir.path().join("dir-link");
    std::os::unix::fs::symlink(dir.path(), &to_dir).unwrap();
    let broken = dir.path().join("broken");
    std::os::unix::fs::symlink(dir.path().join("gone"), &broken).unwrap();

    let file = reading(to_file.to_str().unwrap(), None).unwrap();
    let folder = reading(to_dir.to_str().unwrap(), None).unwrap();

    assert_eq!(file.item.kind, ItemKind::File { path: to_file.clone() });
    assert_eq!(file.item.subtitle.as_deref(), to_file.to_str());
    assert_eq!(folder.item.kind, ItemKind::Folder { path: to_dir });
    assert!(reading(broken.to_str().unwrap(), None).is_none());
}

#[test]
fn a_path_with_dot_dot_is_read_as_it_is_given() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("notes.md"), "").unwrap();
    let given = dir.path().join("sub/../notes.md");
    let text = given.to_str().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("a")).unwrap();
    std::fs::write(home.path().join("plan.txt"), "").unwrap();

    let read = reading(text, None).unwrap();
    let from_home = reading("~/a/../plan.txt", Some(home.path())).unwrap();

    assert_eq!(read.item.kind, ItemKind::File { path: given.clone() });
    assert_eq!(read.item.title, format!("Open {text}"));
    assert_eq!(read.item.subtitle.as_deref(), Some(text));
    assert_eq!(
        from_home.item.kind,
        ItemKind::File {
            path: home.path().join("a/../plan.txt")
        }
    );
    assert!(reading(&format!("{}/missing/../notes.md", dir.path().display()), None).is_none());
}

#[test]
fn prose_code_and_numbers_are_read_as_none() {
    for &text in PROSE {
        assert!(reading(text, Some(&home())).is_none(), "{text:?}");
    }
}

#[test]
fn a_readings_id_is_its_sort_and_never_the_text() {
    let dir = tempfile::tempdir().unwrap();
    let texts = ["example.com", "me@example.com", dir.path().to_str().unwrap()];

    let ids: Vec<String> = texts.iter().map(|text| reading(text, None).unwrap().item.id).collect();

    assert_eq!(ids, ["reading:link", "reading:email", "reading:path"]);
}

fn action_titles(actions: &[Action]) -> Vec<&str> {
    actions.iter().map(|action| action.title.as_str()).collect()
}

#[test]
fn a_readings_actions_are_titled_in_title_case() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("example.com", ["Open", "Copy Link"]),
        ("me@example.com", ["Open", "Copy Address"]),
        (dir.path().to_str().unwrap(), ["Open", "Copy Path"]),
    ];

    for (text, titles) in cases {
        let reading = reading(text, None).unwrap();

        assert_eq!(action_titles(&reading.item.actions), titles, "{text:?}");
    }
}

#[test]
fn the_actions_on_text_are_titled_in_title_case() {
    let manifest = kotodama_protocol::Manifest::from_toml(include_str!("../manifest.toml")).unwrap();
    let titles: Vec<&str> = manifest
        .contributed_actions
        .iter()
        .map(|contributed| contributed.action.title.as_str())
        .collect();

    assert_eq!(titles, ["Search the Web", "Translate", "Define"]);
}

#[test]
fn every_readings_sort_is_one_the_menu_knows() {
    let dir = tempfile::tempdir().unwrap();
    for text in ["example.com", "me@example.com", dir.path().to_str().unwrap()] {
        let sort = reading(text, None).unwrap().sort;

        assert!(kotodama_protocol::READING_SORTS.contains(&sort.as_str()), "{sort}");
    }
}

fn selected_text_patterns() -> Vec<regex::Regex> {
    let manifest = kotodama_protocol::Manifest::from_toml(include_str!("../manifest.toml")).unwrap();
    let patterns = manifest.selected_text.unwrap().patterns;
    patterns
        .iter()
        .map(|pattern| regex::Regex::new(pattern).unwrap())
        .collect()
}

/// The Daemon sends the Selected text only when a pattern matches, so the
/// patterns must let through every text the Extension reads.
#[test]
fn the_manifest_patterns_send_every_link_email_and_path() {
    let patterns = selected_text_patterns();
    let texts = ADDRESSES.iter().chain(EMAILS).map(|&(text, _)| text).chain([
        "/",
        "/etc/hosts",
        "~/Documents/plan.txt",
        " ~/a.txt\n",
    ]);

    for text in texts {
        assert!(patterns.iter().any(|pattern| pattern.is_match(text)), "{text:?}");
    }
}

#[test]
fn the_manifest_patterns_send_no_prose() {
    let patterns = selected_text_patterns();

    for &text in PROSE {
        assert!(!patterns.iter().any(|pattern| pattern.is_match(text)), "{text:?}");
    }
}

#[test]
fn copy_on_a_reading_copies_what_it_read_made_whole() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::read(&Table::new(), &language("en"));
    let cases = [
        ("example.com", "https://example.com".to_owned()),
        ("mailto:me@example.com", "me@example.com".to_owned()),
        (dir.path().to_str().unwrap(), dir.path().to_str().unwrap().to_owned()),
    ];

    for (text, copied) in cases {
        let item = reading(text, None).unwrap().item.to_ref();

        assert_eq!(run(COPY, &item, &config), Some(Run::Copy(copied)), "{text:?}");
    }
}

#[test]
fn open_on_a_reading_runs_the_opener() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::read(&Table::new(), &language("en"));
    let cases = [
        ("example.com", "https://example.com"),
        ("me@example.com", "mailto:me@example.com"),
        (dir.path().to_str().unwrap(), dir.path().to_str().unwrap()),
    ];

    for (text, opened) in cases {
        let item = reading(text, None).unwrap().item.to_ref();

        assert_eq!(
            run(OPEN, &item, &config),
            Some(Run::Launch(vec!["xdg-open".to_owned(), opened.to_owned()])),
            "{text:?}"
        );
    }
}

#[test]
fn copy_is_no_action_of_a_live_result() {
    let config = Config::read(&Table::new(), &language("en"));
    let item = results("example.com", &default_engines()).remove(0).item.to_ref();

    assert_eq!(run(COPY, &item, &config), None);
}

fn text(text: &str) -> ItemRef {
    ItemRef {
        id: "selected-text".into(),
        kind: ItemKind::Text { text: text.into() },
    }
}

fn opened(run: Option<Run>) -> String {
    match run {
        Some(Run::Launch(argv)) => {
            assert_eq!(argv[0], "xdg-open");
            argv[1].clone()
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_actions_on_text_open_a_search_a_translation_and_a_definition() {
    let config = Config::read(&Table::new(), &language("pl"));

    assert_eq!(
        opened(run(SEARCH, &text(" tom & jerry\n"), &config)),
        "https://duckduckgo.com/?q=tom%20%26%20jerry"
    );
    assert_eq!(
        opened(run(TRANSLATE, &text("żółw"), &config)),
        "https://translate.google.com/?sl=auto&tl=pl&text=%C5%BC%C3%B3%C5%82w&op=translate"
    );
    assert_eq!(
        opened(run(DEFINE, &text("serendipity"), &config)),
        "https://pl.wiktionary.org/w/index.php?search=serendipity"
    );
}

#[test]
fn search_uses_the_first_engine_and_says_when_there_is_none() {
    let config = Config::read(
        &table(r#"engines = [{ name = "Kagi", url = "https://kagi.com/search?q={query}" }]"#),
        &language("en"),
    );
    let none = Config::read(&table("engines = []"), &language("en"));

    assert_eq!(opened(run(SEARCH, &text("x"), &config)), "https://kagi.com/search?q=x");
    assert_eq!(run(SEARCH, &text("x"), &none), Some(Run::NoEngine));
}

#[test]
fn the_actions_on_text_are_no_actions_of_other_kinds() {
    let config = Config::read(&Table::new(), &language("en"));
    let item = results("x", &default_engines()).remove(0).item.to_ref();

    for action in [SEARCH, TRANSLATE, DEFINE] {
        assert_eq!(run(action, &item, &config), None, "{action}");
    }
    assert_eq!(run("upper", &text("x"), &config), None);
}

/// Each character that means something in a URL, or to the template, goes in encoded, so the
/// text can't end the query, add a parameter or be filled in again.
#[test]
fn the_text_goes_whole_and_encoded_into_each_page() {
    let config = Config::read(&Table::new(), &language("en"));
    let cases = [
        ("c# x", "c%23%20x"),
        ("1+1", "1%2B1"),
        ("100%", "100%25"),
        ("%20", "%2520"),
        ("a\nb", "a%0Ab"),
        ("x {query} y", "x%20%7Bquery%7D%20y"),
        ("a&b=c?d", "a%26b%3Dc%3Fd"),
    ];

    for (given, encoded) in cases {
        assert_eq!(
            opened(run(SEARCH, &text(given), &config)),
            format!("https://duckduckgo.com/?q={encoded}"),
            "{given:?}"
        );
        assert_eq!(
            opened(run(TRANSLATE, &text(given), &config)),
            format!("https://translate.google.com/?sl=auto&tl=en&text={encoded}&op=translate"),
            "{given:?}"
        );
        assert_eq!(
            opened(run(DEFINE, &text(given), &config)),
            format!("https://en.wiktionary.org/w/index.php?search={encoded}"),
            "{given:?}"
        );
    }
}

#[test]
fn a_long_text_is_cut_before_it_goes_in_a_url() {
    let config = Config::read(&table(r#"define = "https://x.example/{query}""#), &language("en"));
    let long = "ż".repeat(MAX_QUERY_CHARS + 10);

    let url = opened(run(DEFINE, &text(&long), &config));

    assert_eq!(url, format!("https://x.example/{}", "%C5%BC".repeat(MAX_QUERY_CHARS)));
}

#[test]
fn translate_and_define_come_from_the_config_with_the_language_filled_in() {
    let config = Config::read(
        &table(
            r#"
            translate = "https://www.deepl.com/translator#auto/{language}/{query}"
            define = "https://www.dictionary.com/browse/{query}"
            "#,
        ),
        &language("de"),
    );

    assert_eq!(config.translate, "https://www.deepl.com/translator#auto/de/{query}");
    assert_eq!(config.define, "https://www.dictionary.com/browse/{query}");
}

#[test]
fn a_template_without_its_query_or_of_another_type_keeps_the_default() {
    let config = Config::read(
        &table("translate = \"https://example.com\"\ndefine = 3"),
        &language("en"),
    );

    assert_eq!(config.translate, DEFAULT_TRANSLATE.replace(LANGUAGE, "en"));
    assert_eq!(config.define, DEFAULT_DEFINE.replace(LANGUAGE, "en"));
}

/// The opener takes what it is given as a URL, a file or an option: `{query}` alone opens
/// `xdg-open --help` for the text `--help`.
#[test]
fn a_template_that_is_no_web_page_keeps_the_default() {
    let config = Config::read(
        &table(
            r#"
            translate = "{query}"
            define = "file:///tmp/{query}"
            engines = [
                { name = "Local", url = "{query}" },
                { name = "Script", url = "javascript:alert({query})" },
                { name = "Kagi", url = "HTTPS://kagi.com/search?q={query}" },
            ]
            "#,
        ),
        &language("en"),
    );

    assert_eq!(config.translate, DEFAULT_TRANSLATE.replace(LANGUAGE, "en"));
    assert_eq!(config.define, DEFAULT_DEFINE.replace(LANGUAGE, "en"));
    assert_eq!(
        config.engines,
        [Engine::new("Kagi", "HTTPS://kagi.com/search?q={query}")]
    );
    assert_eq!(
        opened(run(TRANSLATE, &text("--help"), &config)),
        "https://translate.google.com/?sl=auto&tl=en&text=--help&op=translate"
    );
}

#[test]
fn the_language_is_the_locales_and_english_without_one() {
    let cases = [
        ("pl_PL.UTF-8", "pl"),
        ("de_DE@euro", "de"),
        ("pt_BR", "pt"),
        ("FR", "fr"),
        ("ast_ES.UTF-8", "ast"),
        ("C", "en"),
        ("C.UTF-8", "en"),
        ("POSIX", "en"),
        ("", "en"),
        ("123", "en"),
        ("toolong_XX", "en"),
    ];

    for (locale, expected) in cases {
        assert_eq!(language(locale).code, expected, "{locale:?}");
    }
}

/// Google Translate tells Chinese's written forms apart by region; a Wiktionary has no region.
#[test]
fn chinese_is_asked_for_by_its_region_to_translate_into() {
    let cases = [
        ("zh_TW.UTF-8", "zh", "zh-TW"),
        ("zh_HK", "zh", "zh-TW"),
        ("zh_MO", "zh", "zh-TW"),
        ("zh_CN.UTF-8", "zh", "zh-CN"),
        ("zh_SG", "zh", "zh-CN"),
        ("zh", "zh", "zh"),
        ("pt_BR.UTF-8", "pt", "pt"),
        ("pl_PL.UTF-8", "pl", "pl"),
    ];

    for (locale, code, translate) in cases {
        let language = language(locale);

        assert_eq!(
            (language.code.as_str(), language.translate.as_str()),
            (code, translate),
            "{locale:?}"
        );
    }
}

#[test]
fn translate_and_define_each_ask_for_the_language_as_their_site_names_it() {
    let config = Config::read(&Table::new(), &language("zh_TW.UTF-8"));

    assert_eq!(
        config.translate,
        "https://translate.google.com/?sl=auto&tl=zh-TW&text={query}&op=translate"
    );
    assert_eq!(config.define, "https://zh.wiktionary.org/w/index.php?search={query}");
}

/// `LANGUAGE` is gettext's list of the languages messages are wanted in, ahead of the locale's,
/// which it overrides unless the locale is `C`.
#[test]
fn the_language_is_the_first_in_language_before_the_locales_as_gettext_reads_it() {
    let cases: [(&[(&str, &str)], &str); 7] = [
        (&[("LANGUAGE", "de_DE:en"), ("LC_ALL", "pl_PL.UTF-8")], "de"),
        (&[("LANGUAGE", ":fr:en"), ("LANG", "pl_PL.UTF-8")], "fr"),
        (&[("LANGUAGE", ""), ("LC_MESSAGES", "pl_PL.UTF-8")], "pl"),
        (&[("LANGUAGE", "de"), ("LC_ALL", "C")], "en"),
        (&[("LANGUAGE", "de"), ("LANG", "POSIX")], "en"),
        (&[("LANGUAGE", "de")], "en"),
        (&[("LC_ALL", ""), ("LC_MESSAGES", "it_IT"), ("LANG", "pl_PL")], "it"),
    ];

    for (env, expected) in cases {
        let language = language_from(|name| {
            env.iter()
                .find(|(var, _)| *var == name)
                .map(|(_, value)| (*value).to_owned())
        });

        assert_eq!(language.code, expected, "{env:?}");
    }
}

#[test]
fn chinese_from_language_keeps_its_region() {
    let language = language_from(|name| match name {
        "LANGUAGE" => Some("zh_TW:zh".to_owned()),
        "LANG" => Some("en_US.UTF-8".to_owned()),
        _ => None,
    });

    assert_eq!(language.translate, "zh-TW");
}
