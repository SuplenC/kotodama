use std::io::Read;
use std::os::fd::OwnedFd;

use wayland_client::Connection;
use wayland_client::EventQueue;
use wayland_client::QueueHandle;
use wayland_client::delegate_noop;
use wayland_client::globals::GlobalListContents;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::wl_registry;
use wayland_client::protocol::wl_seat;

use super::DataControl;
use super::DataControlHandler;
use super::Offer;
use super::PrimaryOffer;
use crate::testing::compositor::Compositor;
use crate::testing::compositor::Source;

/// What a handler was told, and the primary-selection offer it keeps when
/// it asks for one.
#[derive(Default)]
struct Told {
    selections: Vec<Vec<String>>,
    primaries: Vec<Option<Vec<String>>>,
    kept: Option<PrimaryOffer>,
    keeps: bool,
}

/// A handler that leaves the primary selection to the default.
struct Clipboard(Told);

/// A handler that keeps each primary-selection offer, as the Daemon does.
struct Keeper(Told);

impl DataControlHandler for Clipboard {
    fn selected(&mut self, _: &Offer, mimes: Vec<String>) {
        self.0.selections.push(mimes);
    }
}

impl DataControlHandler for Keeper {
    fn selected(&mut self, _: &Offer, mimes: Vec<String>) {
        self.0.selections.push(mimes);
    }

    fn primary_selected(&mut self, offer: Option<PrimaryOffer>, mimes: Vec<String>) {
        self.0.primaries.push(offer.is_some().then_some(mimes));
        if self.0.keeps {
            self.0.kept = offer;
        }
    }
}

macro_rules! client_state {
    ($state:ty) => {
        impl wayland_client::Dispatch<wl_registry::WlRegistry, GlobalListContents> for $state {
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
        delegate_noop!($state: ignore wl_seat::WlSeat);
        crate::delegate_data_control!($state);
    };
}

client_state!(Clipboard);
client_state!(Keeper);

/// A client of `compositor` with data-control bound, and `state` as its
/// handler, once it has heard what stands.
fn bound<S>(compositor: &Compositor, mut state: S) -> (EventQueue<S>, S, DataControl)
where
    S: DataControlHandler
        + wayland_client::Dispatch<wl_registry::WlRegistry, GlobalListContents>
        + wayland_client::Dispatch<wl_seat::WlSeat, ()>
        + wayland_client::Dispatch<super::ExtDataControlManagerV1, ()>
        + wayland_client::Dispatch<super::ExtDataControlDeviceV1, ()>
        + wayland_client::Dispatch<super::ZwlrDataControlManagerV1, ()>
        + wayland_client::Dispatch<super::ZwlrDataControlDeviceV1, ()>,
{
    let conn = compositor.display().connect().unwrap();
    let (globals, mut queue) = registry_queue_init::<S>(&conn).unwrap();
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).unwrap();
    let control = DataControl::bind(&globals, &seat, &qh).unwrap();
    queue.roundtrip(&mut state).unwrap();
    (queue, state, control)
}

fn socket() -> (tempfile::TempDir, Compositor) {
    let dir = tempfile::tempdir().unwrap();
    let compositor = Compositor::start(dir.path().join("wayland-test"));
    (dir, compositor)
}

#[test]
fn a_handler_that_asks_for_nothing_has_every_primary_selection_destroyed_unread() {
    let (_dir, compositor) = socket();
    compositor.set_primary(Source::new(&["text/plain"], "standing"));
    let (mut queue, mut state, _control) = bound(&compositor, Clipboard(Told::default()));

    compositor.set_primary(Source::new(&["text/plain"], "highlighted"));
    queue.roundtrip(&mut state).unwrap();
    queue.roundtrip(&mut state).unwrap();

    assert_eq!(compositor.destroyed(), 2);
    assert_eq!(compositor.receives(), Vec::<String>::new());
    assert_eq!(state.0.selections, Vec::<Vec<String>>::new());
}

#[test]
fn the_clipboard_still_reaches_selected_beside_the_primary_selection() {
    let (_dir, compositor) = socket();
    let (mut queue, mut state, _control) = bound(&compositor, Clipboard(Told::default()));

    compositor.set_primary(Source::new(&["text/plain"], "highlighted"));
    compositor.set_selection(Source::new(&["text/plain", "UTF8_STRING"], "copied"));
    queue.roundtrip(&mut state).unwrap();
    queue.roundtrip(&mut state).unwrap();

    assert_eq!(
        state.0.selections,
        [vec!["text/plain".to_owned(), "UTF8_STRING".into()]]
    );
    // The clipboard's offer is destroyed once `selected` returns, as is the
    // primary selection's.
    assert_eq!(compositor.destroyed(), 2);
}

#[test]
fn a_handler_gets_each_primary_selection_with_its_mime_types_and_each_clearing() {
    let (_dir, compositor) = socket();
    let (mut queue, mut state, _control) = bound(&compositor, Keeper(Told::default()));

    compositor.set_primary(Source::new(&["text/plain;charset=utf-8", "TEXT"], "highlighted"));
    compositor.clear_primary();
    queue.roundtrip(&mut state).unwrap();

    assert_eq!(
        state.0.primaries,
        [
            None,
            Some(vec!["text/plain;charset=utf-8".to_owned(), "TEXT".into()]),
            None,
        ]
    );
}

#[test]
fn a_kept_primary_selection_offer_is_read_and_destroyed_only_once_it_is_dropped() {
    let (_dir, compositor) = socket();
    let told = Told {
        keeps: true,
        ..Told::default()
    };
    let (mut queue, mut state, _control) = bound(&compositor, Keeper(told));

    compositor.set_primary(Source::new(&["text/plain"], "highlighted"));
    queue.roundtrip(&mut state).unwrap();
    queue.roundtrip(&mut state).unwrap();
    assert_eq!(compositor.destroyed(), 0);

    let (mut read, write) = std::io::pipe().unwrap();
    state
        .0
        .kept
        .as_ref()
        .unwrap()
        .receive("text/plain".into(), &OwnedFd::from(write));
    queue.roundtrip(&mut state).unwrap();
    let mut text = String::new();
    read.read_to_string(&mut text).unwrap();
    assert_eq!(text, "highlighted");
    assert_eq!(compositor.receives(), ["text/plain"]);

    state.0.kept = None;
    queue.roundtrip(&mut state).unwrap();
    assert_eq!(compositor.destroyed(), 1);
}
