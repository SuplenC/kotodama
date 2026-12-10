use std::time::Duration;
use std::time::Instant;

use super::Keymap;
use super::settle_left;
use crate::engine::DEFAULT_SETTLE;

#[test]
fn keys_wait_a_bounded_moment_after_the_menu_closes() {
    let closed = Instant::now();
    let ms = Duration::from_millis;
    assert_eq!(settle_left(closed, DEFAULT_SETTLE, closed), ms(50));
    // Connecting and uploading the keymap count towards it.
    assert_eq!(settle_left(closed, DEFAULT_SETTLE, closed + ms(20)), ms(30));
    assert_eq!(settle_left(closed, DEFAULT_SETTLE, closed + ms(80)), Duration::ZERO);
    assert_eq!(settle_left(closed, ms(200), closed + ms(80)), ms(120));
}

#[test]
fn each_distinct_character_gets_one_key() {
    let keymap = Keymap::new("hi\nhi");
    assert_eq!(keymap.code('h'), Some(1));
    assert_eq!(keymap.code('i'), Some(2));
    assert_eq!(keymap.code('\n'), Some(3));
    assert_eq!(keymap.code('x'), None);
}

#[test]
fn the_keymap_names_unicode_keysyms_and_return_for_newline() {
    let xkb = Keymap::new("é\n").to_xkb();
    assert!(xkb.contains("<K1> = 9;"), "{xkb}");
    assert!(xkb.contains("key <K1> {[U00E9]};"), "{xkb}");
    assert!(xkb.contains("key <K2> {[Return]};"), "{xkb}");
    assert!(xkb.contains("maximum = 11;"), "{xkb}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_connection_that_cant_be_used_is_tried_again_ever_later_up_to_half_a_minute() {
    use super::linux::retry_after;

    let ms = Duration::from_millis;

    assert_eq!(retry_after(0), Duration::ZERO);
    assert_eq!(retry_after(1), ms(100));
    assert_eq!(retry_after(2), ms(200));
    assert_eq!(retry_after(9), Duration::from_secs(25) + ms(600));
    assert_eq!(retry_after(10), Duration::from_secs(30));
    assert_eq!(retry_after(u32::MAX), Duration::from_secs(30));
}

/// The desktop thread against a compositor faked in the test's process.
#[cfg(target_os = "linux")]
mod primary_selection {
    use std::collections::BTreeSet;
    use std::ffi::OsString;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::MutexGuard;
    use std::sync::PoisonError;
    use std::sync::mpsc;
    use std::sync::mpsc::Receiver;
    use std::time::Duration;
    use std::time::Instant;

    use kotodama_extension::testing::compositor::Compositor;
    use kotodama_extension::testing::compositor::Source;
    use kotodama_extension::wayland::Display;
    use kotodama_protocol::Clipboard;
    use tempfile::TempDir;

    use super::super::Wayland;
    use crate::daemon::Desktop;
    use crate::daemon::Event;
    use crate::daemon::Output;
    use crate::selected_text::Changes;
    use crate::selected_text::MAX_BYTES;
    use crate::selected_text::Text;
    use crate::selected_text::WAIT;

    const PATIENCE: Duration = Duration::from_secs(5);
    /// How long a test gives the desktop thread to do what it must not.
    const A_WHILE: Duration = Duration::from_millis(500);
    const TEXT: &[&str] = &["UTF8_STRING", "text/plain;charset=utf-8", "text/plain"];

    /// Held by each test here that watches the primary selection, from
    /// before it watches until its desktop is gone. Those start the only
    /// `wayland-wait` threads in this process, so a test that holds it tells
    /// the one its desktop starts from those of the tests before it.
    static WATCHING: Mutex<()> = Mutex::new(());

    fn watch_alone() -> MutexGuard<'static, ()> {
        WATCHING.lock().unwrap_or_else(PoisonError::into_inner)
    }

    struct Desk {
        _dir: TempDir,
        compositor: Compositor,
        wayland: Wayland,
        events: Receiver<Event>,
        changes: Arc<Changes>,
        /// Last, so it is let go once the desktop is gone.
        _alone: MutexGuard<'static, ()>,
    }

    /// The desktop thread watching the primary selection of a faked
    /// compositor that holds `standing`, once it has bound data-control.
    fn watching(standing: Option<Source>) -> Desk {
        let alone = watch_alone();
        let dir = tempfile::tempdir().unwrap();
        let compositor = Compositor::start(dir.path().join("wayland-test"));
        if let Some(source) = standing {
            compositor.set_primary(source);
        }
        let (events_tx, events) = mpsc::channel();
        let mut wayland = Wayland::on(compositor.display(), events_tx);
        let changes = Arc::new(Changes::new(Instant::now()));
        wayland.watch_selection(Some(Arc::clone(&changes)));
        compositor.wait_for_devices(1);
        Desk {
            _dir: dir,
            compositor,
            wayland,
            events,
            changes,
            _alone: alone,
        }
    }

    impl Desk {
        /// Waits until the desktop thread has noted a change.
        fn wait_for_change(&self) -> Instant {
            let until = Instant::now() + PATIENCE;
            loop {
                if let Some(at) = self.changes.last() {
                    return at;
                }
                assert!(Instant::now() < until, "no change was noted");
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        /// Asks for the text held, with a deadline no source that answers
        /// misses on a loaded machine, and returns the answer and how long
        /// it took.
        fn read(&mut self, id: u64) -> (Option<String>, Duration) {
            let (text, _, took) = self.read_by(id, Instant::now() + PATIENCE);
            (text, took)
        }

        /// Asks for the text held by `deadline`, and returns the answer,
        /// whether the source was too slow, and how long it took.
        fn read_by(&mut self, id: u64, deadline: Instant) -> (Option<String>, bool, Duration) {
            let asked = Instant::now();
            self.wayland.read_selection(id, deadline);
            match self.events.recv_timeout(PATIENCE).expect("the desktop thread answers") {
                Event::SelectedText {
                    id: answered,
                    text,
                    too_slow,
                } => {
                    assert_eq!(answered, id);
                    (text.map(|text| text.as_str().to_owned()), too_slow, asked.elapsed())
                }
                other => panic!("not an answer: {other:?}"),
            }
        }
    }

    #[test]
    fn a_primary_selection_standing_when_data_control_first_binds_is_held_unread() {
        let mut desk = watching(Some(Source::new(TEXT, "hours old")));

        desk.wait_for_change();
        assert_eq!(desk.compositor.receives(), Vec::<String>::new());

        assert_eq!(desk.read(1).0.as_deref(), Some("hours old"));
    }

    /// A desktop thread watching a faked compositor on `socket` that it has
    /// bound, with the primary selection highlighted and noted: the
    /// desktop, the answers to its reads, where it notes changes and when
    /// it noted that one.
    fn highlighted_on(socket: &std::path::Path) -> (Compositor, Wayland, Receiver<Event>, Arc<Changes>, Instant) {
        let compositor = Compositor::start(socket.to_owned());
        let (events_tx, events) = mpsc::channel();
        let mut wayland = Wayland::on(compositor.display(), events_tx);
        let changes = Arc::new(Changes::new(Instant::now()));
        wayland.watch_selection(Some(Arc::clone(&changes)));
        compositor.wait_for_devices(1);
        compositor.set_primary(Source::new(TEXT, "hello"));
        let until = Instant::now() + PATIENCE;
        let noted = loop {
            if let Some(at) = changes.last() {
                break at;
            }
            assert!(Instant::now() < until, "no change was noted");
            std::thread::sleep(Duration::from_millis(1));
        };
        (compositor, wayland, events, changes, noted)
    }

    #[test]
    fn a_highlight_standing_after_the_compositor_comes_back_keeps_its_time() {
        let _alone = watch_alone();
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("wayland-test");
        let (compositor, mut wayland, events, changes, noted) = highlighted_on(&socket);

        drop(compositor);
        let compositor = Compositor::start_with_primary(socket, Source::new(TEXT, "hello"));
        compositor.wait_for_devices(1);
        wayland.read_selection(1, Instant::now() + PATIENCE);
        let answer = events.recv_timeout(PATIENCE).expect("the desktop thread answers");

        let Event::SelectedText { text, .. } = answer else {
            panic!("not an answer: {answer:?}");
        };
        assert_eq!(text.as_ref().map(Text::as_str), Some("hello"));
        assert_eq!(changes.last(), Some(noted));
    }

    #[test]
    fn a_compositor_that_comes_back_without_data_control_forgets_the_highlight() {
        let _alone = watch_alone();
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("wayland-test");
        let (compositor, _wayland, _events, changes, _) = highlighted_on(&socket);

        drop(compositor);
        let compositor = Compositor::start_without_data_control(socket);

        let until = Instant::now() + PATIENCE;
        while compositor.clients() == 0 || changes.last().is_some() {
            assert!(Instant::now() < until, "the change was kept");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_read_that_finds_nothing_held_forgets_the_change() {
        let mut desk = watching(None);
        // Answered once the bind's announcement of nothing standing is
        // handled, which would forget the change by itself.
        desk.read(1);
        desk.changes.note(Instant::now());

        let (text, _) = desk.read(2);

        assert_eq!(text, None);
        assert_eq!(desk.changes.last(), None);
    }

    #[test]
    fn a_highlight_gone_when_the_compositor_comes_back_stays_forgotten() {
        let _alone = watch_alone();
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("wayland-test");
        let (compositor, _wayland, _events, changes, _) = highlighted_on(&socket);

        drop(compositor);
        let compositor = Compositor::start(socket);
        compositor.wait_for_devices(1);

        let until = Instant::now() + PATIENCE;
        while changes.last().is_some() {
            assert!(Instant::now() < until, "the change was kept");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_change_is_noted_at_its_last_announcement_and_never_read() {
        let desk = watching(None);

        desk.compositor.set_primary(Source::new(TEXT, "h"));
        desk.compositor.set_primary(Source::new(TEXT, "hel"));
        let last = Instant::now();
        desk.compositor.set_primary(Source::new(TEXT, "hello"));
        desk.compositor.wait_for_destroyed(2);

        assert!(desk.wait_for_change() >= last);
        assert_eq!(desk.compositor.receives(), Vec::<String>::new());
    }

    #[test]
    fn a_sensitive_offer_or_one_without_text_is_no_selected_text() {
        let desk = watching(None);
        desk.compositor.set_primary(Source::new(TEXT, "hello"));
        desk.wait_for_change();

        desk.compositor
            .set_primary(Source::new(&["text/plain", "x-kde-passwordManagerHint"], "hunter2"));
        desk.compositor.wait_for_destroyed(2);
        assert_eq!(desk.changes.last(), None);

        desk.compositor.set_primary(Source::new(&["image/png"], "png"));
        desk.compositor.wait_for_destroyed(3);
        assert_eq!(desk.changes.last(), None);
        assert_eq!(desk.compositor.receives(), Vec::<String>::new());
    }

    #[test]
    fn a_cleared_primary_selection_is_no_selected_text() {
        let desk = watching(None);
        desk.compositor.set_primary(Source::new(TEXT, "hello"));
        desk.wait_for_change();

        desk.compositor.clear_primary();
        desk.compositor.wait_for_destroyed(1);

        assert_eq!(desk.changes.last(), None);
    }

    #[test]
    fn a_read_gets_the_text_in_the_best_text_type_and_the_offer_stays() {
        let mut desk = watching(None);
        desk.compositor.set_primary(Source::new(TEXT, "  475,237 - 331,601\n"));
        desk.wait_for_change();

        assert_eq!(desk.read(7).0.as_deref(), Some("  475,237 - 331,601\n"));
        assert_eq!(desk.read(8).0.as_deref(), Some("  475,237 - 331,601\n"));
        assert_eq!(desk.compositor.receives(), ["text/plain;charset=utf-8"; 2]);
        assert_eq!(desk.compositor.destroyed(), 0);
    }

    #[test]
    fn a_source_slower_than_the_deadline_loses_its_turn_and_its_change_stays_noted() {
        let mut desk = watching(None);
        desk.compositor
            .set_primary(Source::new(TEXT, "slow").after(Duration::from_secs(2)));
        let noted = desk.wait_for_change();

        let (text, too_slow, took) = desk.read_by(1, Instant::now() + WAIT);

        assert_eq!(text, None);
        assert!(too_slow);
        assert!(took < Duration::from_secs(1), "the read took {took:?}");
        assert_eq!(desk.changes.last(), Some(noted));
    }

    #[test]
    fn a_source_left_only_the_end_of_the_wait_is_not_called_slow() {
        let mut desk = watching(None);
        desk.compositor
            .set_primary(Source::new(TEXT, "slow").after(Duration::from_secs(2)));
        let noted = desk.wait_for_change();

        let (text, too_slow, _) = desk.read_by(1, Instant::now() + WAIT / 3);

        assert_eq!((text, too_slow), (None, false));
        assert_eq!(desk.changes.last(), Some(noted));
    }

    #[test]
    fn a_read_whose_deadline_passed_before_it_started_never_asks_the_source_nor_calls_it_slow() {
        let mut desk = watching(None);
        desk.compositor.set_primary(Source::new(TEXT, "hello"));
        let noted = desk.wait_for_change();

        let (text, too_slow, _) = desk.read_by(1, Instant::now());

        assert_eq!((text, too_slow), (None, false));
        assert_eq!(desk.compositor.receives(), Vec::<String>::new());
        assert_eq!(desk.changes.last(), Some(noted));
    }

    #[test]
    fn text_over_64_kib_is_no_selected_text() {
        let mut desk = watching(None);
        desk.compositor
            .set_primary(Source::new(TEXT, vec![b'a'; MAX_BYTES + 1]));
        desk.wait_for_change();
        assert_eq!(desk.read(1).0, None);
        assert_eq!(desk.changes.last(), None);

        desk.compositor.set_primary(Source::new(TEXT, vec![b'a'; MAX_BYTES]));
        desk.wait_for_change();
        assert_eq!(desk.read(2).0.map(|text| text.len()), Some(MAX_BYTES));
    }

    #[test]
    fn empty_whitespace_or_text_that_isnt_utf8_is_no_selected_text() {
        let mut desk = watching(None);
        for (n, data) in [&b""[..], b" \n\t", b"caf\xe9"].into_iter().enumerate() {
            desk.compositor.set_primary(Source::new(TEXT, data));
            desk.compositor.wait_for_destroyed(n);
            desk.wait_for_change();

            assert_eq!(desk.read(n as u64).0, None);
            assert_eq!(desk.changes.last(), None);
        }
    }

    #[test]
    fn an_offer_read_as_no_text_is_forgotten_and_never_asked_again() {
        let mut desk = watching(None);
        desk.compositor.set_primary(Source::new(TEXT, b""));
        desk.wait_for_change();
        desk.read(1);

        let (text, _) = desk.read(2);

        assert_eq!(text, None);
        assert_eq!(desk.changes.last(), None);
        assert_eq!(desk.compositor.receives().len(), 1);
    }

    #[test]
    fn a_read_with_nothing_held_answers_at_once() {
        let mut desk = watching(None);

        let (text, took) = desk.read(1);

        assert_eq!(text, None);
        assert!(took < WAIT, "the read took {took:?}");
    }

    #[test]
    fn once_watching_stops_nothing_is_noted_or_held() {
        let mut desk = watching(None);
        desk.compositor.set_primary(Source::new(TEXT, "hello"));
        desk.wait_for_change();

        desk.wayland.watch_selection(None);
        desk.compositor.set_primary(Source::new(TEXT, "hello again"));
        desk.compositor.wait_for_destroyed(2);

        assert_eq!(desk.changes.last(), None);
        assert_eq!(desk.read(1).0, None);
    }

    #[test]
    fn a_paste_with_no_virtual_keyboard_leaves_the_clipboard_and_the_connection_alone() {
        let mut desk = watching(None);
        desk.compositor.set_primary(Source::new(TEXT, "hello"));
        desk.wait_for_change();

        desk.wayland.output(Output::Paste(Clipboard::Text("pasted".into())));
        let (text, _) = desk.read(1);

        assert_eq!(desk.compositor.selections(), 0);
        assert_eq!(text.as_deref(), Some("hello"));
        assert_eq!(desk.compositor.clients(), 1);
    }

    #[test]
    fn a_compositor_the_thread_cant_use_is_tried_again_after_a_while() {
        let _alone = watch_alone();
        let dir = tempfile::tempdir().unwrap();
        let compositor = Compositor::start_without_seat(dir.path().join("wayland-test"));
        let (events, _answers) = mpsc::channel();
        let mut wayland = Wayland::on(compositor.display(), events);

        wayland.watch_selection(Some(Arc::new(Changes::new(Instant::now()))));
        std::thread::sleep(A_WHILE);

        let tries = compositor.clients();
        assert!((1..10).contains(&tries), "{tries} connections");
    }

    #[test]
    fn a_client_a_request_set_up_and_lost_is_waited_for_again_without_the_backoff() {
        let _alone = watch_alone();
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("wayland-test");
        let seatless = Compositor::start_without_seat(socket.clone());
        let (events, answers) = mpsc::channel();
        let mut wayland = Wayland::on(seatless.display(), events);
        wayland.watch_selection(Some(Arc::new(Changes::new(Instant::now()))));
        // Six connections it couldn't use put the next wait 3.2 s off.
        seatless.wait_for_gone(6);
        drop(seatless);
        let compositor = Compositor::start(socket.clone());
        wayland.output(Output::Copy(Clipboard::Text("copied".into())));
        // Answered once the copy is done, on the client the copy set up.
        wayland.read_selection(1, Instant::now() + WAIT);
        answers.recv_timeout(PATIENCE).expect("the desktop thread answers");
        assert_eq!(compositor.selections(), 1);

        drop(compositor);
        let compositor = Compositor::start(socket);

        let until = Instant::now() + Duration::from_secs(3);
        while compositor.devices() == 0 {
            assert!(Instant::now() < until, "the wait waited out the backoff");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn dropping_the_desktop_ends_its_thread_and_its_connection() {
        let Desk {
            _dir,
            compositor,
            wayland,
            _alone,
            ..
        } = watching(None);

        drop(wayland);

        compositor.wait_for_gone(1);
    }

    /// The threads of this process that wait for the compositor, by id.
    fn waiting_threads() -> BTreeSet<OsString> {
        (std::fs::read_dir("/proc/self/task").unwrap().flatten())
            .map(|task| task.file_name())
            .filter(waits)
            .collect()
    }

    /// Whether the thread `id` of this process waits for the compositor.
    fn waits(id: &OsString) -> bool {
        let comm = std::path::Path::new("/proc/self/task").join(id).join("comm");
        std::fs::read_to_string(comm).is_ok_and(|comm| comm.trim() == "wayland-wait")
    }

    #[test]
    fn dropping_the_desktop_ends_its_wait_for_a_compositor_that_never_comes() {
        let _alone = watch_alone();
        let before = waiting_threads();
        let dir = tempfile::tempdir().unwrap();
        let (events, answers) = mpsc::channel();
        let mut wayland = Wayland::on(
            Display::new(Some(dir.path().join("wayland-test").into_os_string()), None),
            events,
        );
        wayland.watch_selection(Some(Arc::new(Changes::new(Instant::now()))));
        // The thread starts waiting on its next turn, which the second read
        // is handled on.
        for id in 1..=2 {
            wayland.read_selection(id, Instant::now() + WAIT);
            answers.recv_timeout(PATIENCE).expect("the desktop thread answers");
        }
        // A thread takes its name once it runs, which may be a moment after
        // it is started.
        let until = Instant::now() + PATIENCE;
        let own = loop {
            let own: Vec<OsString> = waiting_threads().difference(&before).cloned().collect();
            if !own.is_empty() || Instant::now() >= until {
                break own;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(own.len(), 1, "{own:?}");

        drop(wayland);

        let until = Instant::now() + PATIENCE;
        while own.iter().any(waits) {
            assert!(Instant::now() < until, "the wait for the compositor goes on");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_wait_for_the_compositor_given_up_never_connects() {
        let _alone = watch_alone();
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("wayland-test");
        let (events, answers) = mpsc::channel();
        let mut wayland = Wayland::on(Display::new(Some(socket.clone().into_os_string()), None), events);
        wayland.watch_selection(Some(Arc::new(Changes::new(Instant::now()))));
        // The thread starts waiting on its next turn, which the second read
        // is handled on.
        for id in 1..=2 {
            wayland.read_selection(id, Instant::now() + WAIT);
            answers.recv_timeout(PATIENCE).expect("the desktop thread answers");
        }
        wayland.watch_selection(None);

        let compositor = Compositor::start(socket);
        std::thread::sleep(A_WHILE);

        assert_eq!(compositor.devices(), 0);
    }
}
