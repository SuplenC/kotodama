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
        vec![text_action("web-search", "search", "Search the web", &["search"])],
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
            text_action("web-search", "search", "Search the web", &["search"]),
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
        vec![text_action("web-search", "search", "Search the web", &["search"])],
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
        vec![text_action("web-search", "search", "Search the web", &["search"])],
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
fn copy_on_the_plain_row_copies_the_text_and_uses_it_up() {
    let mut d = desk("");
    d.open_on("bonjour", SECOND);

    d.run("kotodama", PLAIN_ROW, "kotodama", "copy");

    assert_eq!(
        d.h.outputs.0.borrow().last(),
        Some(&Output::Copy(Clipboard::Text("bonjour".into())))
    );
    d.show_and_hide();
    d.toggle();
    assert_eq!(d.reads().len(), 1);
}

#[test]
fn a_contributed_action_on_the_plain_row_gets_the_text_whole() {
    let (mut d, exts) = calculator_desk(
        vec![text_action("web-search", "search", "Search the web", &["search"])],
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
fn running_a_reading_sends_it_to_its_extension_and_uses_the_text_up() {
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
    assert_eq!(d.reads().len(), 1);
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
        vec![text_action("web-search", "search", "Search the web", &["search"])],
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
