//! From the Selected text to rows: which Extensions are asked for Readings
//! and what is taken from them, the Daemon's own row for the text, and what
//! running an Action on either does and keeps. The order of the rows is in
//! `ranking.rs`. The desktop is faked, as in `selected_text.rs`.

#[path = "support/harness.rs"]
#[expect(dead_code, reason = "each test uses part of the harness")]
mod harness;
#[path = "support/selected.rs"]
#[expect(dead_code, reason = "each test uses part of the desk")]
mod selected;

use std::path::PathBuf;
use std::time::Duration;

use harness::*;
use kotodama_protocol::*;
use kotodamad::daemon::Event;
use kotodamad::daemon::Output;
use kotodamad::discovery::Found;
use kotodamad::usage::Used;
use selected::*;

const SUM: &str = "475,237 - 331,601";

/// A desk with the calculator, which reads sums, and `more`, all up.
fn calculator_desk(more: Vec<Found>, config: &str) -> (Desk, Vec<Ext>) {
    let mut extensions = vec![reader("calculator", &[r"\d"])];
    extensions.extend(more);
    let count = extensions.len();
    let mut d = desk_with(extensions, config);
    let exts = (0..count).map(|n| d.h.up(n)).collect();
    d.menu.drain();
    (d, exts)
}

/// Opens on `text` and has the calculator answer with the sum.
fn open_on_sum(d: &mut Desk, calculator: &Ext) -> u64 {
    let id = d.open_on(SUM, SECOND);
    d.readings(
        calculator,
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );
    id
}

#[test]
fn a_manifest_whose_pattern_isnt_a_regular_expression_is_refused() {
    let manifest =
        Manifest::from_toml("name = \"calculator\"\ncommand = [\"x\"]\n[selected_text]\npatterns = ['(']").unwrap();

    let refused = Found::new(manifest, PathBuf::from("/ext")).unwrap_err();

    assert!(refused.to_string().contains("`(`"), "{refused}");
}

#[test]
fn the_text_goes_to_each_extension_whose_pattern_matches() {
    let (mut d, exts) = calculator_desk(vec![reader("colours", &["^#[0-9a-f]{6}$"])], "");

    d.open_on(SUM, SECOND);

    let [(_, text)] = &sent_text(&exts[0])[..] else {
        panic!("the calculator gets the text once");
    };
    assert_eq!(text, SUM);
    assert_eq!(sent_text(&exts[1]), []);
}

#[test]
fn a_refused_extension_is_never_sent_the_text() {
    let (mut d, exts) = calculator_desk(vec![], "[selected_text]\nrefused = [\"calculator\"]");

    d.open_on(SUM, SECOND);

    assert_eq!(sent_text(&exts[0]), []);
    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
}

#[test]
fn an_extension_that_says_it_cant_do_anything_is_not_asked() {
    let (mut d, exts) = calculator_desk(vec![], "");
    d.h.send(
        &exts[0],
        FromExtension::Status {
            usable: false,
            note: None,
        },
    );

    d.open_on(SUM, SECOND);

    assert_eq!(sent_text(&exts[0]), []);
}

#[test]
fn an_extension_that_isnt_running_is_not_asked() {
    let mut d = desk_with(vec![reader("calculator", &[r"\d"])], "");

    d.open_on(SUM, SECOND);

    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
}

#[test]
fn an_open_with_no_fresh_text_sends_nothing() {
    let (mut d, exts) = calculator_desk(vec![], "");

    d.toggle();

    assert_eq!(sent_text(&exts[0]), []);
    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
}

#[test]
fn the_open_waits_for_every_extension_asked_to_be_done() {
    let (mut d, exts) = calculator_desk(vec![reader("units", &[r"\d"])], "");
    let id = d.open_on(SUM, SECOND);

    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );
    assert_eq!(d.asked(), []);
    d.h.send(
        &exts[1],
        FromExtension::Readings {
            selected_text: id,
            readings: vec![],
            done: false,
        },
    );
    assert_eq!(d.asked(), []);
    d.readings(&exts[1], id, vec![]);

    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
}

#[test]
fn the_rows_reach_the_menu_before_it_is_asked_to_open() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);

    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );

    let got = d.got();
    assert_eq!(got.last().map(String::as_str), Some("Toggle"), "{got:?}");
    assert!(got[got.len() - 2].contains("143,636"), "{got:?}");
}

#[test]
fn a_slow_extension_holds_the_open_for_the_budget_alone() {
    let (mut d, _exts) = calculator_desk(vec![], "");
    d.open_on(SUM, SECOND);

    d.h.advance(BUDGET.checked_sub(Duration::from_millis(2)).unwrap());
    assert_eq!(d.asked(), []);
    d.h.advance(Duration::from_millis(2));

    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
}

#[test]
fn the_budget_runs_from_the_request_not_from_the_text() {
    let (mut d, _exts) = calculator_desk(vec![], "");
    d.highlight();
    d.toggle();
    let (id, deadline) = *d.reads().last().unwrap();
    d.h.advance(Duration::from_millis(20));

    d.answer(id, Some(SUM));

    assert_eq!(d.h.daemon.next_deadline(), Some(deadline));
}

#[test]
fn readings_for_an_earlier_open_are_dropped() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let first = d.open_on(SUM, SECOND);
    d.h.advance(BUDGET);
    d.show_and_hide();
    let second = d.open_on(SUM, SECOND);
    d.menu.drain();

    d.readings(
        &exts[0],
        first,
        vec![reading("calculator", "old", "old sum", "maths", &[])],
    );
    d.readings(
        &exts[0],
        second,
        vec![reading("calculator", "sum", "143,636", "maths", &[])],
    );

    assert!(!row_titles(&d.rows()).contains(&"old sum"));
}

#[test]
fn readings_from_an_extension_not_asked_are_dropped() {
    let (mut d, exts) = calculator_desk(vec![reader("colours", &["^#[0-9a-f]{6}$"])], "");
    let id = d.open_on(SUM, SECOND);

    d.readings(&exts[1], id, vec![reading("colours", "red", "Red", "colour", &[])]);
    d.readings(&exts[0], id, vec![]);

    assert!(!row_titles(&d.rows()).contains(&"Red"));
}

#[test]
fn a_reading_whose_sort_isnt_a_name_is_rejected_and_the_rest_kept() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);
    exts[0].drain();

    d.readings(
        &exts[0],
        id,
        vec![
            reading("calculator", "bad", "Bad", "Maths!", &[]),
            reading("calculator", "sum", "143,636", "maths", &[]),
        ],
    );

    let reasons = rejected(&exts[0]);
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(
        reasons[0].contains("`bad`") && reasons[0].contains("Maths!"),
        "{reasons:?}"
    );
    let rows = d.rows();
    assert!(row_titles(&rows).contains(&"143,636"));
    assert!(!row_titles(&rows).contains(&"Bad"));
}

#[test]
fn a_reading_of_another_extensions_kind_is_rejected() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);
    exts[0].drain();

    d.readings(&exts[0], id, vec![reading("web-search", "link", "Open", "link", &[])]);

    assert_eq!(rejected(&exts[0]).len(), 1);
    assert!(!row_titles(&d.rows()).contains(&"Open"));
}

#[test]
fn the_plain_row_is_the_daemons_own_result_of_kind_text() {
    let mut d = desk("");

    d.open_on("hello\nworld", SECOND);

    let rows = d.rows();
    let row = plain_row(&rows).expect("the plain row shows");
    assert_eq!(row.item.title, "hello");
    assert_eq!(
        row.item.kind,
        ItemKind::Text {
            text: "hello\nworld".into()
        }
    );
    assert_eq!(row.item.actions[0].id, "copy");
}

#[test]
fn a_front_end_gets_the_text_cut_to_its_first_kilobyte_on_a_character_boundary() {
    let mut d = desk("");
    let long = "é".repeat(2000);

    d.open_on(&long, SECOND);

    let rows = d.rows();
    let ItemKind::Text { text } = &plain_row(&rows).unwrap().item.kind else {
        panic!("the plain row is of kind text");
    };
    assert_eq!(text, &"é".repeat(512));
}

#[test]
fn the_plain_row_offers_the_contributed_actions_on_text() {
    let (mut d, _exts) = calculator_desk(
        vec![text_action("translate", "translate", "Translate", &["translate"])],
        "",
    );

    d.open_on("bonjour", SECOND);

    let rows = d.rows();
    let row = plain_row(&rows).unwrap();
    let offered: Vec<(&str, &str)> = (row.contributed.iter())
        .map(|offered| (offered.extension.as_str(), offered.action.id.as_str()))
        .collect();
    assert_eq!(offered, [("translate", "translate")]);
}

#[test]
fn enter_on_the_plain_row_runs_the_web_search_when_it_is_on_offer() {
    let (mut d, _exts) = calculator_desk(
        vec![text_action("web-search", "search", "Search the Web", &["search"])],
        "",
    );

    d.open_on("bonjour", SECOND);

    let rows = d.rows();
    assert_eq!(
        plain_row(&rows).unwrap().primary,
        Some(ActionRef {
            extension: "web-search".into(),
            id: "search".into(),
        })
    );
}

#[test]
fn without_the_primary_action_on_offer_enter_copies() {
    let mut d = desk("");

    d.open_on("bonjour", SECOND);

    let rows = d.rows();
    let row = plain_row(&rows).unwrap();
    assert_eq!(row.primary, None);
    assert_eq!(row.item.actions[0].id, "copy");
}

#[test]
fn primary_action_names_what_enter_runs() {
    let (mut d, _exts) = calculator_desk(
        vec![
            text_action("web-search", "search", "Search the Web", &["search"]),
            text_action("translate", "translate", "Translate", &["translate"]),
        ],
        "[selected_text]\nprimary_action = \"translate/translate\"",
    );

    d.open_on("bonjour", SECOND);

    let rows = d.rows();
    assert_eq!(
        plain_row(&rows).unwrap().primary,
        Some(ActionRef {
            extension: "translate".into(),
            id: "translate".into(),
        })
    );
}

#[test]
fn a_refused_extensions_actions_are_withheld_from_the_plain_row() {
    let (mut d, _exts) = calculator_desk(
        vec![text_action("web-search", "search", "Search the Web", &["search"])],
        "[selected_text]\nrefused = [\"web-search\"]",
    );
    d.open_on("bonjour", SECOND);

    let rows = d.rows();
    let row = plain_row(&rows).unwrap();
    assert_eq!(row.contributed, []);
    assert_eq!(row.primary, None);

    d.run("kotodama", PLAIN_ROW, "web-search", "search");
    assert!(
        d.menu
            .drain()
            .iter()
            .any(|message| matches!(message, ToFrontEnd::ActionFailed { .. }))
    );
}

#[test]
fn contributed_actions_never_reach_a_reading_even_of_kind_text() {
    let (mut d, exts) = calculator_desk(
        vec![text_action("web-search", "search", "Search the Web", &["search"])],
        "",
    );
    let id = d.open_on(SUM, SECOND);
    let mut read = reading("calculator", "sum", "143,636", "maths", &["sum"]);
    read.item.kind = ItemKind::Text { text: "143636".into() };

    d.readings(&exts[0], id, vec![read]);
    let rows = d.rows();
    let row = rows.iter().find(|row| row.item.title == "143,636").unwrap();
    assert_eq!(row.contributed, []);

    d.run("calculator", "sum", "web-search", "search");
    assert_eq!(sent_text(&exts[1]), []);
    assert!(
        !exts[1]
            .drain()
            .iter()
            .any(|message| matches!(message, ToExtension::RunAction { .. }))
    );
}

#[test]
fn copy_on_the_plain_row_copies_the_text_and_offers_it_again() {
    let mut d = desk("");
    d.open_on("bonjour", SECOND);

    d.run("kotodama", PLAIN_ROW, "kotodama", "copy");

    assert_eq!(
        d.h.outputs.0.borrow().last(),
        Some(&Output::Copy(Clipboard::Text("bonjour".into())))
    );
    d.show_and_hide();
    d.toggle();
    assert_eq!(d.reads().len(), 2);
}

#[test]
fn front_ends_that_never_asked_for_the_menu_end_no_open_as_they_close_or_leave() {
    let mut d = desk("");
    d.show_and_hide();
    let screen = d.h.front_end();
    d.h.query(&screen, "");
    d.open_on("bonjour", SECOND);
    d.menu_says(FromFrontEnd::Shown);
    // `kotodama check` reads the Status, answers a Close, and hangs up.
    let (check, greeting) = d.h.greeted_front_end(64);
    assert!(
        greeting
            .iter()
            .any(|message| matches!(message, ToFrontEnd::Status { .. }))
    );

    d.h.front_end_sends(&check, FromFrontEnd::Closed);
    d.h.event(Event::FrontEndDown { front_end: check.id });
    d.h.front_end_sends(&screen, FromFrontEnd::Hidden);

    assert!(plain_row(&d.typed("")).is_some());
    d.run("kotodama", PLAIN_ROW, "kotodama", "copy");
    assert_eq!(
        d.h.outputs.0.borrow().last(),
        Some(&Output::Copy(Clipboard::Text("bonjour".into())))
    );
}

#[test]
fn a_contributed_action_on_the_plain_row_gets_the_text_whole() {
    let (mut d, exts) = calculator_desk(
        vec![text_action("web-search", "search", "Search the Web", &["search"])],
        "",
    );
    let long = "é".repeat(2000);
    d.open_on(&long, SECOND);
    exts[1].drain();

    d.run("kotodama", PLAIN_ROW, "web-search", "search");

    let run = exts[1].drain().into_iter().find_map(|message| match message {
        ToExtension::RunAction { action, item, .. } => Some((action, item)),
        _ => None,
    });
    let (action, item) = run.expect("web-search runs its Action");
    assert_eq!(action, "search");
    assert_eq!(item.id, PLAIN_ROW);
    assert_eq!(item.kind, ItemKind::Text { text: long });
}

#[test]
fn a_front_end_gets_a_readings_texts_cut_to_a_kilobyte_and_its_extension_gets_them_whole() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);
    // One byte, then two-byte characters: the first kilobyte ends inside one.
    let long = format!("a{}", "é".repeat(20_000));
    let cut = &long[..1023];
    let mut read = reading("calculator", "sum", &long, "maths", &["sum"]);
    read.item.kind = ItemKind::Text { text: long.clone() };
    read.item.subtitle = Some(long.clone());
    read.item.names = vec![long.clone()];
    read.item.keywords = vec![long.clone()];
    read.item.weak_keywords = vec![long.clone()];
    exts[0].drain();

    d.readings(&exts[0], id, vec![read]);
    let rows = d.typed("");
    d.run("calculator", "sum", "calculator", "copy");

    let row = rows.iter().find(|row| row.item.id == "sum").expect("the Reading's row");
    assert_eq!(row.item.title, cut);
    assert_eq!(row.item.subtitle.as_deref(), Some(cut));
    assert_eq!(row.item.kind, ItemKind::Text { text: cut.to_owned() });
    assert_eq!(
        (&row.item.names, &row.item.keywords, &row.item.weak_keywords),
        (&vec![], &vec![], &vec![]),
        "a Front end draws none of them"
    );
    let run = exts[0].drain().into_iter().find_map(|message| match message {
        ToExtension::RunAction { item, .. } => Some(item),
        _ => None,
    });
    assert_eq!(run.expect("the calculator runs it").kind, ItemKind::Text { text: long });
}

#[test]
fn running_a_reading_sends_it_to_its_extension_and_offers_the_text_again() {
    let (mut d, exts) = calculator_desk(vec![], "");
    open_on_sum(&mut d, &exts[0]);
    exts[0].drain();

    d.run("calculator", "sum", "calculator", "copy");

    let run = exts[0].drain().into_iter().find_map(|message| match message {
        ToExtension::RunAction { action, item, .. } => Some((action, item.id)),
        _ => None,
    });
    assert_eq!(run, Some(("copy".to_owned(), "sum".to_owned())));
    d.show_and_hide();
    d.toggle();
    assert_eq!(d.reads().len(), 2);
}

#[test]
fn a_reading_run_once_is_asked_for_shown_and_run_again_on_the_next_open() {
    let (mut d, exts) = calculator_desk(vec![], "");
    open_on_sum(&mut d, &exts[0]);
    d.run("calculator", "sum", "calculator", "copy");
    d.show_and_hide();
    exts[0].drain();
    d.menu.drain();

    d.toggle();
    let (id, _) = *d.reads().last().expect("the open reads the Selected text again");
    d.answer(id, Some(SUM));
    assert_eq!(sent_text(&exts[0]), [(id, SUM.to_owned())]);
    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );
    let got = d.got();
    d.run("calculator", "sum", "calculator", "paste");

    assert_eq!(got.last().map(String::as_str), Some("Toggle"), "{got:?}");
    assert!(got[got.len() - 2].contains("143,636"), "{got:?}");
    let run = exts[0].drain().into_iter().find_map(|message| match message {
        ToExtension::RunAction { action, item, .. } => Some((action, item.id)),
        _ => None,
    });
    assert_eq!(run, Some(("paste".to_owned(), "sum".to_owned())));
}

#[test]
fn the_history_keeps_only_the_sort_picked_for_the_sorts_on_offer() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);
    d.readings(
        &exts[0],
        id,
        vec![
            reading("calculator", "sum", "143,636", "maths", &["sum"]),
            reading("calculator", "day", "Tuesday", "date", &[]),
        ],
    );

    d.run("calculator", "sum", "calculator", "copy");

    let picked: Vec<(String, String)> = (d.h.daemon.history().picked())
        .map(|(extension, id, _)| (extension.to_owned(), id.to_owned()))
        .collect();
    assert_eq!(picked, [("kotodama".to_owned(), "reading:date+maths:maths".to_owned())]);
}

#[test]
fn a_run_on_the_plain_row_records_nothing() {
    let (mut d, _exts) = calculator_desk(
        vec![text_action("web-search", "search", "Search the Web", &["search"])],
        "[history]\nusage_log = true",
    );
    d.open_on("bonjour", SECOND);

    d.run("kotodama", PLAIN_ROW, "web-search", "search");
    d.run("kotodama", PLAIN_ROW, "kotodama", "copy");

    assert_eq!(d.h.daemon.history().picked().count(), 0);
    assert_eq!(d.h.saved.1.borrow().len(), 0);
}

#[test]
fn a_reading_is_never_a_learned_choice_nor_in_the_usage_log() {
    let (mut d, exts) = calculator_desk(vec![], "[history]\nusage_log = true");
    open_on_sum(&mut d, &exts[0]);
    d.typed("sum");
    d.h.saved.1.borrow_mut().clear();

    d.run("calculator", "sum", "calculator", "copy");

    assert!(
        !d.h.saved
            .1
            .borrow()
            .iter()
            .any(|entry| matches!(entry.used, Used::Pick { .. }))
    );
    assert_eq!(d.h.daemon.history().learned("sum", u64::MAX).len(), 0);
    assert!(d.h.daemon.history().picks("calculator", "sum").is_none());
}

#[test]
fn the_readings_and_the_plain_row_go_when_the_menu_hides() {
    let (mut d, exts) = calculator_desk(vec![], "");
    open_on_sum(&mut d, &exts[0]);

    d.show_and_hide();

    let rows = d.typed("");
    assert_eq!(plain_row(&rows), None);
    assert!(!row_titles(&rows).contains(&"143,636"));
}

#[test]
fn the_daemons_rows_for_the_selected_text_never_print_it() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on("secret 1 + 2", SECOND);
    let mut read = reading("calculator", "sum", "3", "maths", &[]);
    read.item.subtitle = Some("secret 1 + 2".into());
    let message = FromExtension::Readings {
        selected_text: id,
        readings: vec![read],
        done: true,
    };
    let event = format!(
        "{:?}",
        Event::FromExtension {
            extension: exts[0].id,
            generation: exts[0].generation,
            message: message.clone(),
        }
    );

    d.h.send(&exts[0], message);
    let rows = d.rows();

    assert!(!event.contains("secret"), "{event}");
    let plain = format!("{:?}", plain_row(&rows).unwrap());
    assert!(!plain.contains("secret"), "{plain}");
    let daemon = format!("{:?}", d.h.daemon);
    assert!(!daemon.contains("secret"), "{daemon}");
}

/// The Readings `titles`, each found by the keyword `sum`, in one batch,
/// marked `done` or not.
fn batch(id: u64, titles: impl IntoIterator<Item = String>, done: bool) -> FromExtension {
    FromExtension::Readings {
        selected_text: id,
        readings: titles
            .into_iter()
            .map(|title| reading("calculator", &title, &title, "maths", &["sum"]))
            .collect(),
        done,
    }
}

#[test]
fn an_extension_gives_one_open_sixteen_readings_at_most_across_its_batches() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);

    d.h.send(&exts[0], batch(id, (0..10).map(|n| format!("r{n}")), false));
    d.h.send(&exts[0], batch(id, (10..20).map(|n| format!("r{n}")), true));

    let rows = d.typed("sum");
    let mut kept: Vec<&str> = (rows.iter())
        .filter(|row| row.extension == "calculator")
        .map(|row| row.item.title.as_str())
        .collect();
    kept.sort_by_key(|title| title[1..].parse::<u32>().unwrap());
    let first: Vec<String> = (0..16).map(|n| format!("r{n}")).collect();
    assert_eq!(kept, first);
}

#[test]
fn readings_sent_after_done_are_dropped() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);
    d.h.send(&exts[0], batch(id, ["first".to_owned()], true));

    d.h.send(&exts[0], batch(id, ["after".to_owned()], true));

    let rows = d.typed("sum");
    assert!(row_titles(&rows).contains(&"first"), "{:?}", row_titles(&rows));
    assert!(!row_titles(&rows).contains(&"after"), "{:?}", row_titles(&rows));
}

#[test]
fn a_contributed_action_on_the_plain_row_offers_the_text_again() {
    let (mut d, _exts) = calculator_desk(
        vec![text_action("web-search", "search", "Search the Web", &["search"])],
        "",
    );
    d.open_on("bonjour", SECOND);

    d.run("kotodama", PLAIN_ROW, "web-search", "search");

    d.show_and_hide();
    d.toggle();
    assert_eq!(d.reads().len(), 2);
}

#[test]
fn a_reading_is_found_by_its_title_and_keywords_and_the_plain_row_by_its_actions_never_by_the_text() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on("12 + 30 zebra", SECOND);
    let mut read = reading("calculator", "sum", "42", "maths", &["sum"]);
    read.item.subtitle = Some("quokka".into());
    d.readings(&exts[0], id, vec![read]);

    let by_keyword = d.typed("sum");
    let by_title = d.typed("42");
    let by_action = d.typed("copy");
    let by_subtitle = d.typed("quokka");
    let by_text = d.typed("zebra");

    assert!(row_titles(&by_keyword).contains(&"42"), "{:?}", row_titles(&by_keyword));
    assert!(row_titles(&by_title).contains(&"42"), "{:?}", row_titles(&by_title));
    assert!(plain_row(&by_action).is_some());
    assert_eq!(row_titles(&by_subtitle), Vec::<&str>::new());
    assert_eq!(row_titles(&by_text), Vec::<&str>::new());
}

#[test]
fn a_reading_with_the_id_of_one_of_its_extensions_items_is_rejected() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let kind = ItemKind::Namespaced(NamespacedKind::new("calculator.tool").unwrap());
    d.h.add(&exts[0], vec![item("sum", "Sum tool", kind)]);
    let id = d.open_on(SUM, SECOND);
    exts[0].drain();

    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );

    assert_eq!(rejected(&exts[0]).len(), 1);
    assert!(!row_titles(&d.typed("sum")).contains(&"143,636"));
}

#[test]
fn a_reading_with_the_id_of_one_of_its_extensions_view_items_is_rejected() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let kind = ItemKind::Namespaced(NamespacedKind::new("calculator.tool").unwrap());
    d.h.send(
        &exts[0],
        FromExtension::PushView(View {
            id: "tools".into(),
            title: "Tools".into(),
            content: ViewContent::List {
                items: vec![item("sum", "Sum tool", kind)],
                filters_itself: false,
                filter: String::new(),
            },
        }),
    );
    let id = d.open_on(SUM, SECOND);
    exts[0].drain();

    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );

    assert_eq!(rejected(&exts[0]).len(), 1);
}

#[test]
fn a_reading_with_the_id_of_one_of_its_extensions_live_results_is_rejected() {
    let calculator = manifest(
        "name = \"calculator\"\ncommand = [\"x\"]\n[live_query]\ntriggers = ['^[0-9]']\ndebounce_ms = 0\n\
         [selected_text]\npatterns = ['\\d']",
    );
    let mut d = desk_with(vec![calculator], "");
    let calculator = d.h.up(0);
    d.typed("12");
    let live_query = calculator
        .drain()
        .into_iter()
        .find_map(|message| match message {
            ToExtension::LiveQuery { id, .. } => Some(id),
            _ => None,
        })
        .expect("the calculator is asked the query");
    let mut live = reading("calculator", "sum", "12", "maths", &[]).item;
    live.subtitle = None;
    d.h.send(
        &calculator,
        FromExtension::LiveResults {
            live_query,
            results: vec![LiveResult {
                item: live,
                score: Fraction::new(1.0).unwrap(),
                answer: false,
            }],
            done: true,
        },
    );
    let id = d.open_on(SUM, SECOND);
    calculator.drain();

    d.readings(
        &calculator,
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );

    assert_eq!(rejected(&calculator).len(), 1);
}

#[test]
fn a_reading_with_the_id_of_another_reading_of_the_open_is_rejected() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);
    exts[0].drain();

    d.h.send(
        &exts[0],
        FromExtension::Readings {
            selected_text: id,
            readings: vec![
                reading("calculator", "sum", "143,636", "maths", &["sum"]),
                reading("calculator", "sum", "Twice", "maths", &["sum"]),
            ],
            done: false,
        },
    );
    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "Thrice", "maths", &["sum"])],
    );

    assert_eq!(rejected(&exts[0]).len(), 2);
    let rows = d.typed("sum");
    assert!(row_titles(&rows).contains(&"143,636"));
    assert!(!row_titles(&rows).contains(&"Twice"));
    assert!(!row_titles(&rows).contains(&"Thrice"));
}

#[test]
fn a_hidden_from_the_showing_before_ends_no_open_still_waiting_for_its_readings() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let first = d.open_on(SUM, SECOND);
    d.readings(&exts[0], first, vec![]);
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    // The user hides the menu and opens it again before its Hidden arrives.
    d.open("", None);
    let (second, _) = *d.reads().last().unwrap();
    d.answer(second, Some(SUM));
    d.menu.drain();

    d.menu_says(FromFrontEnd::Hidden);
    d.readings(
        &exts[0],
        second,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );

    let got = d.got();
    assert_eq!(got.last().map(String::as_str), Some("Open"), "{got:?}");
    assert!(got[got.len() - 2].contains("143,636"), "{got:?}");
}

#[test]
fn the_fixed_menu_never_names_a_reading() {
    let (mut d, exts) = calculator_desk(
        vec![],
        "[empty_query]\nmenu = [{ extension = \"calculator\", item = \"sum\" }]",
    );
    let id = d.open_on(SUM, SECOND);

    d.readings(
        &exts[0],
        id,
        vec![
            reading("calculator", "link", "Open link", "link", &[]),
            reading("calculator", "mail", "Write", "email", &[]),
            reading("calculator", "sum", "143,636", "maths", &[]),
        ],
    );

    let rows = d.rows();
    assert!(row_titles(&rows).contains(&"Open link"), "{:?}", row_titles(&rows));
    assert!(!row_titles(&rows).contains(&"143,636"), "{:?}", row_titles(&rows));
}

#[test]
fn a_readings_row_runs_the_reading_while_it_shows_though_an_item_of_its_id_came_since() {
    let (mut d, exts) = calculator_desk(vec![], "");
    let id = d.open_on(SUM, SECOND);
    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );
    let tool = ItemKind::Namespaced(NamespacedKind::new("calculator.tool").unwrap());
    let mut sum_tool = item("sum", "Sum tool", tool.clone());
    sum_tool.actions = vec![Action::new("copy", "Copy")];
    d.h.add(&exts[0], vec![sum_tool]);
    let rows = d.typed("sum");
    let row_of = |title: &str| rows.iter().find(|row| row.item.title == title).cloned().unwrap();
    exts[0].drain();

    d.run_row(&row_of("143,636"), "calculator", "copy");
    d.run_row(&row_of("Sum tool"), "calculator", "copy");

    let kinds: Vec<String> = (exts[0].drain().into_iter())
        .filter_map(|message| match message {
            ToExtension::RunAction { item, .. } => Some(item.kind.name().to_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, ["calculator.reading", "calculator.tool"]);
}

#[test]
fn the_plain_row_is_reached_only_as_its_row() {
    let mut d = desk(
        "[aliases]\nst = { extension = \"kotodama\", item = \"selected-text\" }\n\
         [empty_query]\nmenu = [{ extension = \"kotodama\", item = \"selected-text\" }]",
    );
    d.show_and_hide();
    let other = d.h.front_end();
    d.h.query(&other, "");
    d.open_on("bonjour", SECOND);

    let named = [d.typed("st"), d.h.query(&other, ""), d.h.query(&other, "st")];
    crate::harness::run(&mut d.h, &d.menu, "kotodama", PLAIN_ROW, "kotodama", "copy");

    for rows in named {
        assert_eq!(plain_row(&rows), None, "{:?}", row_titles(&rows));
        assert!(!row_titles(&rows).contains(&"bonjour"), "{:?}", row_titles(&rows));
    }
    assert_eq!(d.h.outputs.0.borrow().last(), None);
}

#[test]
fn an_alias_never_names_a_reading() {
    let (mut d, exts) = calculator_desk(
        vec![],
        "[aliases]\ntot = { extension = \"calculator\", item = \"sum\" }",
    );
    let id = d.open_on(SUM, SECOND);
    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &[])],
    );

    let rows = d.typed("tot");

    assert!(
        !rows.iter().any(|row| row.item.title == "143,636"),
        "{:?}",
        row_titles(&rows)
    );
}

#[test]
fn another_menu_never_gets_the_rows_of_an_open_nor_its_late_readings() {
    let (mut d, exts) = calculator_desk(
        vec![],
        "[empty_query]\nmenu = [\n\
         { extension = \"calculator\", item = \"first\" },\n\
         { extension = \"calculator\", item = \"second\" },\n]",
    );
    d.h.add(&exts[0], vec![project("second")]);
    d.show_and_hide();
    let other = d.h.front_end();
    assert_eq!(titles(&d.h.query(&other, "")), ["second"]);
    d.h.front_end_sends(&other, FromFrontEnd::SelectionMoved);
    let id = d.open_on(SUM, SECOND);
    other.drain();

    d.h.advance(BUDGET);

    assert_eq!(other.results(), None, "the open settles for its own menu alone");
    d.h.add(&exts[0], vec![project("first")]);
    let rows = other.results().expect("a new Item reaches the other menu");
    assert_eq!(titles(&rows), ["second", "first"], "its moved selection stands");

    d.readings(
        &exts[0],
        id,
        vec![reading("calculator", "sum", "143,636", "maths", &["sum"])],
    );

    assert_eq!(other.results(), None);
    for query in ["", "sum", "copy"] {
        let rows = d.h.query(&other, query);
        assert!(
            !rows
                .iter()
                .any(|row| row.item.title == "143,636" || row.item.id == PLAIN_ROW),
            "{query:?}: {:?}",
            row_titles(&rows)
        );
    }
}

#[test]
fn another_menus_empty_query_is_answered_at_once_while_an_open_reads() {
    let (mut d, _) = calculator_desk(vec![], "");
    d.show_and_hide();
    let other = d.h.front_end();
    d.h.query(&other, "");
    d.highlight();
    d.h.advance(SECOND);
    d.toggle();
    other.drain();

    d.h.front_end_sends(&other, FromFrontEnd::Query { text: String::new() });

    assert!(other.results().is_some());
}

#[test]
fn readings_an_open_no_longer_waits_for_are_dropped_without_a_word() {
    let (mut d, exts) = calculator_desk(vec![reader("colours", &["^#[0-9a-f]{6}$"])], "");
    let id = d.open_on(SUM, SECOND);
    d.readings(&exts[0], id, vec![]);
    exts[0].drain();
    exts[1].drain();
    let mut bound = reading("calculator", "sum", "143,636", "maths", &[]);
    bound.item.actions[0].shortcut = Some("ctrl+k".into());

    d.readings(&exts[0], id, vec![bound.clone()]);
    d.readings(&exts[1], id, vec![bound]);

    assert_eq!(rejected(&exts[0]), Vec::<String>::new());
    assert_eq!(rejected(&exts[1]), Vec::<String>::new());
}

#[test]
fn a_failure_on_a_reading_or_the_plain_row_never_carries_its_title() {
    let (mut d, exts) = calculator_desk(vec![], "");
    open_on_sum(&mut d, &exts[0]);
    d.menu.drain();

    d.run("calculator", "sum", "calculator", "nope");
    d.run("kotodama", PLAIN_ROW, "kotodama", "nope");

    let failures: Vec<String> = (d.menu.drain().into_iter())
        .filter_map(|message| match message {
            ToFrontEnd::ActionFailed { message } => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(failures.len(), 2, "{failures:?}");
    for failure in failures {
        assert!(!failure.contains("143,636") && !failure.contains("475"), "{failure}");
    }
}
