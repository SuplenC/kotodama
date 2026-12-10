//! The Selected text as the Daemon gets it: noted by the time of each change,
//! read on a plain open that finds a fresh one, held for that open within the
//! budget, and dropped when the menu hides. The desktop is faked: a test notes
//! a change where the desktop thread would, and answers each read itself.

#[path = "support/harness.rs"]
#[expect(dead_code, reason = "each test uses part of the harness")]
mod harness;
#[path = "support/selected.rs"]
#[expect(dead_code, reason = "each test uses part of the desk")]
mod selected;

use std::time::Duration;

use harness::*;
use kotodama_protocol::*;
use kotodamad::daemon::Event;
use selected::*;

#[test]
fn the_desktop_watches_the_primary_selection_from_the_start() {
    let d = desk("");

    assert!(d.changes().is_some());
}

#[test]
fn with_the_switch_off_the_desktop_watches_nothing_until_it_is_on() {
    let mut d = desk("[selected_text]\nenabled = false");
    assert!(d.changes().is_none());

    d.h.event(Event::Config(harness::config("[selected_text]\nenabled = true")));
    assert!(d.changes().is_some());

    d.h.event(Event::Config(harness::config("[selected_text]\nenabled = false")));
    assert!(d.changes().is_none());
}

#[test]
fn a_plain_open_with_no_change_opens_at_once_and_reads_nothing() {
    let mut d = desk("");

    d.toggle();

    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
    assert_eq!(d.reads(), []);
}

#[test]
fn a_toggle_after_a_fresh_change_waits_for_the_text_then_opens() {
    let mut d = desk("");
    d.highlight();
    d.h.advance(2 * SECOND);

    d.toggle();
    assert_eq!(d.asked(), []);
    let [(id, deadline)] = d.reads()[..] else {
        panic!("one read: {:?}", d.reads());
    };
    assert_eq!(deadline, d.h.now + BUDGET);

    d.answer(id, Some("475,237 - 331,601"));
    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
    assert_eq!(d.h.daemon.selected_text(), Some("475,237 - 331,601"));
}

#[test]
fn open_with_nothing_asked_reads_it_too() {
    let mut d = desk("");
    d.highlight();

    d.open("", None);
    let [(id, _)] = d.reads()[..] else {
        panic!("one read: {:?}", d.reads());
    };
    d.answer(id, Some("hello"));

    assert_eq!(
        d.asked(),
        [ToFrontEnd::Open {
            query: String::new(),
            view: None,
        }]
    );
    assert_eq!(d.h.daemon.selected_text(), Some("hello"));
}

#[test]
fn an_open_with_a_query_a_view_or_an_app_reads_nothing() {
    let mut d = desk_with(vec![plain("emoji")], "");
    d.h.up(0);
    d.highlight();

    d.open("fir", None);
    d.open("emoji ", None);
    d.open("", Some("emoji/picker"));

    assert_eq!(d.reads(), []);
}

#[test]
fn a_toggle_that_closes_the_menu_reads_nothing() {
    let mut d = desk("");
    d.highlight();
    d.h.advance(SECOND);
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);

    d.toggle();

    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
    assert_eq!(d.reads(), []);
}

#[test]
fn a_toggle_opens_the_menu_again_once_it_hid() {
    let mut d = desk("");
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.menu_says(FromFrontEnd::Hidden);
    d.h.advance(SECOND);
    d.highlight();

    d.toggle();

    assert_eq!(d.reads().len(), 1);
}

#[test]
fn by_default_a_highlight_days_old_is_still_offered() {
    let mut d = desk("");
    d.highlight();

    d.h.advance(Duration::from_hours(40 * 24));
    d.toggle();

    assert_eq!(d.reads().len(), 1);
}

#[test]
fn fresh_seconds_sets_how_long() {
    let mut d = desk("[selected_text]\nfresh_seconds = 60");
    d.highlight();

    d.h.advance(59 * SECOND);
    d.toggle();
    d.h.advance(2 * SECOND);
    d.toggle();
    d.toggle();

    assert_eq!(d.reads().len(), 1);
}

#[test]
fn by_default_a_selection_standing_when_it_began_to_be_followed_is_offered() {
    let mut d = desk("");
    d.changes()
        .expect("the desktop watches the primary selection")
        .note_standing(d.h.now);

    d.toggle();

    assert_eq!(d.reads().len(), 1);
}

#[test]
fn with_fresh_seconds_a_selection_of_unknown_age_is_not_offered() {
    let mut d = desk("[selected_text]\nfresh_seconds = 3600");
    d.changes()
        .expect("the desktop watches the primary selection")
        .note_standing(d.h.now);

    d.toggle();

    assert_eq!(d.reads(), []);
    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
}

#[test]
fn a_selection_found_standing_while_the_menu_shows_is_the_menus_own() {
    let mut d = desk("");
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.changes()
        .expect("the desktop watches the primary selection")
        .note_standing(d.h.now);
    d.h.advance(SECOND);
    d.menu_says(FromFrontEnd::Hidden);
    d.h.advance(SECOND);

    d.toggle();

    assert_eq!(d.reads(), []);
}

#[test]
fn a_selection_found_standing_after_one_was_never_offered_is_offered() {
    let mut d = desk("");
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.highlight();
    d.menu_says(FromFrontEnd::Hidden);
    d.h.advance(SECOND);
    let changes = d.changes().expect("the desktop watches the primary selection");
    changes.forget();
    d.h.advance(SECOND);

    changes.note_standing(d.h.now);
    d.toggle();

    assert_eq!(d.reads().len(), 1);
}

#[test]
fn past_fresh_seconds_the_menu_opens_at_once_and_reads_nothing() {
    let mut d = desk("[selected_text]\nfresh_seconds = 30");
    d.highlight();

    d.h.advance(31 * SECOND);
    d.toggle();

    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
    assert_eq!(d.reads(), []);
}

#[test]
fn a_source_too_slow_loses_its_turn_and_the_menu_opens_after_the_budget() {
    let mut d = desk("");
    d.highlight();
    d.toggle();
    let [(id, _)] = d.reads()[..] else {
        panic!("one read: {:?}", d.reads());
    };

    d.h.advance(BUDGET.checked_sub(Duration::from_millis(1)).unwrap());
    assert_eq!(d.asked(), []);
    d.h.advance(Duration::from_millis(1));
    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);

    d.answer(id, Some("too late"));
    assert_eq!(d.h.daemon.selected_text(), None);
}

#[test]
fn an_answer_past_the_budget_is_dropped_even_before_the_daemon_wakes_for_it() {
    let mut d = desk("");
    d.highlight();
    d.toggle();
    let [(id, deadline)] = d.reads()[..] else {
        panic!("one read: {:?}", d.reads());
    };

    d.h.now = deadline;
    d.answer(id, Some("too late"));

    assert_eq!(d.h.daemon.selected_text(), None);
    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
}

#[test]
fn the_daemon_wakes_for_the_end_of_the_budget() {
    let mut d = desk("");
    d.highlight();

    d.toggle();

    assert_eq!(d.h.daemon.next_deadline(), Some(d.h.now + BUDGET));
}

#[test]
fn a_source_with_no_text_opens_the_menu_at_once_with_none() {
    let mut d = desk("");
    d.highlight();
    d.toggle();
    let [(id, _)] = d.reads()[..] else {
        panic!("one read: {:?}", d.reads());
    };

    d.answer(id, None);

    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
    assert_eq!(d.h.daemon.selected_text(), None);
}

#[test]
fn a_read_still_unanswered_at_the_end_of_the_budget_leaves_the_highlight_on_offer() {
    let mut d = desk("");
    d.highlight();
    d.toggle();
    d.h.advance(BUDGET);
    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
    d.show_and_hide();

    d.toggle();

    assert_eq!(d.reads().len(), 2);
}

#[test]
fn text_that_came_too_late_leaves_the_highlight_on_offer() {
    let mut d = desk("");
    d.highlight();
    d.toggle();
    let [(id, deadline)] = d.reads()[..] else {
        panic!("one read: {:?}", d.reads());
    };
    d.h.now = deadline;
    d.answer(id, Some("too late"));
    d.show_and_hide();

    d.toggle();

    assert_eq!(d.reads().len(), 2);
}

#[test]
fn a_source_too_slow_holds_back_one_open_only_though_it_says_so_after_the_open_gave_up() {
    let mut d = desk("");
    d.highlight();
    d.toggle();
    let [(id, _)] = d.reads()[..] else {
        panic!("one read: {:?}", d.reads());
    };
    d.h.advance(BUDGET);
    d.too_slow(id);
    d.show_and_hide();

    d.toggle();

    assert_eq!(d.reads().len(), 1);
    assert_eq!(d.asked(), [ToFrontEnd::Toggle, ToFrontEnd::Toggle]);
}

#[test]
fn after_a_source_was_too_slow_the_next_highlight_is_offered() {
    let mut d = desk("");
    d.highlight();
    d.toggle();
    d.h.advance(BUDGET);
    let (id, _) = d.reads()[0];
    d.too_slow(id);
    d.show_and_hide();

    d.open_on("hello", SECOND);

    assert_eq!(d.reads().len(), 2);
    assert_eq!(d.h.daemon.selected_text(), Some("hello"));
}

#[test]
fn a_change_noted_while_the_menu_shows_is_the_menus_own() {
    let mut d = desk("");
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.highlight();
    d.h.advance(SECOND);
    d.menu_says(FromFrontEnd::Hidden);
    d.h.advance(SECOND);

    d.toggle();

    assert_eq!(d.reads(), []);
}

#[test]
fn a_menu_closed_by_the_daemon_counts_as_hidden() {
    let mut d = desk("");
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.highlight();
    d.menu_says(FromFrontEnd::Closed);
    d.h.advance(SECOND);
    d.toggle();
    assert_eq!(d.reads(), []);

    d.highlight();
    d.h.advance(SECOND);
    d.toggle();

    assert_eq!(d.reads().len(), 1);
}

#[test]
fn a_menu_that_disconnects_counts_as_hidden() {
    let mut d = desk("");
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.highlight();
    d.h.event(Event::FrontEndDown { front_end: d.menu.id });
    d.menu = d.h.front_end();
    d.h.query(&d.menu, "");
    d.h.advance(SECOND);
    d.toggle();
    assert_eq!(d.reads(), []);

    d.highlight();
    d.h.advance(SECOND);
    d.toggle();

    assert_eq!(d.reads().len(), 1);
}

#[test]
fn a_change_after_the_menu_hid_is_offered() {
    let mut d = desk("");
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.menu_says(FromFrontEnd::Hidden);
    d.h.advance(SECOND);
    d.highlight();
    d.h.advance(SECOND);

    d.toggle();

    assert_eq!(d.reads().len(), 1);
}

#[test]
fn the_text_is_dropped_when_the_menu_hides() {
    let mut d = desk("");
    d.open_on("hello", SECOND);
    d.menu_says(FromFrontEnd::Shown);
    assert_eq!(d.h.daemon.selected_text(), Some("hello"));

    d.menu_says(FromFrontEnd::Hidden);

    assert_eq!(d.h.daemon.selected_text(), None);
}

#[test]
fn the_text_read_for_a_menu_that_never_showed_is_gone_by_the_next_open() {
    let mut d = desk("");
    d.open_on("hello", SECOND);

    d.h.advance(31 * SECOND);
    d.toggle();

    assert_eq!(d.h.daemon.selected_text(), None);
}

#[test]
fn a_menu_that_goes_away_before_it_shows_drops_the_text() {
    let mut d = desk("");
    d.open_on("hello", SECOND);

    d.h.event(Event::FrontEndDown { front_end: d.menu.id });

    assert_eq!(d.h.daemon.selected_text(), None);
}

#[test]
fn a_menu_that_goes_away_during_the_read_takes_the_read_with_it() {
    let mut d = desk("");
    d.highlight();
    d.h.advance(SECOND);
    d.toggle();
    let (id, _) = d.reads()[0];

    d.h.event(Event::FrontEndDown { front_end: d.menu.id });
    d.answer(id, Some("hello"));
    d.menu = d.h.front_end();
    let rows = d.typed("");

    assert_eq!(d.h.daemon.selected_text(), None);
    assert_eq!(plain_row(&rows), None);
}

#[test]
fn the_command_hanging_up_keeps_the_text_for_the_menu() {
    let mut d = desk("");
    d.open_on("hello", SECOND);

    d.h.event(Event::FrontEndDown {
        front_end: d.command.id,
    });

    assert_eq!(d.h.daemon.selected_text(), Some("hello"));
}

// As `kotodama check`, connected before any menu has shown.
#[test]
fn a_front_end_that_never_searched_never_holds_the_text_and_its_hanging_up_ends_nothing() {
    let mut d = desk("");
    let check = d.h.front_end();
    d.open_on("hello", SECOND);
    check.drain();

    d.h.event(Event::FrontEndDown { front_end: check.id });

    assert_eq!(d.h.daemon.selected_text(), Some("hello"));
    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
}

#[test]
fn closing_without_running_anything_keeps_it_on_offer_and_reads_it_again() {
    let mut d = desk("");
    d.open_on("hello", SECOND);
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.menu_says(FromFrontEnd::Hidden);
    d.h.advance(SECOND);

    d.toggle();

    assert_eq!(d.reads().len(), 2);
}

#[test]
fn turning_the_switch_off_drops_the_text() {
    let mut d = desk("");
    d.open_on("hello", SECOND);

    d.h.event(Event::Config(harness::config("[selected_text]\nenabled = false")));

    assert_eq!(d.h.daemon.selected_text(), None);
}

#[test]
fn with_the_switch_off_status_says_so() {
    let mut h = Harness::with_config(vec![], harness::config("[selected_text]\nenabled = false"));

    let (_, greeting) = h.greeted_front_end(OUTBOX);

    assert!(greeting.contains(&ToFrontEnd::Status {
        down: Vec::new(),
        problems: Vec::new(),
        selected_text: None,
    }));
}

#[test]
fn status_names_every_extension_that_gets_the_text_and_those_refused() {
    let reads = manifest("name = \"calculator\"\ncommand = [\"x\"]\n[selected_text]\npatterns = ['\\d']");
    let acts = manifest(
        "name = \"web-search\"\ncommand = [\"x\"]\n\
         [[contributed_actions]]\nkind = \"text\"\nid = \"search\"\ntitle = \"Search the Web\"",
    );
    let refused = manifest("name = \"notes\"\ncommand = [\"x\"]\n[selected_text]\npatterns = ['.']");
    let mut h = Harness::with_config(
        vec![reads, acts, plain("apps"), refused],
        harness::config("[selected_text]\nrefused = [\"notes\", \"ghost\"]"),
    );

    let (_, greeting) = h.greeted_front_end(OUTBOX);

    let status = greeting
        .iter()
        .find_map(|message| match message {
            ToFrontEnd::Status {
                problems,
                selected_text,
                ..
            } => Some((problems.clone(), selected_text.clone())),
            _ => None,
        })
        .expect("a Status greets every Front end");
    assert_eq!(
        status.1,
        Some(SelectedTextReaders {
            sent_to: vec!["calculator".into(), "web-search".into()],
            refused: vec!["notes".into(), "ghost".into()],
        })
    );
    assert_eq!(
        status.0,
        [Problem {
            about: "selected_text.refused".into(),
            message: "no Extension is called `ghost`".into(),
        }]
    );
}

#[test]
fn status_follows_the_config() {
    let reads = manifest("name = \"calculator\"\ncommand = [\"x\"]\n[selected_text]\npatterns = ['\\d']");
    let mut d = desk_with(vec![reads], "");

    d.h.event(Event::Config(harness::config(
        "[selected_text]\nrefused = [\"calculator\"]",
    )));

    let status = d.menu.drain().into_iter().find_map(|message| match message {
        ToFrontEnd::Status { selected_text, .. } => Some(selected_text),
        _ => None,
    });
    assert_eq!(
        status,
        Some(Some(SelectedTextReaders {
            sent_to: Vec::new(),
            refused: vec!["calculator".into()],
        }))
    );
}

#[test]
fn only_the_menu_the_text_was_read_for_ends_its_open() {
    let mut d = desk("");
    d.show_and_hide();
    let other = d.h.front_end();
    d.h.query(&other, "");
    d.open_on("hello", SECOND);
    d.menu_says(FromFrontEnd::Shown);

    d.h.front_end_sends(&other, FromFrontEnd::Hidden);
    d.h.front_end_sends(&other, FromFrontEnd::Closed);

    assert_eq!(d.h.daemon.selected_text(), Some("hello"));
}
