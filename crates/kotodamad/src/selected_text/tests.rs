use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use kotodama_protocol::ActionRef;
use kotodama_protocol::Problem;

use super::Changes;
use super::MAX_BYTES;
use super::SelectedText;
use super::Settings;
use super::Text;
use super::WAIT;
use crate::problem::Report;

const SECOND: Duration = Duration::from_secs(1);
const THIRTY: Option<Duration> = Some(Duration::from_secs(30));

fn text(bytes: &[u8]) -> Option<String> {
    Text::read(bytes.to_vec()).map(|text| text.as_str().to_owned())
}

#[test]
fn the_text_is_kept_whole_as_the_source_wrote_it() {
    assert_eq!(text(b"  475,237 - 331,601\n"), Some("  475,237 - 331,601\n".to_owned()));
    assert_eq!(text("żółw".as_bytes()), Some("żółw".to_owned()));
}

#[test]
fn empty_or_whitespace_only_text_is_none() {
    assert_eq!(text(b""), None);
    assert_eq!(text(b" \n\t\r "), None);
    assert_eq!(text("\u{a0}\u{2003}".as_bytes()), None);
}

#[test]
fn text_that_is_not_utf8_is_none() {
    assert_eq!(text(b"caf\xe9"), None);
}

#[test]
fn text_over_64_kib_is_none() {
    assert_eq!(text(&vec![b'a'; MAX_BYTES]).map(|text| text.len()), Some(MAX_BYTES));
    assert_eq!(text(&vec![b'a'; MAX_BYTES + 1]), None);
}

#[test]
fn the_text_never_reaches_a_log() {
    let text = Text::read(b"hunter2".to_vec()).unwrap();

    assert_eq!(format!("{text:?}"), "Text(<redacted>)");
}

#[test]
fn a_change_is_noted_by_its_time_and_forgotten() {
    let start = Instant::now();
    let changes = Changes::new(start);
    assert_eq!(changes.last(), None);

    changes.note(start + Duration::from_millis(1500));
    assert_eq!(changes.last(), Some(start + Duration::from_millis(1500)));

    changes.forget();
    assert_eq!(changes.last(), None);
}

#[test]
fn a_change_at_the_very_start_still_counts() {
    let start = Instant::now();
    let changes = Changes::new(start);

    changes.note(start);

    assert!(
        changes
            .last()
            .is_some_and(|at| at.duration_since(start) < Duration::from_millis(2))
    );
}

/// A Daemon-side state over its own changes, started at `start`.
fn state(start: Instant) -> (Arc<Changes>, SelectedText) {
    let changes = Arc::new(Changes::new(start));
    (Arc::clone(&changes), SelectedText::new(changes))
}

#[test]
fn a_change_is_fresh_for_fresh_seconds_and_no_longer() {
    let start = Instant::now();
    let (changes, selected) = state(start);
    assert_eq!(selected.fresh(start, THIRTY, []), None);

    let at = start + SECOND;
    changes.note(at);

    assert_eq!(selected.fresh(at + 29 * SECOND, THIRTY, []), Some(at));
    assert_eq!(selected.fresh(at + 30 * SECOND, THIRTY, []), Some(at));
    assert_eq!(selected.fresh(at + 31 * SECOND, THIRTY, []), None);
    assert_eq!(selected.fresh(at + 31 * SECOND, Some(60 * SECOND), []), Some(at));
}

#[test]
fn with_no_limit_a_change_of_any_age_is_fresh() {
    let start = Instant::now();
    let (changes, selected) = state(start);
    let at = start + SECOND;
    changes.note(at);

    assert_eq!(selected.fresh(at, None, []), Some(at));
    assert_eq!(
        selected.fresh(at + Duration::from_hours(10 * 365 * 24), None, []),
        Some(at)
    );
    // A clock read before the change, as a stale `now` could be, counts as no time at all.
    assert_eq!(selected.fresh(start, None, []), Some(at));
}

#[test]
fn a_selection_found_standing_is_noted_when_found_and_offered_only_with_no_limit() {
    let start = Instant::now();
    let (changes, selected) = state(start);
    let found = start + SECOND;

    changes.note_standing(found);

    assert_eq!(changes.noted(), Some((found, true)));
    assert_eq!(selected.fresh(found, None, []), Some(found));
    assert_eq!(selected.fresh(found, THIRTY, []), None);
    assert_eq!(selected.fresh(found, None, [found]), None);
    changes.note(found);
    assert_eq!(changes.noted(), Some((found, false)));
    assert_eq!(selected.fresh(found, THIRTY, []), Some(found));
}

#[test]
fn a_change_noted_while_a_menu_shows_is_the_menus_own() {
    let start = Instant::now();
    let (changes, selected) = state(start);
    let shown = start + SECOND;
    changes.note(shown + SECOND);

    assert_eq!(selected.fresh(shown + 2 * SECOND, THIRTY, [shown]), None);
    // A change from before the menu showed is the user's.
    let before = shown.checked_sub(Duration::from_millis(10)).unwrap();
    changes.note(before);
    assert_eq!(selected.fresh(shown + 2 * SECOND, THIRTY, [shown]), Some(before));
}

#[test]
fn a_change_noted_before_a_menu_hid_is_never_offered() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    let shown = start + SECOND;
    changes.note(shown + SECOND);

    selected.hidden(shown);

    assert_eq!(selected.fresh(shown + 3 * SECOND, THIRTY, []), None);
    changes.note(shown + 4 * SECOND);
    assert_eq!(selected.fresh(shown + 5 * SECOND, THIRTY, []), Some(shown + 4 * SECOND));
}

#[test]
fn a_read_waits_thirty_ms_for_the_text() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    changes.note(start);

    let (_, deadline) = selected.read(start, start + SECOND);

    assert_eq!(WAIT, Duration::from_millis(30));
    assert_eq!(deadline, start + SECOND + WAIT);
    assert!(selected.reading());
    assert_eq!(selected.deadline(), Some(deadline));
}

#[test]
fn the_text_read_is_the_text_for_this_open() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    changes.note(start);

    let (id, _) = selected.read(start, start + SECOND);
    assert!(selected.arrived(id, Text::read(b"2 + 2".to_vec()), false, start));

    assert!(!selected.reading());
    assert_eq!(selected.deadline(), None);
    assert_eq!(selected.text(), Some("2 + 2"));
}

#[test]
fn an_answer_to_another_read_or_after_the_deadline_is_dropped() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    changes.note(start);
    let (first, deadline) = selected.read(start, start + SECOND);

    assert!(!selected.arrived(first + 1, Text::read(b"stale".to_vec()), false, start));
    assert!(selected.reading());
    assert!(!selected.expire(deadline.checked_sub(Duration::from_millis(1)).unwrap()));
    assert!(selected.expire(deadline));
    assert!(!selected.arrived(first, Text::read(b"late".to_vec()), false, deadline));

    assert_eq!(selected.text(), None);
}

#[test]
fn an_answer_at_the_deadline_ends_the_read_without_its_text_before_it_expires() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    changes.note(start);
    let (id, deadline) = selected.read(start, start + SECOND);

    let ended = selected.arrived(id, Text::read(b"late".to_vec()), false, deadline);

    assert!(ended);
    assert!(!selected.reading());
    assert_eq!(selected.text(), None);
}

#[test]
fn no_text_from_the_source_is_no_selected_text() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    changes.note(start);

    let (id, _) = selected.read(start, start + SECOND);

    assert!(selected.arrived(id, None, false, start));
    assert_eq!(selected.text(), None);
}

#[test]
fn the_text_is_dropped_when_the_open_is_over_and_stays_on_offer() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    let at = start + SECOND;
    changes.note(at);
    let (id, _) = selected.read(at, at + SECOND);
    selected.arrived(id, Text::read(b"hello".to_vec()), false, start);

    selected.hidden(at + 2 * SECOND);
    let dropped = selected.over();

    assert!(dropped);
    assert!(!selected.over());
    assert_eq!(selected.text(), None);
    assert_eq!(selected.fresh(at + 3 * SECOND, THIRTY, []), Some(at));
}

#[test]
fn a_read_under_way_ends_with_its_open_and_its_answer_is_dropped() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    changes.note(start);
    let (id, _) = selected.read(start, start + SECOND);

    assert!(selected.over());

    assert!(!selected.reading());
    assert!(!selected.arrived(id, Text::read(b"hello".to_vec()), false, start));
    assert_eq!(selected.text(), None);
}

#[test]
fn a_change_whose_source_was_too_slow_is_never_offered_and_the_next_one_is() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    let at = start + SECOND;
    changes.note(at);
    let (id, deadline) = selected.read(at, at);

    assert!(selected.expire(deadline));
    assert_eq!(selected.fresh(deadline, None, []), Some(at));
    assert!(!selected.arrived(id, None, true, deadline + SECOND));

    assert_eq!(selected.fresh(deadline, None, []), None);
    changes.note(deadline + SECOND);
    assert_eq!(selected.fresh(deadline + SECOND, None, []), Some(deadline + SECOND));
}

#[test]
fn a_change_read_for_an_open_that_ended_first_stays_on_offer() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    let at = start + SECOND;
    changes.note(at);
    selected.read(at, at);

    selected.over();

    assert_eq!(selected.fresh(at + SECOND, None, []), Some(at));
}

#[test]
fn turning_it_off_forgets_the_text_and_the_read() {
    let start = Instant::now();
    let (changes, mut selected) = state(start);
    changes.note(start);
    let (id, _) = selected.read(start, start + SECOND);

    selected.off();

    assert!(!selected.reading());
    assert!(!selected.arrived(id, Text::read(b"hello".to_vec()), false, start));
    assert_eq!(selected.text(), None);
    assert_eq!(changes.last(), None);
}

fn settings(toml: &str) -> (Settings, Vec<Problem>) {
    let config = crate::config::parse(toml).unwrap();
    let mut report = Report::new();
    let settings = Settings::from_config(&config, &mut report);
    (settings, report.into_problems())
}

#[test]
fn by_default_it_is_on_with_no_time_limit_refuses_nobody_and_searches_the_web() {
    let (settings, problems) = settings("");

    assert_eq!(problems, []);
    assert_eq!(settings, Settings::default());
    assert!(settings.enabled);
    assert_eq!(settings.fresh, None);
    assert_eq!(settings.refused, Vec::<String>::new());
    assert_eq!(
        settings.primary_action,
        ActionRef {
            extension: "web-search".into(),
            id: "search".into(),
        }
    );
}

#[test]
fn every_setting_is_read() {
    let (settings, problems) = settings(
        "[selected_text]\n\
         enabled = false\n\
         fresh_seconds = 90\n\
         refused = [\"notes\", \"calculator\"]\n\
         primary_action = \"text-tools/upper\"\n",
    );

    assert_eq!(problems, []);
    assert_eq!(
        settings,
        Settings {
            enabled: false,
            fresh: Some(Duration::from_secs(90)),
            refused: vec!["notes".into(), "calculator".into()],
            primary_action: ActionRef {
                extension: "text-tools".into(),
                id: "upper".into(),
            },
        }
    );
}

#[test]
fn a_setting_that_cant_be_read_is_a_problem_and_keeps_its_default() {
    let (settings, problems) = settings(
        "[selected_text]\n\
         enabled = \"yes\"\n\
         fresh_seconds = 0\n\
         refused = \"notes\"\n\
         primary_action = \"search\"\n\
         colour = \"red\"\n",
    );

    assert_eq!(settings, Settings::default());
    let about: Vec<&str> = problems.iter().map(|problem| problem.about.as_str()).collect();
    assert_eq!(
        about,
        [
            "selected_text.colour",
            "selected_text.enabled",
            "selected_text.fresh_seconds",
            "selected_text.primary_action",
            "selected_text.refused",
        ]
    );
}

#[test]
fn fresh_seconds_has_no_upper_bound() {
    let year = 365 * 24 * 60 * 60;
    let (settings, problems) = settings(&format!("[selected_text]\nfresh_seconds = {year}"));

    assert_eq!(problems, []);
    assert_eq!(settings.fresh, Some(Duration::from_secs(year)));
}

#[test]
fn zero_or_negative_fresh_seconds_is_a_problem_that_says_to_leave_it_out_for_no_limit() {
    for secs in ["0", "-5", "1.5", "\"30\""] {
        let (settings, problems) = settings(&format!("[selected_text]\nfresh_seconds = {secs}"));

        assert_eq!(settings.fresh, None, "{secs}");
        let [problem] = &problems[..] else {
            panic!("one problem for {secs}: {problems:?}");
        };
        assert!(problem.message.contains("leave it out"), "{}", problem.message);
    }
}
