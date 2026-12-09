use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::time::Duration;

use super::*;

const WAIT: Duration = Duration::from_secs(10);

fn path(text: &str) -> PathCandidate {
    candidate(text, None).unwrap()
}

/// What a check the test holds says and is told: each path it starts on arrives on `started`, and
/// it returns once `release` is sent to.
struct Held {
    started: Receiver<PathBuf>,
    release: Sender<()>,
    answers: Receiver<(u64, Option<Reading>)>,
}

/// Path checks whose every check waits for the test, as a stat on a hung network mount waits.
fn held() -> (PathChecks, Held) {
    let (started_sender, started) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (answer_sender, answers) = mpsc::channel();
    let checks = PathChecks::start(
        move |candidate: &PathCandidate| {
            started_sender.send(candidate.path.clone()).unwrap();
            released.recv().unwrap();
            None
        },
        move |id, reading| answer_sender.send((id, reading)).is_ok(),
    )
    .unwrap();
    (
        checks,
        Held {
            started,
            release,
            answers,
        },
    )
}

#[test]
fn a_path_check_never_holds_up_the_caller_and_answers_once_it_returns() {
    let (checks, held) = held();

    let dropped = checks.check(1, path("/a"));

    assert_eq!(dropped, None);
    assert_eq!(held.started.recv_timeout(WAIT).unwrap(), PathBuf::from("/a"));
    assert!(held.answers.try_recv().is_err());
    held.release.send(()).unwrap();
    assert_eq!(held.answers.recv_timeout(WAIT).unwrap(), (1, None));
}

#[test]
fn while_a_check_hangs_only_the_newest_path_waits_and_the_one_it_replaces_is_handed_back() {
    let (checks, held) = held();
    assert_eq!(checks.check(1, path("/hung")), None);
    held.started.recv_timeout(WAIT).unwrap();

    let first = checks.check(2, path("/b"));
    let second = checks.check(3, path("/c"));

    assert_eq!(first, None);
    assert_eq!(second, Some(2));
    assert!(held.started.try_recv().is_err());
    held.release.send(()).unwrap();
    assert_eq!(held.answers.recv_timeout(WAIT).unwrap(), (1, None));
    assert_eq!(held.started.recv_timeout(WAIT).unwrap(), PathBuf::from("/c"));
    held.release.send(()).unwrap();
    assert_eq!(held.answers.recv_timeout(WAIT).unwrap(), (3, None));
}

#[test]
fn the_check_answers_with_the_reading_of_a_file_that_exists() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.md");
    std::fs::write(&file, "").unwrap();
    let (answer_sender, answers) = mpsc::channel();
    let checks = PathChecks::start(PathCandidate::check, move |id, reading| {
        answer_sender.send((id, reading)).is_ok()
    })
    .unwrap();

    checks.check(7, path(file.to_str().unwrap()));

    let (id, reading) = answers.recv_timeout(WAIT).unwrap();
    assert_eq!(id, 7);
    assert_eq!(reading.unwrap().item.kind, ItemKind::File { path: file });
}
