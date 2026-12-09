use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::UNIX_EPOCH;

use super::*;
use crate::forge::Forge;
use crate::forge::Repository;

/// Long enough for any answer: a test that waits this long has failed.
const WAIT: Duration = Duration::from_secs(10);

/// The deadline of the tests, long enough that a look let go answers within it however busy the
/// machine is.
const TEST_DEADLINE: Duration = Duration::from_secs(1);

/// A project at `/p/<name>` whose remote is `me/<name>` on GitHub.
fn project(name: &str) -> Project {
    Project {
        name: name.to_owned(),
        path: PathBuf::from(format!("/p/{name}")),
        remote: Some(Repository {
            forge: Forge::GitHub,
            path: format!("me/{name}"),
        }),
    }
}

/// `b` was worked in after `a`.
fn worked(path: &Path) -> SystemTime {
    let seconds = if path.ends_with("b") { 2 } else { 1 };
    UNIX_EPOCH + Duration::from_secs(seconds)
}

fn asked(invocation: u64) -> Asked {
    Asked { invocation, number: 7 }
}

fn names(ranked: &Ranked) -> Vec<&str> {
    ranked.projects.iter().map(|project| project.name.as_str()).collect()
}

#[test]
fn a_look_at_the_projects_that_hangs_holds_up_no_caller_and_is_answered_unranked_in_time() {
    let (release, held) = mpsc::channel::<()>();
    let (answer, answers) = mpsc::channel();
    let recency = Arc::new(
        Recency::start_with(
            TEST_DEADLINE,
            move |path| {
                // Held until `release` is dropped, as a stat on a mount that doesn't answer.
                let _ = held.recv();
                Some(worked(path))
            },
            move |ranked| {
                let _ = answer.send(ranked);
            },
        )
        .unwrap(),
    );
    let projects = vec![project("a"), project("b")];

    let (returned, has_returned) = mpsc::channel();
    let caller = Arc::clone(&recency);
    let asking = projects.clone();
    thread::spawn(move || {
        caller.rank(asked(1), asking);
        let _ = returned.send(());
    });
    if has_returned.recv_timeout(WAIT).is_err() {
        drop(release);
        panic!("asking waited for the projects' files");
    }
    let first = answers.recv_timeout(WAIT).expect("an answer while the look is held");
    recency.rank(asked(2), projects.clone());
    let second = answers
        .recv_timeout(WAIT)
        .expect("an answer while the look is still held");
    drop(release);
    recency.rank(asked(3), projects);
    let third = answers.recv_timeout(WAIT).expect("an answer once the look is let go");

    assert_eq!((first.asked, names(&first)), (asked(1), vec!["a", "b"]));
    assert_eq!((second.asked, names(&second)), (asked(2), vec!["a", "b"]));
    assert_eq!((third.asked, names(&third)), (asked(3), vec!["b", "a"]));
}

#[test]
fn an_answer_prints_nothing_of_the_number() {
    let printed = format!(
        "{:?}",
        Asked {
            invocation: 1,
            number: 4242
        }
    );

    assert!(!printed.contains("4242"), "{printed}");
}

#[test]
fn a_request_whose_look_at_the_projects_died_is_answered_unranked_and_so_is_every_later_one() {
    let (answer, answers) = mpsc::channel();
    let recency = Recency::start_with(
        TEST_DEADLINE,
        |_: &Path| -> Option<SystemTime> { panic!("the look at the projects' files dies") },
        move |ranked| {
            let _ = answer.send(ranked);
        },
    )
    .unwrap();
    let projects = vec![project("b"), project("a")];

    recency.rank(asked(1), projects.clone());
    let first = answers.recv_timeout(WAIT).expect("an answer though the look died");
    recency.rank(asked(2), projects);
    let second = answers.recv_timeout(WAIT).expect("an answer after the look died");

    assert_eq!((first.asked, names(&first)), (asked(1), vec!["a", "b"]));
    assert_eq!((second.asked, names(&second)), (asked(2), vec!["a", "b"]));
}
