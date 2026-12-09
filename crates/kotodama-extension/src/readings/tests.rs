use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use kotodama_protocol::Clipboard;

use super::*;

fn text(text: &str) -> Clipboard {
    Clipboard::Text(text.into())
}

/// A clock the test moves on by hand.
#[derive(Clone)]
struct Clock(Arc<Mutex<Instant>>);

impl Clock {
    fn new() -> Self {
        Clock(Arc::new(Mutex::new(Instant::now())))
    }

    fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }

    fn kept(&self) -> Kept {
        let clock = self.clone();
        Kept::with_clock(move || *clock.0.lock().unwrap())
    }
}

#[test]
fn a_kept_result_is_copied_by_copy_and_pasted_by_paste() {
    let mut kept = Kept::default();
    kept.result("maths-6", "143636");
    let copied = kept.take("maths-6", COPY);
    kept.result("maths-6", "143636");
    let pasted = kept.take("maths-6", PASTE);

    assert_eq!(copied, Some(Outcome::Copy(text("143636"))));
    assert_eq!(pasted, Some(Outcome::Paste(text("143636"))));
}

#[test]
fn an_outcome_is_kept_for_its_own_reading_and_action() {
    let keep = || {
        let mut kept = Kept::default();
        kept.result("maths-6", "87");
        kept.keep("maths-6", "copy-count", Outcome::Copy(text("3")));
        kept
    };

    assert_eq!(keep().take("maths-6", "copy-count"), Some(Outcome::Copy(text("3"))));
    assert_eq!(keep().take("maths-6", "copy-max"), None);
    assert_eq!(keep().take("maths-7", COPY), None);
}

#[test]
fn taking_an_outcome_forgets_every_one_kept() {
    let mut kept = Kept::default();
    kept.result("maths-6", "87");
    kept.result("date-6", "Tuesday");

    assert!(kept.take("maths-6", COPY).is_some());

    assert_eq!(kept.take("maths-6", COPY), None);
    assert_eq!(kept.take("date-6", COPY), None);
}

#[test]
fn forgetting_drops_the_outcomes_of_the_opening_before() {
    let mut kept = Kept::default();
    kept.result("maths-6", "87");

    kept.forget();

    assert_eq!(kept.take("maths-6", COPY), None);
}

#[test]
fn an_outcome_is_held_for_ten_minutes_after_the_answer_and_no_longer() {
    let clock = Clock::new();
    let mut kept = clock.kept();
    kept.result("maths-6", "87");
    clock.advance(HOLD.saturating_sub(Duration::from_millis(1)));
    assert_eq!(kept.take("maths-6", COPY), Some(Outcome::Copy(text("87"))));

    kept.result("maths-7", "87");
    clock.advance(Duration::from_secs(60));
    kept.keep("maths-7", "copy-count", Outcome::Copy(text("3")));
    clock.advance(HOLD.saturating_sub(Duration::from_secs(60)));

    assert_eq!(kept.take("maths-7", "copy-count"), None);
}

#[test]
fn outcomes_held_ten_minutes_with_no_action_are_gone_from_memory() {
    let clock = Clock::new();
    let mut kept = clock.kept();
    kept.result("maths-6", "87");

    clock.advance(HOLD);
    drop(kept.shared.lock());
    kept.shared.changed.notify_all();

    let waited = Instant::now();
    while kept.held() > 0 {
        assert!(waited.elapsed() < Duration::from_secs(10), "still held");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn outcomes_kept_after_the_bound_are_held_for_ten_minutes_of_their_own() {
    let clock = Clock::new();
    let mut kept = clock.kept();
    kept.result("maths-6", "87");
    clock.advance(HOLD);
    kept.forget();

    kept.result("maths-7", "45");

    assert_eq!(kept.take("maths-7", COPY), Some(Outcome::Copy(text("45"))));
}

#[test]
fn the_kept_outcomes_never_print() {
    let mut kept = Kept::default();
    kept.result("maths-6", "143636");

    let printed = format!("{kept:?}");

    assert!(!printed.contains("143636"), "{printed}");
    assert!(!printed.contains("maths-6"), "{printed}");
}

#[test]
fn a_reading_copies_its_result_first_then_pastes_it() {
    let actions = result_actions();

    let ids: Vec<&str> = actions.iter().map(|action| action.id.as_str()).collect();

    assert_eq!(ids, [COPY, PASTE]);
}
