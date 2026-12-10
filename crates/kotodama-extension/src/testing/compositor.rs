//! A Wayland compositor faked in the test's process (feature
//! `wayland-testing`): a seat and ext-data-control, enough for a client to
//! watch and read the clipboard and the primary selection without the
//! desktop's compositor. The test sets what each holds, and reads back what
//! clients did: their connections, the offers, and the selections they set.
//!
//! # Owns
//!
//! - [`Compositor`]: the faked compositor on a thread of its own, and what it records.
//!
//! # Not here
//!
//! - The client side: [`crate::wayland`].

use std::os::fd::AsFd;
use std::os::fd::AsRawFd;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;
use std::time::Instant;

use wayland_protocols::ext::data_control::v1::server::ext_data_control_device_v1;
use wayland_protocols::ext::data_control::v1::server::ext_data_control_device_v1::ExtDataControlDeviceV1;
use wayland_protocols::ext::data_control::v1::server::ext_data_control_manager_v1;
use wayland_protocols::ext::data_control::v1::server::ext_data_control_manager_v1::ExtDataControlManagerV1;
use wayland_protocols::ext::data_control::v1::server::ext_data_control_offer_v1;
use wayland_protocols::ext::data_control::v1::server::ext_data_control_offer_v1::ExtDataControlOfferV1;
use wayland_protocols::ext::data_control::v1::server::ext_data_control_source_v1::ExtDataControlSourceV1;
use wayland_server::Client;
use wayland_server::DataInit;
use wayland_server::Dispatch;
use wayland_server::DisplayHandle;
use wayland_server::GlobalDispatch;
use wayland_server::ListeningSocket;
use wayland_server::New;
use wayland_server::Resource;
use wayland_server::backend::ClientData;
use wayland_server::backend::ClientId;
use wayland_server::backend::DisconnectReason;
use wayland_server::protocol::wl_seat::WlSeat;

use crate::wayland::Display;

/// How long a test waits for what it expects of a client before it fails.
const PATIENCE: Duration = Duration::from_secs(5);

/// What an offer serves to a client that reads it.
#[derive(Clone, Debug)]
pub struct Source {
    /// Each MIME type the offer announces.
    pub mimes: Vec<String>,
    /// What a read gets, whatever the type.
    pub data: Vec<u8>,
    /// How long the source waits after a read is asked for before it writes.
    pub delay: Duration,
}

impl Source {
    /// `data`, offered as each of `mimes` and written as soon as it is asked
    /// for.
    #[must_use]
    pub fn new(mimes: &[&str], data: impl Into<Vec<u8>>) -> Self {
        Source {
            mimes: mimes.iter().map(|&mime| mime.to_owned()).collect(),
            data: data.into(),
            delay: Duration::ZERO,
        }
    }

    /// The same, written only `delay` after it is asked for, as a busy
    /// source does.
    #[must_use]
    pub fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

/// What clients did, as the compositor saw it.
#[derive(Debug, Default)]
struct Seen {
    /// Connections taken, ever.
    clients: usize,
    /// Connections that ended, ever.
    gone: usize,
    /// Data devices bound, ever.
    devices: usize,
    /// The MIME type of each read asked for, in order.
    receives: Vec<String>,
    /// Offers a client destroyed.
    destroyed: usize,
    /// Times a client set the clipboard.
    selections: usize,
}

/// [`Seen`], and a way to wait for a change to it.
#[derive(Debug, Default)]
struct Log {
    seen: Mutex<Seen>,
    changed: Condvar,
}

impl Log {
    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, change: impl FnOnce(&mut Seen)) {
        change(&mut self.seen());
        self.changed.notify_all();
    }

    /// Waits until `done` holds of what was seen.
    ///
    /// # Panics
    ///
    /// When it doesn't within [`PATIENCE`], naming `what`.
    fn wait(&self, what: &str, done: impl Fn(&Seen) -> bool) {
        let until = Instant::now() + PATIENCE;
        let mut seen = self.seen();
        while !done(&seen) {
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "the faked compositor never saw {what}: {seen:?}");
            seen = self
                .changed
                .wait_timeout(seen, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// What the test asks of the compositor's thread.
enum Command {
    /// Sets the clipboard, or clears it, announcing it to every client.
    Selection(Option<Source>),
    /// The same for the primary selection.
    Primary(Option<Source>),
}

/// A compositor with a seat and ext-data-control, or ext-data-control alone,
/// listening on a socket of its own until it is dropped.
#[derive(Debug)]
pub struct Compositor {
    socket: PathBuf,
    commands: Option<Sender<(Command, Sender<()>)>>,
    log: Arc<Log>,
    thread: Option<JoinHandle<()>>,
}

impl Compositor {
    /// Listens on `socket`, a path in a directory the test made.
    ///
    /// # Panics
    ///
    /// When the socket or the display can't be made.
    #[must_use]
    pub fn start(socket: PathBuf) -> Self {
        Compositor::listen(socket, true, None)
    }

    /// Listens on `socket` with a seat and no data-control, so a client can
    /// neither copy nor follow the primary selection.
    ///
    /// # Panics
    ///
    /// When the socket or the display can't be made.
    #[must_use]
    pub fn start_without_data_control(socket: PathBuf) -> Self {
        Compositor::serve_with(socket, true, false, None)
    }

    /// Listens on `socket` with `primary` as the primary selection from the
    /// start, so a client that connects at once finds it standing.
    ///
    /// # Panics
    ///
    /// When the socket or the display can't be made.
    #[must_use]
    pub fn start_with_primary(socket: PathBuf, primary: Source) -> Self {
        Compositor::listen(socket, true, Some(primary))
    }

    /// Listens on `socket` with no seat, so a client that needs one can't
    /// use the connection it gets.
    ///
    /// # Panics
    ///
    /// When the socket or the display can't be made.
    #[must_use]
    pub fn start_without_seat(socket: PathBuf) -> Self {
        Compositor::listen(socket, false, None)
    }

    fn listen(socket: PathBuf, seat: bool, primary: Option<Source>) -> Self {
        Compositor::serve_with(socket, seat, true, primary)
    }

    fn serve_with(socket: PathBuf, seat: bool, data_control: bool, primary: Option<Source>) -> Self {
        let listener = ListeningSocket::bind_absolute(socket.clone()).expect("listen as the faked compositor");
        let display = wayland_server::Display::<State>::new().expect("make the faked compositor's display");
        let handle = display.handle();
        if seat {
            handle.create_global::<State, WlSeat, ()>(1, ());
        }
        if data_control {
            handle.create_global::<State, ExtDataControlManagerV1, ()>(1, ());
        }
        let log = Arc::new(Log::default());
        let state = State {
            devices: Vec::new(),
            selection: None,
            primary: primary.map(Arc::new),
            log: Arc::clone(&log),
        };
        let (commands, inbox) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("compositor".into())
            .spawn(move || serve(display, &listener, &inbox, state))
            .expect("start the faked compositor's thread");
        Compositor {
            socket,
            commands: Some(commands),
            log,
            thread: Some(thread),
        }
    }

    /// Where clients find it.
    #[must_use]
    pub fn display(&self) -> Display {
        Display::new(Some(self.socket.clone().into_os_string()), None)
    }

    /// Puts `source` on the clipboard, and returns once every client has
    /// been told.
    pub fn set_selection(&self, source: Source) {
        self.command(Command::Selection(Some(source)));
    }

    /// Makes `source` the primary selection, as highlighting text does, and
    /// returns once every client has been told.
    pub fn set_primary(&self, source: Source) {
        self.command(Command::Primary(Some(source)));
    }

    /// Clears the primary selection, and returns once every client has been
    /// told.
    pub fn clear_primary(&self) {
        self.command(Command::Primary(None));
    }

    /// Waits until `count` data devices have been bound, ever.
    ///
    /// # Panics
    ///
    /// When they aren't within a few seconds.
    pub fn wait_for_devices(&self, count: usize) {
        self.log
            .wait(&format!("{count} data devices"), |seen| seen.devices >= count);
    }

    /// Waits until clients have destroyed `count` offers in all.
    ///
    /// # Panics
    ///
    /// When they haven't within a few seconds.
    pub fn wait_for_destroyed(&self, count: usize) {
        self.log
            .wait(&format!("{count} offers destroyed"), |seen| seen.destroyed >= count);
    }

    /// Waits until `count` connections have ended, ever.
    ///
    /// # Panics
    ///
    /// When they haven't within a few seconds.
    pub fn wait_for_gone(&self, count: usize) {
        self.log
            .wait(&format!("{count} connections end"), |seen| seen.gone >= count);
    }

    /// How many offers clients have destroyed.
    #[must_use]
    pub fn destroyed(&self) -> usize {
        self.log.seen().destroyed
    }

    /// How many data devices have been bound, ever.
    #[must_use]
    pub fn devices(&self) -> usize {
        self.log.seen().devices
    }

    /// How many connections it has taken, ever.
    #[must_use]
    pub fn clients(&self) -> usize {
        self.log.seen().clients
    }

    /// How many times clients set the clipboard.
    #[must_use]
    pub fn selections(&self) -> usize {
        self.log.seen().selections
    }

    /// The MIME type of each read clients asked for, in order.
    #[must_use]
    pub fn receives(&self) -> Vec<String> {
        self.log.seen().receives.clone()
    }

    fn command(&self, command: Command) {
        let (done, told) = mpsc::channel();
        if let Some(commands) = &self.commands {
            commands
                .send((command, done))
                .expect("the faked compositor's thread is running");
        }
        told.recv_timeout(PATIENCE)
            .expect("the faked compositor answers each command");
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        self.commands = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Accepts clients, dispatches their requests and runs the test's commands,
/// until the [`Compositor`] is dropped.
fn serve(
    mut display: wayland_server::Display<State>,
    listener: &ListeningSocket,
    inbox: &Receiver<(Command, Sender<()>)>,
    mut state: State,
) {
    let handle = display.handle();
    loop {
        while let Ok(Some(stream)) = listener.accept() {
            if handle
                .clone()
                .insert_client(stream, Arc::new(Peer(Arc::clone(&state.log))))
                .is_ok()
            {
                state.log.note(|seen| seen.clients += 1);
            }
        }
        let _ = display.dispatch_clients(&mut state);
        loop {
            match inbox.try_recv() {
                Ok((command, done)) => {
                    state.run(command, &handle);
                    let _ = display.flush_clients();
                    let _ = done.send(());
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }
        let _ = display.flush_clients();
        let mut fds = [
            libc::pollfd {
                fd: listener.as_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: display.backend().poll_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // A command waits at most this long: it comes down a channel, which
        // nothing here can poll.
        // SAFETY: `fds` is an array of two initialised pollfds that outlives
        // the call, and its length is passed with it.
        unsafe { libc::poll(fds.as_mut_ptr(), 2, 2) };
    }
}

/// What the compositor's thread keeps.
struct State {
    devices: Vec<ExtDataControlDeviceV1>,
    selection: Option<Arc<Source>>,
    primary: Option<Arc<Source>>,
    log: Arc<Log>,
}

impl State {
    fn run(&mut self, command: Command, handle: &DisplayHandle) {
        self.devices.retain(Resource::is_alive);
        match command {
            Command::Selection(source) => {
                self.selection = source.map(Arc::new);
                for device in &self.devices {
                    announce_selection(device, self.selection.as_ref(), handle);
                }
            }
            Command::Primary(source) => {
                self.primary = source.map(Arc::new);
                for device in &self.devices {
                    announce_primary(device, self.primary.as_ref(), handle);
                }
            }
        }
    }
}

/// A new offer of `source` on `device`'s client, its MIME types announced.
fn offer(
    device: &ExtDataControlDeviceV1,
    source: &Arc<Source>,
    handle: &DisplayHandle,
) -> Option<ExtDataControlOfferV1> {
    let client = handle.get_client(device.id()).ok()?;
    let offer = client
        .create_resource::<ExtDataControlOfferV1, Arc<Source>, State>(handle, device.version(), Arc::clone(source))
        .ok()?;
    device.data_offer(&offer);
    for mime in &source.mimes {
        offer.offer(mime.clone());
    }
    Some(offer)
}

fn announce_selection(device: &ExtDataControlDeviceV1, source: Option<&Arc<Source>>, handle: &DisplayHandle) {
    let offer = source.and_then(|source| offer(device, source, handle));
    device.selection(offer.as_ref());
}

fn announce_primary(device: &ExtDataControlDeviceV1, source: Option<&Arc<Source>>, handle: &DisplayHandle) {
    let offer = source.and_then(|source| offer(device, source, handle));
    device.primary_selection(offer.as_ref());
}

/// Writes `source` into a read's pipe on a thread of its own, as a source
/// client does, after its delay.
fn write(source: &Arc<Source>, fd: OwnedFd) {
    let source = Arc::clone(source);
    thread::spawn(move || {
        thread::sleep(source.delay);
        let _ = std::io::Write::write_all(&mut std::fs::File::from(fd), &source.data);
    });
}

/// A client, whose end is noted in the log.
struct Peer(Arc<Log>);

impl ClientData for Peer {
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {
        self.0.note(|seen| seen.gone += 1);
    }
}

impl GlobalDispatch<WlSeat, ()> for State {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, seat: New<WlSeat>, (): &(), init: &mut DataInit<'_, Self>) {
        init.init(seat, ());
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlSeat,
        _: wayland_server::protocol::wl_seat::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<ExtDataControlManagerV1, ()> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        manager: New<ExtDataControlManagerV1>,
        (): &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(manager, ());
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for State {
    /// A new device is told what the clipboard and the primary selection
    /// hold at once, as a compositor tells every client that binds.
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtDataControlManagerV1,
        request: ext_data_control_manager_v1::Request,
        (): &(),
        handle: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_data_control_manager_v1::Request::GetDataDevice { id, .. } => {
                let device = init.init(id, ());
                announce_selection(&device, state.selection.as_ref(), handle);
                announce_primary(&device, state.primary.as_ref(), handle);
                state.devices.push(device);
                state.log.note(|seen| seen.devices += 1);
            }
            ext_data_control_manager_v1::Request::CreateDataSource { id } => {
                init.init(id, ());
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtDataControlDeviceV1,
        request: ext_data_control_device_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let ext_data_control_device_v1::Request::SetSelection { .. } = request {
            state.log.note(|seen| seen.selections += 1);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtDataControlSourceV1,
        _: wayland_protocols::ext::data_control::v1::server::ext_data_control_source_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlOfferV1, Arc<Source>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtDataControlOfferV1,
        request: ext_data_control_offer_v1::Request,
        source: &Arc<Source>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_data_control_offer_v1::Request::Receive { mime_type, fd } => {
                state.log.note(|seen| seen.receives.push(mime_type));
                write(source, fd);
            }
            ext_data_control_offer_v1::Request::Destroy => state.log.note(|seen| seen.destroyed += 1),
            _ => {}
        }
    }
}
