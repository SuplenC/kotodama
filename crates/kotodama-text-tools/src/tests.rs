use kotodama_protocol::Clipboard;
use kotodama_protocol::Item;
use kotodama_protocol::ItemKind;
use kotodama_protocol::ItemRef;
use kotodama_protocol::NamespacedKind;
use kotodama_protocol::Outcome;
use kotodama_protocol::Reading;
use kotodama_protocol::ViewContent;

use super::*;

/// The text an Item carries for its Actions.
fn payload(item: &Item) -> &str {
    match &item.kind {
        ItemKind::Text { text } => text,
        other => panic!("an Item of the kind {other:?}"),
    }
}

fn action_ids(item: &Item) -> Vec<&str> {
    item.actions.iter().map(|action| action.id.as_str()).collect()
}

/// The Selected text's row, `text`, as an Action runs on it.
fn text(text: &str) -> ItemRef {
    ItemRef {
        id: "selected-text".into(),
        kind: ItemKind::Text { text: text.into() },
    }
}

/// What the Action `action` on `on` copies.
fn copied(action: &str, on: &str) -> String {
    match run(action, &text(on)) {
        Ok(Ran::Done(Outcome::Copy(Clipboard::Text(copied)))) => copied,
        other => panic!("{action} copies nothing: {other:?}"),
    }
}

/// The one Reading of `text`.
fn reading(text: &str) -> Reading {
    let mut readings = readings(text);
    assert_eq!(readings.len(), 1, "{text:?} has one Reading");
    readings.remove(0)
}

fn titles(results: &[kotodama_protocol::LiveResult]) -> Vec<&str> {
    results.iter().map(|result| result.item.title.as_str()).collect()
}

fn subtitles(results: &[kotodama_protocol::LiveResult]) -> Vec<&str> {
    (results.iter())
        .map(|result| result.item.subtitle.as_deref().unwrap_or_default())
        .collect()
}

#[test]
fn minified_json_reads_as_pretty_printed() {
    let json = reading(r#"{"a":[1,2]}"#);

    assert_eq!(json.sort, "json");
    assert_eq!(json.item.title, r#"{ ⏎ "a": [ ⏎ 1, ⏎ 2 ⏎ ] ⏎ }"#);
    assert_eq!(action_ids(&json.item), ["copy-pretty", "paste-pretty"]);
    assert_eq!(
        copied("copy-pretty", payload(&json.item)),
        "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
    );
}

#[test]
fn pretty_printed_json_reads_as_minified() {
    let json = reading("{\n  \"a\": 1,\n  \"b\": 2\n}\n");

    assert_eq!(json.item.title, r#"{"a":1,"b":2}"#);
    assert_eq!(action_ids(&json.item), ["copy-minified", "paste-minified"]);
    assert_eq!(copied("copy-minified", payload(&json.item)), r#"{"a":1,"b":2}"#);
}

#[test]
fn json_in_neither_style_offers_both() {
    let json = reading(r#"{ "a": 1, "b": 2 }"#);

    assert_eq!(action_ids(&json.item), ["copy-pretty", "paste-pretty", "copy-minified"]);
}

#[test]
fn json_too_long_to_pretty_print_reads_as_minified() {
    let text = format!(
        "{} {} {}",
        "[".repeat(100),
        vec!["0"; 15_000].join(", "),
        "]".repeat(100)
    );
    assert!(text.len() <= MAX_INPUT);

    let json = reading(&text);

    assert_eq!(action_ids(&json.item), ["copy-minified", "paste-minified"]);
    assert_eq!(
        copied("copy-minified", payload(&json.item)).len(),
        text.len() - 14_999 - 2
    );
    assert_eq!(run("copy-pretty", &json.item.to_ref()), Err(RunError::TooLong));
}

#[test]
fn the_longest_minified_flat_json_reads_as_pretty_printed() {
    let array = format!("[{}]", vec!["0"; MAX_INPUT / 2 - 1].join(","));
    assert!(array.len() <= MAX_INPUT);

    let json = reading(&array);

    assert_eq!(action_ids(&json.item), ["copy-pretty", "paste-pretty"]);
    // Each `0,` takes a line of its own, indented: two and a half times the
    // array.
    assert_eq!(
        copied("copy-pretty", payload(&json.item)).len(),
        "[\n".len() + (MAX_INPUT / 2 - 1) * "  0,\n".len() - 1 + "]".len()
    );
}

#[test]
fn minified_json_whose_pretty_form_is_past_the_longest_result_has_no_reading() {
    let text = format!(
        "{}{}{}",
        "[".repeat(1000),
        vec!["0"; 20_000].join(","),
        "]".repeat(1000)
    );
    assert!(text.len() <= MAX_INPUT);

    assert!(readings(&text).is_empty());
}

#[test]
fn a_colour_reads_in_the_other_notations() {
    let hex = reading("#ff8800");
    assert_eq!(hex.sort, "colour");
    assert_eq!(hex.item.title, "rgb(255, 136, 0)");
    assert_eq!(hex.item.subtitle.as_deref(), Some("Colour · hsl(32, 100%, 50%)"));
    assert_eq!(action_ids(&hex.item), ["copy-rgb", "paste-rgb", "copy-hsl"]);
    assert_eq!(copied("copy-hsl", payload(&hex.item)), "hsl(32, 100%, 50%)");

    let rgb = reading("rgb(255, 136, 0)");
    assert_eq!(rgb.item.title, "#ff8800");
    assert_eq!(action_ids(&rgb.item), ["copy-hex", "paste-hex", "copy-hsl"]);

    let hsl = reading("hsl(32, 100%, 50%)");
    assert_eq!(hsl.item.title, "#ff8800");
    assert_eq!(action_ids(&hsl.item), ["copy-hex", "paste-hex", "copy-rgb"]);
    assert_eq!(copied("copy-rgb", payload(&hsl.item)), "rgb(255, 136, 0)");
}

#[test]
fn a_hex_code_of_digits_alone_reads_as_a_colour() {
    let grey = reading("#333");

    assert_eq!(grey.sort, "colour");
    assert_eq!(grey.item.title, "rgb(51, 51, 51)");
}

#[test]
fn base64_reads_as_its_text() {
    let decoded = reading("aGVsbG8gd29ybGQ=");

    assert_eq!(decoded.sort, "base64");
    assert_eq!(decoded.item.title, "hello world");
    assert_eq!(payload(&decoded.item), "hello world");
    assert_eq!(action_ids(&decoded.item), ["copy", "paste"]);
}

#[test]
fn percent_encoding_reads_as_its_text() {
    let decoded = reading("caf%C3%A9%20au%20lait");

    assert_eq!(decoded.sort, "percent");
    assert_eq!(decoded.item.title, "café au lait");
    assert_eq!(payload(&decoded.item), "café au lait");
}

#[test]
fn ordinary_text_has_no_reading() {
    for text in [
        "",
        "   ",
        "hello world",
        "Hello",
        "username",
        "#12345",
        "[citation needed]",
        "[1]",
        "{}",
        "100%",
        "rgb",
    ] {
        assert!(readings(text).is_empty(), "{text:?}");
    }
}

#[test]
fn text_past_the_longest_read_has_no_reading() {
    let text = "%20".repeat(MAX_INPUT / 3 + 1);

    assert!(readings(&text).is_empty());
}

#[test]
fn every_reading_is_one_the_daemon_takes_and_holds_nothing_of_the_text_in_its_id() {
    let texts = [
        r#"{"secret":[1,2]}"#,
        "#abcdef",
        "rgba(1, 2, 3, 0.5)",
        "c2VjcmV0IHRleHQ=",
        "secret%20text",
        "JTdCJTIyYSUyMiUzQTElN0Q=",
    ];
    for text in texts {
        let readings = readings(text);
        assert!(!readings.is_empty(), "{text}");
        assert!(readings.len() <= 16);
        for reading in &readings {
            let item = &reading.item;
            assert!(kotodama_protocol::is_valid_name(&reading.sort), "{}", reading.sort);
            assert!(matches!(item.kind, ItemKind::Text { .. }));
            assert!(payload(item).len() <= MAX_INPUT);
            assert!(item.id.starts_with("selected:"), "{}", item.id);
            assert!(
                !item.id.contains("secret") && !item.id.contains(text.trim()),
                "{}",
                item.id
            );
            assert!(!item.keywords.is_empty());
            assert_eq!(item.actions[0].title, "Copy Result");
            assert_eq!(item.actions[1].title, "Paste Result");
            assert!(item.title.chars().count() <= TITLE_CHARS + 1);
            assert!(!item.title.contains('\n'));
        }
        let mut ids: Vec<&str> = readings.iter().map(|reading| reading.item.id.as_str()).collect();
        ids.dedup();
        assert_eq!(ids.len(), readings.len());
    }
}

#[test]
fn each_action_of_a_reading_runs_on_what_it_carries() {
    for text in [r#"{"a":[1,2]}"#, "#ff8800", "aGVsbG8gd29ybGQ=", "a%20b"] {
        for reading in readings(text) {
            for action in &reading.item.actions {
                assert!(
                    run(&action.id, &reading.item.to_ref()).is_ok(),
                    "{} on {text}",
                    action.id
                );
            }
        }
    }
}

#[test]
fn copy_and_paste_keep_the_text_as_it_is() {
    assert_eq!(copied("copy", "  as is \n"), "  as is \n");
    assert_eq!(
        run("paste", &text("as is")),
        Ok(Ran::Done(Outcome::Paste(Clipboard::Text("as is".into()))))
    );
    assert_eq!(
        run("paste-hex", &text("rgb(255, 136, 0)")),
        Ok(Ran::Done(Outcome::Paste(Clipboard::Text("#ff8800".into()))))
    );
}

#[test]
fn the_contributed_transforms_copy_the_text_transformed() {
    assert_eq!(copied("upper", "straße"), "STRASSE");
    assert_eq!(copied("lower", "HeLLo"), "hello");
    assert_eq!(copied("title", "hello wORLD"), "Hello World");
    assert_eq!(copied("trim", "  a b \r\n"), "a b");
    assert_eq!(copied("sort", "b\r\na\r\n"), "a\r\nb\r\n");
}

#[test]
fn count_shows_the_counts_in_a_list_view() {
    let Ok(Ran::Counts(view)) = run("count", &text("one two\nthree")) else {
        panic!("count shows a View");
    };

    assert_eq!(view.id, COUNTS_VIEW);
    let ViewContent::List {
        items, filters_itself, ..
    } = view.content
    else {
        panic!("a list View");
    };
    assert!(!filters_itself);
    let titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["13 characters", "3 words", "2 lines"]);
    assert_eq!(
        run("copy", &items[1].to_ref()),
        Ok(Ran::Done(Outcome::Copy(Clipboard::Text("3".into()))))
    );
    assert_eq!(
        run("paste", &items[0].to_ref()),
        Ok(Ran::Done(Outcome::Paste(Clipboard::Text("13".into()))))
    );
    assert!(items.iter().all(|item| !item.id.contains("one")));
}

#[test]
fn a_count_is_of_the_extensions_own_kind_and_carries_only_its_number() {
    let Ok(Ran::Counts(view)) = run("count", &text("one two\nthree")) else {
        panic!("count shows a View");
    };
    let ViewContent::List { items, .. } = view.content else {
        panic!("a list View");
    };
    let typed_counts: Vec<Item> = (typed("one two").into_iter())
        .map(|result| result.item)
        .filter(|item| item.subtitle.as_deref() == Some("Count"))
        .collect();
    assert_eq!(typed_counts.len(), 3);

    for item in items.iter().chain(&typed_counts) {
        assert_eq!(item.kind.name(), "text-tools.count", "{}", item.title);
        let number = item.title.split(' ').next().unwrap();
        assert!(item.id.ends_with(&format!(":{number}")), "{}", item.id);
        assert!(!item.id.contains("one"), "{}", item.id);
    }
}

#[test]
fn one_of_each_is_counted_in_the_singular() {
    let Ok(Ran::Counts(view)) = run("count", &text("a")) else {
        panic!("count shows a View");
    };
    let ViewContent::List { items, .. } = view.content else {
        panic!("a list View");
    };

    let titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["1 character", "1 word", "1 line"]);
}

#[test]
fn an_action_fails_without_a_word_of_the_text() {
    let other = ItemRef {
        id: "note".into(),
        kind: ItemKind::Namespaced(NamespacedKind::new("notes.note").unwrap()),
    };
    let long = "x".repeat(MAX_INPUT + 1);
    let failures = [
        (run("upper", &other), RunError::NotText),
        (run("copy-pretty", &text("secret words")), RunError::NotJson),
        (run("copy-hex", &text("secret words")), RunError::NotColour),
        (
            run("frobnicate", &text("secret words")),
            RunError::NoAction("frobnicate".into()),
        ),
        (run("upper", &text(&long)), RunError::TooLong),
    ];

    for (ran, error) in failures {
        assert_eq!(ran.as_ref().err(), Some(&error));
        let message = error.to_string();
        assert!(!message.contains("secret") && !message.contains("xxx"), "{message}");
    }
}

#[test]
fn typed_text_gets_its_transforms_and_counts() {
    let results = typed("Hello World");

    assert_eq!(
        titles(&results),
        ["HELLO WORLD", "hello world", "11 characters", "2 words", "1 line"]
    );
    for result in &results {
        assert!(!result.answer);
        assert!(!result.item.id.contains("Hello"), "{}", result.item.id);
        assert!(result.item.id.starts_with("typed:"), "{}", result.item.id);
        for action in &result.item.actions {
            assert!(run(&action.id, &result.item.to_ref()).is_ok(), "{}", action.id);
        }
    }
    assert_eq!(copied("copy-upper", payload(&results[0].item)), "HELLO WORLD");
}

#[test]
fn typed_text_with_whitespace_around_and_lines_is_trimmed_and_sorted() {
    let results = typed("b\r\na  ");
    let titles = titles(&results);

    assert!(titles.contains(&"b ⏎ a"), "{titles:?}");
    assert!(titles.contains(&"a ⏎ b"), "{titles:?}");
    let sorted = results.iter().find(|result| result.item.id == "typed:sort").unwrap();
    assert_eq!(copied("copy-sort", payload(&sorted.item)), "a  \r\nb");
}

#[test]
fn rows_keep_their_places_while_the_user_types() {
    let text = "hello world";

    for end in 1..=text.len() {
        let typed_so_far = &text[..end];
        assert_eq!(
            subtitles(&typed(typed_so_far)),
            ["Uppercase", "Title Case", "Count", "Count", "Count"],
            "{typed_so_far:?}"
        );
    }
}

#[test]
fn rows_that_come_and_go_follow_those_always_there() {
    let results = typed("  b\na  ");

    assert_eq!(
        subtitles(&results),
        [
            "Uppercase",
            "Title Case",
            "Count",
            "Count",
            "Count",
            "Trimmed",
            "Lines Sorted"
        ]
    );
    assert!(results.windows(2).all(|pair| pair[0].score > pair[1].score));
}

#[test]
fn whitespace_typing_leaves_at_the_end_is_not_trimmed_but_a_pasted_one_is() {
    for text in ["hello ", "hello   "] {
        assert!(!subtitles(&typed(text)).contains(&"Trimmed"), "{text:?}");
    }
    for text in [" hello", "hello\n", "hello\t", "a\nb "] {
        assert!(subtitles(&typed(text)).contains(&"Trimmed"), "{text:?}");
    }
}

#[test]
fn what_typed_text_reads_as_is_the_answer() {
    for (text, answer) in [
        ("aGVsbG8gd29ybGQ=", "hello world"),
        ("#ff8800", "rgb(255, 136, 0)"),
        (r#"{"a":[1,2]}"#, r#"{ ⏎ "a": [ ⏎ 1, ⏎ 2 ⏎ ] ⏎ }"#),
    ] {
        let results = typed(text);

        let answers: Vec<&str> = (results.iter())
            .filter(|result| result.answer)
            .map(|result| result.item.title.as_str())
            .collect();
        assert_eq!(answers, [answer], "{text}");
        assert!(results[0].answer, "{text}");
    }
}

#[test]
fn text_that_reads_as_nothing_has_no_answer() {
    for text in ["hello world", "12345", "Keylog12"] {
        assert!(typed(text).iter().all(|result| !result.answer), "{text}");
    }
}

#[test]
fn a_case_row_equal_to_the_typed_text_is_not_shown() {
    assert_eq!(
        subtitles(&typed("hello world")),
        ["Uppercase", "Title Case", "Count", "Count", "Count"]
    );
    assert_eq!(
        subtitles(&typed("HELLO")),
        ["Lowercase", "Title Case", "Count", "Count", "Count"]
    );
    assert_eq!(
        subtitles(&typed("Hello World")),
        ["Uppercase", "Lowercase", "Count", "Count", "Count"]
    );
    assert!(!subtitles(&typed("#ff8800")).contains(&"Lowercase"));
}

#[test]
fn text_with_no_cased_letter_has_no_case_rows() {
    for text in ["12345", "日本語", "— !? —"] {
        assert_eq!(subtitles(&typed(text)), ["Count", "Count", "Count"], "{text}");
    }
}

#[test]
fn nothing_typed_gets_nothing() {
    assert!(typed("").is_empty());
    assert!(typed(" \r\n ").is_empty());
    assert!(typed(&"x".repeat(MAX_INPUT + 1)).is_empty());
}

#[test]
fn the_longest_typed_text_gets_results_bounded_by_its_length() {
    let text = "ß".repeat(MAX_INPUT / 2);
    let results = typed(&text);

    assert!(!results.is_empty());
    for result in &results {
        if let ItemKind::Text { text } = &result.item.kind {
            assert!(text.len() <= MAX_INPUT);
        }
        assert!(result.item.title.chars().count() <= TITLE_CHARS + 1);
    }
    // `ß` and its uppercase `SS` both take two bytes.
    assert_eq!(copied("upper", &text).len(), text.len());
}

#[test]
fn a_preview_is_one_line() {
    assert_eq!(preview("a\n    b"), "a ⏎ b");
    assert_eq!(preview("a  \r\n\r\n  b"), "a ⏎ b");
    assert_eq!(preview("x\r\ny"), "x ⏎ y");
    assert_eq!(preview("a\tb\u{7}c"), "a b c");
    assert_eq!(preview("  padded  "), "padded");
    assert_eq!(preview(""), "");
}

#[test]
fn a_long_preview_is_cut_with_an_ellipsis() {
    let long = "é".repeat(TITLE_CHARS + 10);

    let cut = preview(&long);

    assert_eq!(cut.chars().count(), TITLE_CHARS + 1);
    assert!(cut.ends_with('…'));
    assert_eq!(preview(&"é".repeat(TITLE_CHARS)), "é".repeat(TITLE_CHARS));
}
