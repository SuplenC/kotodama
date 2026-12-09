//! Drives the text tools Extension the way the Daemon does, over its stdio,
//! and reads its Manifest as the Daemon reads it.

use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;

use kotodama_extension::testing::Spawned;
use kotodama_protocol::*;
use kotodama_text_tools::MAX_INPUT;
use regex::Regex;

const WAIT: Duration = Duration::from_secs(10);

fn start() -> Spawned {
    let mut extension = Spawned::start(&mut Command::new(env!("CARGO_BIN_EXE_kotodama-text-tools")), WAIT);
    extension.send(ToExtension::Config(Table::new()));
    extension
}

fn text(text: &str) -> ItemRef {
    ItemRef {
        id: "selected-text".into(),
        kind: ItemKind::Text { text: text.into() },
    }
}

fn manifest() -> Manifest {
    Manifest::from_toml(include_str!("../manifest.toml")).expect("the Manifest parses")
}

/// The Manifest's Selected text patterns, compiled as the Daemon compiles them.
fn patterns() -> Vec<Regex> {
    let manifest = manifest();
    let patterns = &manifest
        .selected_text
        .expect("the Manifest asks for the Selected text")
        .patterns;
    patterns
        .iter()
        .map(|pattern| Regex::new(pattern).expect("the pattern compiles"))
        .collect()
}

fn sent(text: &str) -> bool {
    patterns().iter().any(|pattern| pattern.is_match(text))
}

#[test]
fn the_selected_text_is_answered_with_its_readings_and_done() {
    let mut extension = start();

    extension.send(ToExtension::SelectedText {
        id: 6,
        text: r#"{"a":[1,2]}"#.into(),
    });

    let FromExtension::Readings {
        selected_text: 6,
        readings,
        done: true,
    } = extension.recv()
    else {
        panic!("Readings for the Selected text 6, done");
    };
    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].sort, "json");
}

#[test]
fn text_it_cant_read_is_answered_done_with_no_reading() {
    let mut extension = start();

    extension.send(ToExtension::SelectedText {
        id: 7,
        text: "#nothing to read".into(),
    });

    assert_eq!(
        extension.recv(),
        FromExtension::Readings {
            selected_text: 7,
            readings: Vec::new(),
            done: true
        }
    );
}

#[test]
fn a_query_typed_in_its_app_is_answered_at_once() {
    let mut extension = start();

    extension.send(ToExtension::LiveQuery {
        id: 3,
        query: "Hello World".into(),
        prefix: Some("text ".into()),
    });

    let FromExtension::LiveResults {
        live_query: 3,
        results,
        done: true,
    } = extension.recv()
    else {
        panic!("Live results for the query 3, done");
    };
    assert_eq!(results[0].item.title, "HELLO WORLD");
}

#[test]
fn a_reading_copies_and_pastes_what_it_carries() {
    let mut extension = start();

    extension.start_run(1, "copy-pretty", text(r#"{"a":1}"#), BTreeMap::new());
    assert_eq!(
        extension.outcome(1, |_| false),
        Outcome::Copy(Clipboard::Text("{\n  \"a\": 1\n}".into()))
    );

    extension.start_run(2, "paste-hsl", text("#ff8800"), BTreeMap::new());
    assert_eq!(
        extension.outcome(2, |_| false),
        Outcome::Paste(Clipboard::Text("hsl(32, 100%, 50%)".into()))
    );
}

#[test]
fn a_contributed_transform_copies_the_text_transformed() {
    let mut extension = start();

    extension.start_run(4, "upper", text("straße"), BTreeMap::new());

    assert_eq!(
        extension.outcome(4, |_| false),
        Outcome::Copy(Clipboard::Text("STRASSE".into()))
    );
}

#[test]
fn count_shows_the_counts_and_keeps_the_menu_open() {
    let mut extension = start();

    extension.start_run(5, "count", text("one two"), BTreeMap::new());

    let FromExtension::ReplaceView { view, with } = extension.recv() else {
        panic!("the counts replace the View that shows them");
    };
    assert_eq!(view, "counts");
    assert_eq!(with.id, "counts");
    assert_eq!(extension.outcome(5, |_| false), Outcome::KeepOpen);
}

#[test]
fn a_count_copies_the_number_its_id_carries() {
    let mut extension = start();
    let count = ItemRef {
        id: "count:words:3".into(),
        kind: ItemKind::Namespaced(NamespacedKind::new("text-tools.count").unwrap()),
    };

    extension.start_run(9, "copy", count, BTreeMap::new());

    assert_eq!(
        extension.outcome(9, |_| false),
        Outcome::Copy(Clipboard::Text("3".into()))
    );
}

#[test]
fn an_action_that_cant_run_fails_without_the_text() {
    let mut extension = start();

    extension.start_run(8, "copy-hex", text("secret words"), BTreeMap::new());

    let Outcome::Failed { message } = extension.outcome(8, |_| false) else {
        panic!("the Action fails");
    };
    assert!(!message.contains("secret"), "{message}");
}

#[test]
fn the_patterns_send_every_shape_it_reads() {
    for text in [
        r#"{"a":1}"#,
        " [1, 2]\n",
        "[{}]",
        "{\r\n  \"a\": [\r\n    true\r\n  ]\r\n}",
        "#f80",
        "#ABC",
        "#ff8800",
        "#ff880080",
        "#123456",
        "#333",
        "#000",
        "#1234",
        "#12345678",
        "rgb(255, 136, 0)",
        "RGBA(255 136 0 / 50%)",
        "hsl(32, 100%, 50%)",
        "hsla(0.5turn 100% 50%)",
        "aGVsbG8gd29ybGQ=",
        "aGVsbG8=",
        "aGVsbA==",
        "SGVsbG8gV29ybGQh",
        "c3ViamVjdHM_X2Q",
        "aGVsbG8g\r\nd29ybGQ=",
        "emHFvMOzxYLEhyBnxJnFm2zEhQ==",
        "hello%20world",
        "https://example.org/?q=caf%C3%A9",
    ] {
        assert!(sent(text), "{text:?} isn't sent");
    }
}

#[test]
fn no_word_or_sentence_is_sent() {
    for text in [
        "hello",
        "Wonderful",
        "username",
        "internationalization",
        "JavaScript",
        "hello world",
        "The quick brown fox.",
        "#12345",
        "#hashtag",
        "[citation needed]",
        "{ curly }",
        "x86_64",
        "Keylog12",
        "Window10",
        "v2",
        "100% sure",
        "50%25 off",
        r#"printf("%3d\n", n)"#,
        "rgb",
        "rgb(a) and more",
    ] {
        assert!(!sent(text), "{text:?} is sent");
    }
}

#[test]
fn what_it_reads_the_patterns_send() {
    let texts = [
        r#"{"a":[1,2]}"#,
        "#ff8800",
        "#f80",
        "#333",
        "rgb(1 2 3)",
        "hsl(1, 2%, 3%)",
        "aGVsbG8gd29ybGQ=",
        "aGVsbG8g\nd29ybGQ=",
        "aGVsbG8=",
        "caf%C3%A9",
        "a%20b%2Fc",
    ];
    for text in texts {
        assert!(!kotodama_text_tools::readings(text).is_empty(), "{text:?} reads");
        assert!(sent(text), "{text:?} isn't sent");
    }
}

#[test]
fn the_longest_selected_text_is_answered() {
    let mut extension = start();
    let json = format!("[{}]", vec![r#"{"k": "v"}"#; MAX_INPUT / 12].join(","));
    assert!(json.len() <= MAX_INPUT);

    extension.send(ToExtension::SelectedText { id: 9, text: json });

    let FromExtension::Readings {
        selected_text: 9,
        readings,
        done: true,
    } = extension.recv()
    else {
        panic!("Readings for the Selected text 9, done");
    };
    assert_eq!(readings.len(), 1);
}

#[test]
fn every_contributed_action_is_on_text_and_runs() {
    let manifest = manifest();
    let ids: Vec<&str> = (manifest.contributed_actions.iter())
        .map(|contributed| contributed.action.id.as_str())
        .collect();

    assert_eq!(ids, ["upper", "lower", "title", "trim", "sort", "count"]);
    for contributed in &manifest.contributed_actions {
        assert_eq!(contributed.to.kind().map(KindName::as_str), Some("text"));
        assert!(!contributed.action.keywords.is_empty(), "{}", contributed.action.id);
        let on = ItemRef {
            id: "selected-text".into(),
            kind: ItemKind::Text { text: "b\na".into() },
        };
        assert!(kotodama_text_tools::run(&contributed.action.id, &on).is_ok());
    }
}

#[test]
fn its_app_answers_what_is_typed_and_the_search_asks_it_nothing() {
    let manifest = manifest();

    assert_eq!(manifest.word.as_deref(), Some("text"));
    assert!(!manifest.in_search);
    assert_eq!(manifest.live_query.map(|live| live.debounce_ms), Some(0));
}
