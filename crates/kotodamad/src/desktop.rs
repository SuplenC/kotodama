//! Typing and pasting into the focused window over Wayland, and watching the
//! primary selection for the Selected text. Text is typed through the
//! virtual-keyboard protocol with a keymap made for it, as `wtype` does, so
//! any character can be typed whatever the user's layout. A copy sets the
//! clipboard through ext-data-control, or wlr-data-control on a compositor
//! that has only that (`kotodama_extension::wayland`, shared with the
//! clipboard Extension); a paste does, then sends Ctrl+V, or Ctrl+Shift+V, or
//! types the text instead, as `[desktop] paste` says.
//!
//! The Wayland connection lives on a thread of its own and stays open: the
//! Daemon must keep serving the clipboard it set until something else takes
//! it. It opens on the first request, or, while the Daemon watches the
//! primary selection, as soon as the compositor is there, waited for on a
//! thread of its own. A connection that can't be used, as on a compositor
//! with no seat, is logged once and tried again after a backoff. Dropping
//! [`Wayland`] ends both threads and closes the connection. The compositor is found without
//! `WAYLAND_DISPLAY` too (`kotodama_extension::wayland::Display`), so a Daemon started before the
//! compositor's environment reached it still types; a request that finds no
//! compositor fails, and the next one tries again. A request the compositor
//! can't serve, such as a paste with no virtual keyboard, fails before it
//! changes anything and leaves the connection up: only a broken connection
//! is dropped, since dropping it would empty the clipboard it serves and
//! lose the primary selection it holds.
//!
//! While watched, each change of the primary selection is noted by its time
//! alone, in `selected_text::Changes`, and its offer is held unread, the one
//! before it destroyed. What stands when data-control is bound, which the
//! compositor announces to every client that binds, is held too: after the
//! compositor came back it keeps the time noted before, and with nothing
//! noted before it is noted at the bind, its age unknown, so the Daemon
//! offers it only with no `fresh_seconds`. An offer that a password manager marked, or that has no
//! text, is noted as nothing. The text is read only when the Daemon asks, as a
//! plain open finds a fresh change: through a pipe, until the source closes
//! it, has written over `selected_text::MAX_BYTES`, or the deadline passes.
//! An offer read in full, or past that size, that holds no Selected text is
//! let go and its change forgotten, so later opens don't read it again.
//!
//! Keys wait `[desktop] settle_ms` after the menu closes before they go out. The window
//! that gets the keyboard back may not take keys at once: `QtWayland` makes a
//! window active only after a round trip that follows `wl_keyboard.enter`,
//! and drops keys until then. Nothing on Wayland tells another client when
//! that is done. `zwp_input_method_v2` would deliver text without key events,
//! but a seat has one input method, which the user's own (`fcitx`, `IBus`) holds,
//! and many apps never enable a text input, so it can't replace keys. The
//! wait is the least bad bound: long enough for a client woken by `enter` to
//! get the CPU and answer, short enough not to be seen.
//!
//! # Owns
//!
//! - [`Wayland`]: the thread that types, pastes, copies and follows the primary selection, and its
//!   connection.
//! - [`Keymap`]: the keymap that lets any character be typed.
//! - Launching a Quicklink's command.
//!
//! # Not here
//!
//! - Finding the compositor and data-control: `kotodama_extension::wayland`.
//! - When output goes out, after the menus close: `daemon/front_ends.rs`.
//! - When the primary selection is read, and what is kept of it: `selected_text.rs`,
//!   `daemon/selected_text.rs`.

use std::fmt::Write as _;
#[cfg(target_os = "linux")]
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;
use std::time::Instant;

use kotodama_extension::Chain;

use crate::daemon::Desktop;
use crate::daemon::Event;
use crate::daemon::Output;
use crate::engine::DesktopSettings;
use crate::host::spawn;
#[cfg(target_os = "linux")]
use crate::selected_text::Changes;

/// The keymap a virtual keyboard uploads to type some text: one key per
/// distinct character, so the keymap stays small.
#[derive(Debug)]
pub struct Keymap {
    chars: Vec<char>,
}

impl Keymap {
    pub fn new(text: &str) -> Self {
        let mut chars: Vec<char> = Vec::new();
        for c in text.chars() {
            if !chars.contains(&c) {
                chars.push(c);
            }
        }
        Keymap { chars }
    }

    /// The evdev key code that types `c`.
    pub fn code(&self, c: char) -> Option<u32> {
        self.chars.iter().position(|&known| known == c).map(|at| at as u32 + 1)
    }

    /// The keymap in XKB's text format. Key code `n` is XKB key code `n + 8`.
    pub fn to_xkb(&self) -> String {
        let mut xkb = String::from("xkb_keymap {\nxkb_keycodes \"(unnamed)\" {\nminimum = 8;\n");
        let _ = writeln!(xkb, "maximum = {};", self.chars.len() + 9);
        for n in 1..=self.chars.len() {
            let _ = writeln!(xkb, "<K{n}> = {};", n + 8);
        }
        xkb.push_str(
            "};\nxkb_types \"(unnamed)\" { include \"complete\" };\n\
             xkb_compatibility \"(unnamed)\" { include \"complete\" };\n\
             xkb_symbols \"(unnamed)\" {\n",
        );
        for (n, &c) in self.chars.iter().enumerate() {
            let _ = writeln!(xkb, "key <K{}> {{[{}]}};", n + 1, keysym(c));
        }
        xkb.push_str("};\n};\n");
        xkb
    }
}

fn keysym(c: char) -> String {
    match c {
        '\n' => "Return".into(),
        '\t' => "Tab".into(),
        c => format!("U{:04X}", c as u32),
    }
}

/// The modifier masks for Shift and Control in the standard XKB modifier
/// order.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const SHIFT: u32 = 1;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const CONTROL: u32 = 1 << 2;

/// How much longer keys wait, `settle` after the request to send them came.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn settle_left(requested: Instant, settle: Duration, now: Instant) -> Duration {
    (requested + settle).saturating_duration_since(now)
}

/// Starts `command` as an Extension starts a program
/// (`kotodama_extension::launch::launch`): as a service of the user manager
/// when there is one, else as a child reaped when it exits. A thread of its
/// own starts it, because starting waits until the user manager has run it,
/// and the Daemon never waits for the user manager.
fn launch(command: Vec<String>) {
    let Some(program) = command.first() else {
        return;
    };
    spawn(format!("launch-{program}"), move || {
        if let Err(err) = kotodama_extension::launch::launch(&command, None) {
            log::error!("{err}");
        }
    });
}

/// Sends a desktop notification on a thread of its own, so a slow session bus
/// never holds up the Daemon.
fn notify(summary: String, body: String) {
    spawn("notify".into(), move || {
        if let Err(err) = crate::notify::send(&summary, &body) {
            log::warn!("couldn't show the notification “{summary}”: {}", Chain(&err));
        }
    });
}

/// Types, pastes and copies on the compositor's display, and follows its
/// primary selection.
#[derive(Debug)]
pub struct Wayland {
    #[cfg(target_os = "linux")]
    worker: Option<linux::Worker>,
    #[cfg(target_os = "linux")]
    display: kotodama_extension::wayland::Display,
    /// Where the answers to reads of the primary selection go.
    #[cfg(target_os = "linux")]
    events: Sender<Event>,
    settings: DesktopSettings,
}

impl Wayland {
    /// On the display in `WAYLAND_DISPLAY`, else the compositor's socket in
    /// the runtime directory, answering reads to `events`.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(unused_variables, reason = "only Linux has Wayland")
    )]
    pub fn new(events: Sender<Event>) -> Self {
        Wayland {
            #[cfg(target_os = "linux")]
            worker: None,
            #[cfg(target_os = "linux")]
            display: kotodama_extension::wayland::Display::from_env(),
            #[cfg(target_os = "linux")]
            events,
            settings: DesktopSettings::default(),
        }
    }

    /// On `display`, answering reads to `events`.
    #[cfg(all(test, target_os = "linux"))]
    fn on(display: kotodama_extension::wayland::Display, events: Sender<Event>) -> Self {
        Wayland {
            display,
            ..Wayland::new(events)
        }
    }
}

#[cfg(target_os = "linux")]
impl Wayland {
    /// Hands `request` to the thread, starting it first if need be. False
    /// when there is no thread to take it.
    fn send(&mut self, request: linux::Request) -> bool {
        if self.worker.is_none() {
            self.worker = linux::Worker::start(self.display.clone(), self.events.clone())
                .map_err(|err| log::error!("can't type, paste or follow the primary selection: {err}"))
                .ok();
        }
        let Some(worker) = &self.worker else {
            return false;
        };
        if worker.send(request) {
            return true;
        }
        self.worker = None;
        false
    }
}

#[cfg(target_os = "linux")]
impl Desktop for Wayland {
    fn configure(&mut self, settings: DesktopSettings) {
        self.settings = settings;
    }

    fn launch(&mut self, command: Vec<String>) {
        launch(command);
    }

    fn notify(&mut self, summary: String, body: String) {
        notify(summary, body);
    }

    fn output(&mut self, output: Output) {
        self.send(linux::Request::Output(output, Instant::now(), self.settings));
    }

    fn watch_selection(&mut self, changes: Option<Arc<Changes>>) {
        if changes.is_none() && self.worker.is_none() {
            return;
        }
        self.send(linux::Request::Watch(changes));
    }

    fn read_selection(&mut self, id: u64, deadline: Instant) {
        if !self.send(linux::Request::Read { id, deadline }) {
            let _ = self.events.send(Event::SelectedText {
                id,
                text: None,
                too_slow: false,
            });
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl Desktop for Wayland {
    fn configure(&mut self, settings: DesktopSettings) {
        self.settings = settings;
    }

    fn launch(&mut self, command: Vec<String>) {
        launch(command);
    }

    fn notify(&mut self, summary: String, body: String) {
        notify(summary, body);
    }

    fn output(&mut self, _output: Output) {
        log::error!("typing, pasting and copying need Wayland, which only Linux has");
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::io;
    use std::io::Read as _;
    use std::io::Write;
    use std::os::fd::AsFd;
    use std::os::fd::OwnedFd;
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::sync::mpsc::Receiver;
    use std::sync::mpsc::Sender;
    use std::thread;
    use std::time::Duration;
    use std::time::Instant;

    use kotodama_extension::mime;
    use kotodama_extension::wayland::DataControl;
    use kotodama_extension::wayland::DataControlHandler;
    use kotodama_extension::wayland::Display;
    use kotodama_extension::wayland::PrimaryOffer;
    use kotodama_protocol::Clipboard;
    use rustix::event::PollFd;
    use rustix::event::PollFlags;
    use rustix::event::Timespec;
    use rustix::io::Errno;
    use rustix::pipe::PipeFlags;
    use wayland_client::Connection;
    use wayland_client::Dispatch;
    use wayland_client::EventQueue;
    use wayland_client::QueueHandle;
    use wayland_client::delegate_noop;
    use wayland_client::globals::GlobalListContents;
    use wayland_client::globals::registry_queue_init;
    use wayland_client::protocol::wl_keyboard::KeyState;
    use wayland_client::protocol::wl_registry;
    use wayland_client::protocol::wl_seat;
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;

    use super::CONTROL;
    use super::Keymap;
    use super::Output;
    use super::SHIFT;
    use super::settle_left;
    use crate::daemon::Event;
    use crate::engine::DesktopSettings;
    use crate::engine::Paste;
    use crate::host::spawn;
    use crate::selected_text::Changes;
    use crate::selected_text::MAX_BYTES;
    use crate::selected_text::Text;
    use crate::selected_text::WAIT;

    /// What the Daemon asks of the thread.
    pub enum Request {
        /// Do this, asked at that moment, once the menu had closed, and how.
        Output(Output, Instant, DesktopSettings),
        /// Note the primary selection's changes there until told otherwise, or stop.
        Watch(Option<Arc<Changes>>),
        /// Read the primary selection held for the read `id`, until
        /// `deadline`.
        Read { id: u64, deadline: Instant },
    }

    /// The handle the Daemon holds: requests go down a channel, and a byte
    /// down a pipe wakes the thread, which also waits on the Wayland socket.
    /// Dropping it closes the pipe, which ends the thread, and with it the
    /// thread that waits for the compositor.
    #[derive(Debug)]
    pub struct Worker {
        requests: Sender<Request>,
        wake: OwnedFd,
    }

    impl Worker {
        pub fn start(display: Display, events: Sender<Event>) -> Result<Self, String> {
            let (wake_rx, wake) = rustix::pipe::pipe_with(PipeFlags::CLOEXEC).map_err(|err| err.to_string())?;
            let (requests, inbox) = mpsc::channel();
            spawn("desktop".into(), move || {
                Thread {
                    display,
                    events,
                    client: None,
                    watching: None,
                    waiting: None,
                    unusable: 0,
                }
                .run(&inbox, &wake_rx);
            });
            Ok(Worker { requests, wake })
        }

        /// False once the thread has stopped.
        pub fn send(&self, request: Request) -> bool {
            self.requests.send(request).is_ok() && rustix::io::write(&self.wake, &[1]).is_ok()
        }
    }

    /// A thread of its own that waits for the compositor and connects to
    /// it, while the primary selection is watched with no connection. The
    /// client is set up on the desktop thread, so a change is never noted
    /// before the desktop thread can read it. Dropping it gives it up: the
    /// thread ends at once, and hands back no connection.
    struct Waiting {
        /// Closes, so polls readable, once the waiting thread has ended,
        /// connected or not.
        ended: OwnedFd,
        /// The connection it made, once it has.
        conn: Receiver<Connection>,
        /// Closed as it is dropped, which wakes the thread wherever it waits.
        _stop: OwnedFd,
    }

    /// The least a wait waits after a connection that couldn't be used,
    /// doubled for each one after it: a compositor that takes connections
    /// but has no seat may still be starting.
    const RETRY_MIN: Duration = Duration::from_millis(100);
    /// The most a wait waits after connections that couldn't be used: such
    /// a compositor is tried twice a minute, which costs nothing.
    const RETRY_MAX: Duration = Duration::from_secs(30);

    /// How long a wait for the compositor waits before it starts, after
    /// `unusable` connections in a row that couldn't be used.
    pub(super) fn retry_after(unusable: u32) -> Duration {
        if unusable == 0 {
            return Duration::ZERO;
        }
        RETRY_MIN.saturating_mul(1 << (unusable - 1).min(16)).min(RETRY_MAX)
    }

    /// The thread's own state.
    struct Thread {
        display: Display,
        events: Sender<Event>,
        client: Option<Client>,
        /// Where the primary selection's changes are noted, while they are.
        watching: Option<Arc<Changes>>,
        /// The wait for the compositor, while there is one.
        waiting: Option<Waiting>,
        /// Connections in a row from a wait that couldn't be used.
        unusable: u32,
    }

    impl Thread {
        fn run(&mut self, inbox: &Receiver<Request>, wake: &OwnedFd) {
            loop {
                self.wait_for_compositor();
                // Wait for a request, for the compositor while we hold the
                // clipboard or follow the primary selection, or for the wait
                // for the compositor to end.
                let guard = self.client.as_mut().and_then(|client| {
                    let _ = client.queue.dispatch_pending(&mut client.state);
                    let _ = client.queue.flush();
                    client.queue.prepare_read()
                });
                let (woken, waited, readable) = {
                    let mut fds = vec![PollFd::new(wake, PollFlags::IN)];
                    let waited = self.waiting.as_ref().map(|waiting| {
                        fds.push(PollFd::new(&waiting.ended, PollFlags::IN));
                        fds.len() - 1
                    });
                    let readable = guard.as_ref().map(|guard| {
                        fds.push(PollFd::from_borrowed_fd(guard.connection_fd(), PollFlags::IN));
                        fds.len() - 1
                    });
                    if rustix::event::poll(&mut fds, None).is_err() {
                        continue;
                    }
                    let ready = |at: Option<usize>| at.is_some_and(|at| !fds[at].revents().is_empty());
                    (ready(Some(0)), ready(waited), ready(readable))
                };
                if let Some(guard) = guard {
                    if readable {
                        if guard.read().is_err() {
                            log::warn!("lost the Wayland connection");
                            self.client = None;
                        }
                    } else {
                        drop(guard);
                    }
                }
                if waited {
                    self.take_waited();
                    self.waiting = None;
                }
                if woken {
                    let mut buf = [0; 64];
                    if matches!(rustix::io::read(wake, &mut buf), Ok(0)) {
                        return;
                    }
                    for request in inbox.try_iter() {
                        self.handle(request);
                    }
                }
            }
        }

        /// While the primary selection is watched with no connection, has a
        /// thread wait for the compositor, which costs nothing until it is
        /// there. After a connection that couldn't be used, the next wait
        /// starts only after a backoff, [`retry_after`].
        fn wait_for_compositor(&mut self) {
            if self.watching.is_none() || self.client.is_some() || self.waiting.is_some() {
                return;
            }
            let pipes = rustix::pipe::pipe_with(PipeFlags::CLOEXEC)
                .and_then(|ended| Ok((ended, rustix::pipe::pipe_with(PipeFlags::CLOEXEC)?)));
            let ((ended, end), (stopped, stop)) = match pipes {
                Ok(pipes) => pipes,
                Err(err) => {
                    log::error!("can't wait for the compositor: {err}");
                    return;
                }
            };
            let (connected, conn) = mpsc::sync_channel(1);
            let display = self.display.clone();
            let delay = retry_after(self.unusable);
            spawn("wayland-wait".into(), move || {
                // Closed as the thread ends, which tells the desktop thread.
                let _end = end;
                if stopped_within(&stopped, delay) {
                    return;
                }
                let conn = display.wait_until(stopped.as_fd(), Ok, |err| {
                    log::info!("waiting for the compositor: {err}");
                });
                if let Some(conn) = conn {
                    let _ = connected.send(conn);
                }
            });
            self.waiting = Some(Waiting {
                ended,
                conn,
                _stop: stop,
            });
        }

        /// Sets up the client on the connection the wait for the compositor
        /// made, if it has made one, unless a request connected first. A
        /// connection that can't be used is logged the first time only.
        fn take_waited(&mut self) {
            let Some(waiting) = &self.waiting else {
                return;
            };
            let Ok(conn) = waiting.conn.try_recv() else {
                return;
            };
            self.waiting = None;
            if self.client.is_some() || self.watching.is_none() {
                return;
            }
            match Client::new(&conn, self.watching.clone()) {
                Ok(client) => self.set_up(client),
                Err(err) => {
                    if self.unusable == 0 {
                        log::error!("can't follow the primary selection: {err}");
                    }
                    self.unusable = self.unusable.saturating_add(1);
                }
            }
        }

        /// Takes `client` as the connection, however it was made: a wait under
        /// way is given up, and the next one, once the client is lost, starts
        /// at once.
        fn set_up(&mut self, client: Client) {
            self.client = Some(client);
            self.waiting = None;
            self.unusable = 0;
        }

        fn handle(&mut self, request: Request) {
            match request {
                Request::Output(output, requested, settings) => {
                    self.take_waited();
                    if self.client.is_none() {
                        let client = (self.display.connect())
                            .and_then(|conn| Client::new(&conn, self.watching.clone()))
                            .map_err(|err| log::error!("can't type or paste: {err}"));
                        if let Ok(client) = client {
                            self.set_up(client);
                        }
                    }
                    if let Some(client) = &mut self.client
                        && let Err(err) = client.output(output, requested, settings)
                    {
                        log::error!("can't type or paste: {err}");
                        if let Failed::Lost(_) = err {
                            self.client = None;
                        }
                    }
                }
                Request::Watch(changes) => {
                    // While nothing is watched, nothing waits to connect.
                    if changes.is_none() {
                        self.waiting = None;
                    }
                    self.watching.clone_from(&changes);
                    if let Some(client) = &mut self.client {
                        client.state.primary.watch(changes);
                    }
                }
                Request::Read { id, deadline } => {
                    self.take_waited();
                    let (text, too_slow) = self
                        .client
                        .as_mut()
                        .map_or((None, false), |client| client.read(deadline));
                    let _ = self.events.send(Event::SelectedText { id, text, too_slow });
                }
            }
        }
    }

    /// Waits `delay`, or less if `stop` fires first: whether it did. A poll
    /// that fails sleeps out the delay, so the wait it holds back still
    /// starts after it.
    fn stopped_within(stop: &OwnedFd, delay: Duration) -> bool {
        let until = Instant::now() + delay;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let Ok(timeout) = Timespec::try_from(left) else {
                thread::sleep(left);
                return false;
            };
            let mut fds = [PollFd::new(stop, PollFlags::IN)];
            match rustix::event::poll(&mut fds, Some(&timeout)) {
                Ok(0) => return false,
                Ok(_) => return true,
                Err(Errno::INTR) => {}
                Err(_) => {
                    thread::sleep(left);
                    return false;
                }
            }
        }
    }

    struct Client {
        queue: EventQueue<State>,
        state: State,
        qh: QueueHandle<State>,
        keyboard: Result<ZwpVirtualKeyboardV1, String>,
        data: Result<DataControl, String>,
        start: Instant,
    }

    /// What the event queue keeps: the primary selection as it is followed.
    /// What we put on the clipboard lives with its source
    /// (`kotodama_extension::wayland::SourceData`).
    struct State {
        primary: Primary,
    }

    impl Client {
        fn new(conn: &Connection, watching: Option<Arc<Changes>>) -> Result<Self, String> {
            let (globals, mut queue) = registry_queue_init::<State>(conn).map_err(|err| err.to_string())?;
            let qh = queue.handle();
            let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).map_err(|err| format!("no seat: {err}"))?;
            // Copying and the primary selection need no keyboard, and typing
            // no clipboard, so each works without the other.
            let keyboard = globals
                .bind::<ZwpVirtualKeyboardManagerV1, _, _>(&qh, 1..=1, ())
                .map(|manager| manager.create_virtual_keyboard(&seat, &qh, ()))
                .map_err(|err| format!("the compositor has no virtual keyboards: {err}"));
            let data = DataControl::bind(&globals, &seat, &qh);
            let mut state = State {
                primary: Primary {
                    changes: watching,
                    bound: false,
                    held: None,
                },
            };
            queue.roundtrip(&mut state).map_err(|err| err.to_string())?;
            // What stood at the bind is held (`Primary::announced`). The
            // line tells when following starts, and nothing of the text. A
            // connection that can't follow the primary selection holds
            // nothing, so a change noted before it is let go, or every open
            // would ask for it.
            let follows = data.as_ref().is_ok_and(DataControl::follows_primary);
            if !follows {
                state.primary.forget();
            }
            if state.primary.changes.is_some()
                && let Ok(data) = &data
                && follows
            {
                log::debug!("following the primary selection through {}", data.protocol());
            }
            Ok(Client {
                queue,
                state,
                qh,
                keyboard,
                data,
                start: Instant::now(),
            })
        }

        /// Does what was asked at `requested`, once the menu had closed.
        fn output(&mut self, output: Output, requested: Instant, settings: DesktopSettings) -> Result<(), Failed> {
            let wait = Wait {
                requested,
                settle: settings.settle,
            };
            match (output, settings.paste) {
                (Output::Type(text), _) | (Output::Paste(Clipboard::Text(text)), Paste::Type) => {
                    self.type_text(&text, wait)
                }
                (Output::Paste(clipboard), paste) => self.paste(clipboard, paste, wait),
                (Output::Copy(clipboard), _) => self.copy(clipboard),
            }
        }

        fn keyboard(&self) -> Result<&ZwpVirtualKeyboardV1, Failed> {
            self.keyboard.as_ref().map_err(|err| Failed::Refused(err.clone()))
        }

        fn type_text(&mut self, text: &str, wait: Wait) -> Result<(), Failed> {
            let keymap = Keymap::new(text);
            self.upload(&keymap)?;
            wait.settle();
            for c in text.chars() {
                if let Some(code) = keymap.code(c) {
                    self.tap(code)?;
                }
            }
            self.roundtrip()
        }

        fn paste(&mut self, clipboard: Clipboard, paste: Paste, wait: Wait) -> Result<(), Failed> {
            // A paste that can't send its keys leaves the clipboard as it was.
            self.keyboard()?;
            self.copy(clipboard)?;
            let keymap = Keymap::new("v");
            self.upload(&keymap)?;
            wait.settle();
            let modifiers = match paste {
                Paste::CtrlShiftV => CONTROL | SHIFT,
                Paste::CtrlV | Paste::Type => CONTROL,
            };
            let keyboard = self.keyboard()?;
            keyboard.modifiers(modifiers, 0, 0, 0);
            self.tap(keymap.code('v').unwrap_or(1))?;
            self.keyboard()?.modifiers(0, 0, 0, 0);
            self.roundtrip()
        }

        /// Puts `clipboard` on the clipboard, and serves it until something
        /// else takes it.
        fn copy(&mut self, clipboard: Clipboard) -> Result<(), Failed> {
            let data_control = (self.data.as_ref()).map_err(|err| Failed::Refused(format!("can't copy: {err}")))?;
            let (mimes, data) = match clipboard {
                Clipboard::Text(text) => (
                    vec![
                        "text/plain;charset=utf-8".to_owned(),
                        "text/plain".into(),
                        "UTF8_STRING".into(),
                        "STRING".into(),
                        "TEXT".into(),
                    ],
                    text.into_bytes(),
                ),
                Clipboard::Image { mime, data } => (vec![mime], data.0),
            };
            data_control.set_selection(mimes, data, &self.qh);
            let protocol = data_control.protocol();
            self.roundtrip()?;
            log::debug!("copied to the clipboard through {protocol}");
            Ok(())
        }

        fn upload(&mut self, keymap: &Keymap) -> Result<(), Failed> {
            let keyboard = self.keyboard()?;
            let mut xkb = keymap.to_xkb().into_bytes();
            xkb.push(0);
            let fd = rustix::fs::memfd_create("kotodama-keymap", rustix::fs::MemfdFlags::CLOEXEC)
                .map_err(|err| Failed::Refused(format!("no file for the keymap: {err}")))?;
            let mut file = File::from(fd);
            (file.write_all(&xkb)).map_err(|err| Failed::Refused(format!("couldn't write the keymap: {err}")))?;
            // 1 is WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1.
            keyboard.keymap(1, file.as_fd(), xkb.len() as u32);
            // Let the compositor take the keymap before keys arrive with it.
            self.roundtrip()
        }

        fn tap(&self, code: u32) -> Result<(), Failed> {
            let time = self.start.elapsed().as_millis() as u32;
            let keyboard = self.keyboard()?;
            keyboard.key(time, code, KeyState::Pressed.into());
            keyboard.key(time, code, KeyState::Released.into());
            Ok(())
        }

        fn roundtrip(&mut self) -> Result<(), Failed> {
            self.queue
                .roundtrip(&mut self.state)
                .map(drop)
                .map_err(|err| Failed::Lost(err.to_string()))
        }

        /// The text of the primary selection held, read until `deadline`,
        /// and whether the source took the read and ran out of time, having
        /// had at least half an open's wait for it. No text
        /// when nothing is held, when the deadline passed before the read
        /// could start, or when the offer holds no Selected text, in which
        /// case it is let go ([`Primary::forget`]).
        fn read(&mut self, deadline: Instant) -> (Option<Text>, bool) {
            let Some((offer, mime)) = self.state.primary.held.as_ref() else {
                // A change noted with nothing held is never read: let it go,
                // so the next open doesn't ask.
                self.state.primary.forget();
                return (None, false);
            };
            // A source is slow only if it had a fair share of the wait: one
            // asked late, as after this thread typed or pasted for an Action,
            // would lose its highlight for the thread's own delay.
            let given = deadline.saturating_duration_since(Instant::now());
            if given.is_zero() {
                return (None, false);
            }
            let (pipe, write) = match rustix::pipe::pipe_with(PipeFlags::CLOEXEC) {
                Ok(pipe) => pipe,
                Err(err) => {
                    log::warn!("no pipe to read the primary selection through: {err}");
                    return (None, false);
                }
            };
            offer.receive((*mime).to_owned(), &write);
            // The request carries its own copy of the write end; ours must
            // close, or the read never ends.
            drop(write);
            if self.queue.flush().is_err() {
                return (None, false);
            }
            let text = match read_until(pipe, deadline) {
                Ok(bytes) => Text::read(bytes),
                Err(err) => {
                    log::debug!("no Selected text: {err}");
                    match err {
                        Unread::TooSlow => return (None, given >= WAIT / 2),
                        // A failed poll or read says nothing of the offer.
                        Unread::Io(_) => return (None, false),
                        Unread::TooBig => None,
                    }
                }
            };
            if text.is_none() {
                self.state.primary.forget();
            }
            (text, false)
        }
    }

    /// Why an output didn't go out.
    #[derive(Debug, thiserror::Error)]
    enum Failed {
        /// The compositor can't do it, or something on this side failed: the
        /// connection stands, with the clipboard it serves and the primary
        /// selection it holds.
        #[error("{0}")]
        Refused(String),
        /// The connection is gone; the next request connects again.
        #[error("{0}")]
        Lost(String),
    }

    /// The primary selection as the thread follows it: the newest offer that
    /// may be text, held unread, and the time of each change, noted.
    struct Primary {
        /// Where changes are noted, while the Daemon watches them.
        changes: Option<Arc<Changes>>,
        /// The compositor announced what stood when data-control was bound.
        bound: bool,
        /// The newest offer with text, and the type to read it as.
        held: Option<(PrimaryOffer, &'static str)>,
    }

    impl Primary {
        /// The primary selection changed to `offer`, offered as `mimes`, or
        /// was cleared, at `now`. The first announcement on a connection is
        /// of what stands at the bind: after the compositor came back, a
        /// selection still standing keeps the time noted before the
        /// connection was lost, as the same highlight most likely stands;
        /// with nothing noted before, it is noted at the bind, its age
        /// unknown ([`Changes::note_standing`]).
        fn announced(&mut self, offer: Option<PrimaryOffer>, mimes: &[String], now: Instant) {
            self.held = None;
            let standing = !std::mem::replace(&mut self.bound, true);
            let Some(changes) = &self.changes else {
                return;
            };
            let text = mime::text(mimes.iter().map(String::as_str));
            match (offer, text) {
                (Some(offer), Some(mime)) => {
                    self.held = Some((offer, mime));
                    if !standing {
                        changes.note(now);
                    } else if changes.last().is_none() {
                        changes.note_standing(now);
                    }
                }
                _ => changes.forget(),
            }
        }

        /// The offer held was read in full, or past [`MAX_BYTES`], and holds
        /// no Selected text, or nothing is held to read. An offer's data
        /// never changes, so it is let go and its change forgotten: later
        /// opens read nothing until the next change. Changes are noted on
        /// this thread too, so the change forgotten is the offer's own.
        fn forget(&mut self) {
            self.held = None;
            if let Some(changes) = &self.changes {
                changes.forget();
            }
        }

        /// Notes changes in `changes` until told otherwise, or stops; either way
        /// nothing held is kept.
        fn watch(&mut self, changes: Option<Arc<Changes>>) {
            self.held = None;
            if let Some(old) = &self.changes {
                old.forget();
            }
            self.changes = changes;
        }
    }

    impl DataControlHandler for State {
        fn primary_selected(&mut self, offer: Option<PrimaryOffer>, mimes: Vec<String>) {
            self.primary.announced(offer, &mimes, Instant::now());
        }
    }

    /// Why a read of the primary selection gave no text.
    #[derive(Debug, thiserror::Error)]
    enum Unread {
        #[error("the source took too long")]
        TooSlow,
        #[error("over {MAX_BYTES} bytes")]
        TooBig,
        /// Polling or reading the pipe failed; its error is the message as it is.
        #[error(transparent)]
        Io(io::Error),
    }

    /// What the source writes into `pipe` until it closes it, up to
    /// [`MAX_BYTES`], by `deadline`.
    fn read_until(pipe: OwnedFd, deadline: Instant) -> Result<Vec<u8>, Unread> {
        let mut file = File::from(pipe);
        let mut data = Vec::new();
        let mut buf = [0; 8 * 1024];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Unread::TooSlow);
            }
            let timeout = Timespec::try_from(left).map_err(|err| Unread::Io(io::Error::other(err)))?;
            let mut fds = [PollFd::new(&file, PollFlags::IN)];
            match rustix::event::poll(&mut fds, Some(&timeout)) {
                Ok(0) => return Err(Unread::TooSlow),
                Ok(_) => {}
                Err(Errno::INTR) => continue,
                Err(errno) => return Err(Unread::Io(io::Error::from(errno))),
            }
            match file.read(&mut buf) {
                Ok(0) => return Ok(data),
                Ok(n) if data.len() + n > MAX_BYTES => return Err(Unread::TooBig),
                Ok(n) => data.extend_from_slice(&buf[..n]),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(Unread::Io(err)),
            }
        }
    }

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    /// When the Daemon asked, and how long keys wait after that.
    #[derive(Clone, Copy)]
    struct Wait {
        requested: Instant,
        settle: Duration,
    }

    impl Wait {
        /// Waits out what is left of it.
        fn settle(self) {
            thread::sleep(settle_left(self.requested, self.settle, Instant::now()));
        }
    }

    delegate_noop!(State: ignore wl_seat::WlSeat);
    delegate_noop!(State: ZwpVirtualKeyboardManagerV1);
    delegate_noop!(State: ZwpVirtualKeyboardV1);
    kotodama_extension::delegate_data_control!(State);
}

#[cfg(test)]
mod tests;
