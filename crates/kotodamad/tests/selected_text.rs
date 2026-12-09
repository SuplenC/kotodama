//! The Selected text as the Daemon gets it: noted by the time of each change,
//! read on a plain open that finds a fresh one, held for that open within the
//! budget, and dropped when the menu hides. The desktop is faked: a test notes
//! a change where the desktop thread would, and answers each read itself.

#[path = "support/harness.rs"]
#[expect(dead_code, reason = "each test uses part of the harness")]
mod harness;

use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use harness::*;
use kotodama_protocol::*;
use kotodamad::daemon::Event;
use kotodamad::selected_text::Changes;
use kotodamad::selected_text::Text;

const SECOND: Duration = Duration::from_secs(1);
const BUDGET: Duration = Duration::from_millis(30);

/// A Daemon with a menu and the `kotodama` command beside it, and `config`.
struct Desk {
    h: Harness,
    menu: FrontEnd,
    command: FrontEnd,
}

fn desk(config: &str) -> Desk {
    desk_with(vec![], config)
}

fn desk_with(extensions: Vec<kotodamad::discovery::Found>, config: &str) -> Desk {
    let mut h = Harness::with_config(extensions, harness::config(config));
    let menu = h.front_end();
    h.query(&menu, "");
    let command = h.front_end();
    h.advance(SECOND);
    menu.drain();
    command.drain();
    Desk { h, menu, command }
}

impl Desk {
    /// Where the desktop notes the primary selection's changes, while the
    /// Daemon has it watch them.
    fn changes(&self) -> Option<Arc<Changes>> {
        self.h.outputs.4.borrow().clone()
    }

    /// The user highlights text in another window, at this moment.
    fn highlight(&self) {
        self.changes()
            .expect("the desktop watches the primary selection")
            .note(self.h.now);
    }

    /// The reads the Daemon asked of the desktop, each by its id and deadline.
    fn reads(&self) -> Vec<(u64, Instant)> {
        self.h.outputs.5.borrow().clone()
    }

    /// The desktop answers the read `id` with `text`.
    fn answer(&mut self, id: u64, text: Option<&str>) {
        let text = text.and_then(|text| Text::read(text.as_bytes().to_vec()));
        self.h.event(Event::SelectedText { id, text });
    }

    fn toggle(&mut self) {
        self.h.front_end_sends(&self.command, FromFrontEnd::Toggle);
    }

    fn open(&mut self, query: &str, view: Option<&str>) {
        self.h.front_end_sends(
            &self.command,
            FromFrontEnd::Open {
                query: query.into(),
                view: view.map(Into::into),
            },
        );
    }

    fn menu_says(&mut self, message: FromFrontEnd) {
        self.h.front_end_sends(&self.menu, message);
    }

    /// What the menu was asked to do since last asked: open or toggle.
    fn asked(&self) -> Vec<ToFrontEnd> {
        self.menu
            .drain()
            .into_iter()
            .filter(|message| matches!(message, ToFrontEnd::Toggle | ToFrontEnd::Open { .. }))
            .collect()
    }

    /// Highlights, then toggles the menu open `after` that, and answers the
    /// read with `text`.
    fn open_on(&mut self, text: &str, after: Duration) {
        self.highlight();
        self.h.advance(after);
        self.toggle();
        let (id, _) = *self.reads().last().expect("the open reads the Selected text");
        self.answer(id, Some(text));
    }
}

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
    d.menu_says(FromFrontEnd::Shown);
    d.h.advance(SECOND);
    d.highlight();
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
fn the_text_is_offered_for_thirty_seconds_after_the_change() {
    let mut d = desk("");
    d.highlight();

    d.h.advance(31 * SECOND);
    d.toggle();

    assert_eq!(d.asked(), [ToFrontEnd::Toggle]);
    assert_eq!(d.reads(), []);
}

#[test]
fn fresh_seconds_sets_how_long() {
    let mut d = desk("[selected_text]\nfresh_seconds = 60");
    d.highlight();

    d.h.advance(59 * SECOND);
    d.toggle();

    assert_eq!(d.reads().len(), 1);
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
         [[contributed_actions]]\nkind = \"text\"\nid = \"search\"\ntitle = \"Search the web\"",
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
