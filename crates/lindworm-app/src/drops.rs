//! Files that are dragged into the window on Linux with Wayland. The window library
//! only reports them on other systems.
//!
//! Whoever drags something offers it in several forms. Files come as a list of
//! addresses, which the other program writes into a pipe after they were dropped.

use std::ffi::OsString;
use std::io::{self, Read};
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use wayland_client::backend::Backend;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};
use winit::event_loop::OwnedDisplayHandle;
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

/// The form in which files are offered.
const FILES: &str = "text/uri-list";

/// Notices files that are dropped into the window of this program.
pub struct Drops {
    queue: EventQueue<State>,
    state: State,
    /// Keeps the connection open, which belongs to the window library.
    _display: OwnedDisplayHandle,
}

#[derive(Default)]
struct State {
    /// What was announced, but is not over the window.
    announced: Vec<Offer>,
    /// What is dragged over the window right now.
    dragged: Option<Offer>,
    dropped: Option<Dropped>,
}

/// Something that another program has to give.
struct Offer {
    offer: WlDataOffer,
    has_files: bool,
    /// Whether both programs agree on what happens to it.
    is_agreed: bool,
}

/// Files whose names are still being written.
struct Dropped {
    offer: Offer,
    names: Receiver<String>,
}

impl Drops {
    /// Returns nothing if the system has no Wayland, or if it cannot tell.
    pub fn watch(display: OwnedDisplayHandle) -> Option<Drops> {
        let RawDisplayHandle::Wayland(handle) = display.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: The window library made this connection, and `_display` keeps it
        // open for as long as the queue is used.
        let backend = unsafe { Backend::from_foreign_display(handle.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
        let handle = queue.handle();
        let manager: WlDataDeviceManager = globals.bind(&handle, 3..=3, ()).ok()?;
        let all = globals.contents().clone_list();
        for seat in all.iter().filter(|global| global.interface == WlSeat::interface().name) {
            let seat: WlSeat = globals.registry().bind(seat.name, 1, &handle, ());
            manager.get_data_device(&seat, &handle, ());
        }
        Some(Drops { queue, state: State::default(), _display: display })
    }

    /// The files that were dropped since the last call.
    pub fn take(&mut self) -> Vec<PathBuf> {
        // The window library reads the connection that both share, also for this
        // queue, so only what waits here is handled. It reports a broken connection.
        let _ = self.queue.dispatch_pending(&mut self.state);
        let files = self.state.take();
        let _ = self.queue.flush();
        files
    }
}

impl State {
    fn take(&mut self) -> Vec<PathBuf> {
        let Some(dropped) = &self.dropped else { return Vec::new() };
        let names = match dropped.names.try_recv() {
            Err(TryRecvError::Empty) => return Vec::new(),
            names => names.unwrap_or_default(),
        };
        if let Some(Dropped { offer, .. }) = self.dropped.take() {
            // Ending something that was not agreed on is an error that would close
            // the window.
            if offer.is_agreed {
                offer.offer.finish();
            }
            offer.offer.destroy();
        }
        files(&names)
    }

    fn find(&mut self, offer: &WlDataOffer) -> Option<&mut Offer> {
        let dropped = self.dropped.as_mut().map(|dropped| &mut dropped.offer);
        let mut all = self.announced.iter_mut().chain(&mut self.dragged).chain(dropped);
        all.find(|found| found.offer == *offer)
    }

    fn take_announced(&mut self, offer: &WlDataOffer) -> Option<Offer> {
        let place = self.announced.iter().position(|found| found.offer == *offer)?;
        Some(self.announced.remove(place))
    }

    fn forget_dragged(&mut self) {
        if let Some(offer) = self.dragged.take() {
            offer.offer.destroy();
        }
    }

    fn drop_files(&mut self, connection: &Connection) {
        let Some(offer) = self.dragged.take_if(|offer| offer.has_files) else { return };
        let names = match read(&offer.offer, connection) {
            Ok(names) => names,
            Err(error) => {
                eprintln!("Cannot read the dropped files: {error}");
                return offer.offer.destroy();
            }
        };
        // The names of an earlier one never came.
        if let Some(old) = self.dropped.replace(Dropped { offer, names }) {
            old.offer.offer.destroy();
        }
    }
}

/// Lets the other program write, and waits for it in a thread, because it can take
/// its time.
fn read(offer: &WlDataOffer, connection: &Connection) -> io::Result<Receiver<String>> {
    let (mut reader, writer) = io::pipe()?;
    offer.receive(FILES.to_owned(), writer.as_fd());
    connection.flush().map_err(io::Error::other)?;
    // Only the other program has it now, so the text ends when that is done.
    drop(writer);
    let (sender, names) = mpsc::channel();
    thread::spawn(move || {
        let mut text = Vec::new();
        match reader.read_to_end(&mut text) {
            // The window may be gone already.
            Ok(_) => drop(sender.send(String::from_utf8_lossy(&text).into_owned())),
            Err(error) => eprintln!("Cannot read the dropped files: {error}"),
        }
    });
    Ok(names)
}

/// Reads a list such as `file:///home/ada/a%20moth.png`, with one address per line.
fn files(list: &str) -> Vec<PathBuf> {
    let addresses = list.lines().filter_map(|line| line.trim().strip_prefix("file://"));
    // The name of this computer can come first.
    let paths = addresses.filter_map(|address| Some(&address[address.find('/')?..]));
    paths.map(|path| PathBuf::from(OsString::from_vec(decode(path)))).collect()
}

/// Replaces codes such as `%20`.
fn decode(path: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, after @ ..] = rest {
        let digits = after.first_chunk().filter(|_| *first == b'%');
        let code = digits.and_then(|digits: &[u8; 2]| {
            let digit = |digit: u8| char::from(digit).to_digit(16);
            Some(digit(digits[0])? * 16 + digit(digits[1])?)
        });
        bytes.push(code.map_or(*first, |code| code as u8));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    bytes
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut State,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        (): &(),
        connection: &Connection,
        _: &QueueHandle<State>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id: offer } => {
                state.announced.push(Offer { offer, has_files: false, is_agreed: false });
            }
            wl_data_device::Event::Enter { serial, id, .. } => {
                state.forget_dragged();
                state.dragged = id.and_then(|offer| state.take_announced(&offer));
                if let Some(Offer { offer, has_files: true, .. }) = &state.dragged {
                    offer.accept(serial, Some(FILES.to_owned()));
                    offer.set_actions(DndAction::Copy, DndAction::Copy);
                }
            }
            wl_data_device::Event::Drop => state.drop_files(connection),
            wl_data_device::Event::Leave => state.forget_dragged(),
            // Something was copied. The clipboard is read elsewhere.
            wl_data_device::Event::Selection { id: Some(offer) } => {
                state.take_announced(&offer);
                offer.destroy();
            }
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(
        state: &mut State,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let Some(found) = state.find(offer) else { return };
        match event {
            wl_data_offer::Event::Offer { mime_type } => found.has_files |= mime_type == FILES,
            wl_data_offer::Event::Action { dnd_action } => {
                found.is_agreed = dnd_action == WEnum::Value(DndAction::Copy);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut State,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

delegate_noop!(State: WlDataDeviceManager);
delegate_noop!(State: ignore WlSeat);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_paths() {
        let list = "# from a file manager\r\nfile:///home/ada/a%20moth.png\r\n\
                    file://computer/%C3%B6/100%25.png\r\nhttps://example.org/no.png\r\n\
                    file:///odd%2.png\r\nfile://\r\n";
        let expected = ["/home/ada/a moth.png", "/ö/100%.png", "/odd%2.png"];
        assert_eq!(files(list), expected.map(PathBuf::from));
        assert_eq!(files(""), Vec::<PathBuf>::new());
    }
}
