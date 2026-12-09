use std::io;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use kotodama_protocol::Clipboard;

use super::*;

fn text(text: &str) -> Clipboard {
    Clipboard::Text(text.into())
}

/// A clock the test moves on by hand, with an alarm that rings as the clock
/// passes it, as a timer on `CLOCK_BOOTTIME` rings on resume.
#[derive(Clone, Default)]
struct Driven(Arc<(Mutex<Time>, Condvar)>);

#[derive(Default)]
struct Time {
    now: Duration,
    alarm: Option<Duration>,
    sleeping: bool,
}

impl Driven {
    fn advance(&self, by: Duration) {
        self.time().now += by;
        self.0.1.notify_all();
    }

    fn kept(&self) -> Kept {
        Kept::with_clock(self.clone())
    }

    /// Returns once the forgetting thread sleeps on the alarm.
    fn wait_for_the_forgetting_thread(&self) {
        let mut time = self.time();
        while !time.sleeping {
            let (woken, timeout) = self.0.1.wait_timeout(time, Duration::from_secs(10)).unwrap();
            assert!(!timeout.timed_out(), "the forgetting thread never slept");
            time = woken;
        }
    }

    fn time(&self) -> MutexGuard<'_, Time> {
        self.0.0.lock().unwrap()
    }
}

impl clock::Clock for Driven {
    fn now(&self) -> Duration {
        self.time().now
    }

    fn alarm(&self) -> io::Result<Box<dyn Alarm>> {
        Ok(Box::new(self.clone()))
    }
}

impl Alarm for Driven {
    fn set(&self, at: Option<Duration>) {
        self.time().alarm = at;
        self.0.1.notify_all();
    }

    fn sleep(&self) -> io::Result<()> {
        let mut time = self.time();
        time.sleeping = true;
        self.0.1.notify_all();
        while time.alarm.is_none_or(|at| time.now < at) {
            time = self.0.1.wait(time).unwrap();
        }
        time.alarm = None;
        time.sleeping = false;
        Ok(())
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
    let clock = Driven::default();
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
    let clock = Driven::default();
    let mut kept = clock.kept();
    kept.result("maths-6", "87");

    clock.advance(HOLD);

    let waited = Instant::now();
    while kept.held() > 0 {
        assert!(waited.elapsed() < Duration::from_secs(10), "still held");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn outcomes_are_gone_from_memory_when_the_clock_jumps_past_the_bound_while_the_forgetting_thread_sleeps() {
    let clock = Driven::default();
    let mut kept = clock.kept();
    kept.result("maths-6", "87");
    clock.wait_for_the_forgetting_thread();

    clock.advance(HOLD);

    let waited = Instant::now();
    while kept.held() > 0 {
        assert!(waited.elapsed() < Duration::from_secs(5), "still held");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn outcomes_kept_after_the_bound_are_held_for_ten_minutes_of_their_own() {
    let clock = Driven::default();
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
