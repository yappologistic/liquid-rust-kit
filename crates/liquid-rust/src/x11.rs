//! What winit does not cover on X11: whether there is a compositor, and a margin around a
//! window that belongs to its shadow.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xinput::{ConnectionExt as _, DeviceClassData};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ClipOrdering, ConnectionExt as _, EventMask,
    PropMode, Rectangle,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _GTK_EDGE_CONSTRAINTS,
        _GTK_FRAME_EXTENTS,
        _GTK_SHOW_WINDOW_MENU,
        _NET_CURRENT_DESKTOP,
        _NET_SUPPORTED,
        _NET_SUPPORTING_WM_CHECK,
        _NET_WM_DESKTOP,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_STATE_MAXIMIZED_VERT,
        // Only trackpads have these.
        libinput_tapping: b"libinput Tapping Enabled",
        synaptics_off: b"Synaptics Off",
    }
}

use crate::wheel::End;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// What the user scrolls with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Scroller {
    Wheel,
    /// A wheel whose driver only knows buttons.
    Buttons,
    Trackpad(End),
}

/// A connection of its own next to that of winit.
pub(crate) struct X11 {
    conn: Arc<RustConnection>,
    root: u32,
    /// The compositor owns this selection.
    compositor: Atom,
    atoms: Atoms,
    /// What was used last, and when that was asked for.
    scroller: Option<(Scroller, f64)>,
    /// Whether there is news that [`X11::catch_up`] has not acknowledged.
    news: Arc<AtomicBool>,
}

impl X11 {
    /// Calls `tell` from another thread whenever one of the answers below may have changed,
    /// until it returns false. After that it waits for [`X11::catch_up`].
    pub fn open(tell: impl Fn() -> bool + Send + 'static) -> Option<X11> {
        let open = || -> Result<X11> {
            let (conn, screen) = x11rb::connect(None)?;
            let root = conn.setup().roots[screen].root;
            let atoms = Atoms::new(&conn)?.reply()?;
            let compositor = conn.intern_atom(false, format!("_NET_WM_CM_S{screen}").as_bytes())?.reply()?.atom;
            conn.shape_query_version()?.reply()?;
            conn.xfixes_query_version(2, 0)?.reply()?;
            use SelectionEventMask as M;
            let any = M::SET_SELECTION_OWNER | M::SELECTION_WINDOW_DESTROY | M::SELECTION_CLIENT_CLOSE;
            conn.xfixes_select_selection_input(root, compositor, any)?;
            let conn = Arc::new(conn);
            let news = Arc::new(AtomicBool::new(false));
            let x = X11 { conn: conn.clone(), root, compositor, atoms, scroller: None, news: news.clone() };
            x.listen(root)?;
            let of_interest = [
                atoms._GTK_EDGE_CONSTRAINTS,
                atoms._NET_CURRENT_DESKTOP,
                atoms._NET_SUPPORTED,
                atoms._NET_SUPPORTING_WM_CHECK,
                atoms._NET_WM_DESKTOP,
                atoms._NET_WM_STATE,
            ];
            std::thread::Builder::new().name("window manager".into()).spawn(move || {
                while let Ok(e) = conn.wait_for_event() {
                    let matters = match e {
                        Event::PropertyNotify(e) => of_interest.contains(&e.atom),
                        Event::XfixesSelectionNotify(_) => true,
                        _ => false,
                    };
                    // A window manager changes many things at once.
                    if matters && !news.swap(true, Ordering::Relaxed) && !tell() {
                        break;
                    }
                }
            })?;
            Ok(x)
        };
        open().inspect_err(|e| log::warn!("windows get no shadow: {e}")).ok()
    }

    /// Whoever was told about news is about to look.
    pub fn catch_up(&self) {
        self.news.store(false, Ordering::Relaxed);
    }
    fn listen(&self, window: u32) -> Result<()> {
        let mask = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        self.conn.change_window_attributes(window, &mask)?;
        self.conn.flush()?;
        Ok(())
    }
    fn atoms_in(&self, window: u32, property: Atom) -> Vec<Atom> {
        let read = || -> Result<Vec<u32>> {
            let r = self.conn.get_property(false, window, property, AtomEnum::ANY, 0, 4096)?.reply()?;
            Ok(r.value32().map(|v| v.collect()).unwrap_or_default())
        };
        read().unwrap_or_default()
    }

    /// What the user scrolls with at the moment. `winit` does not say.
    pub fn scroller(&mut self, now: f64) -> Scroller {
        // Hardly anyone goes from the trackpad to the mouse within that time.
        if let Some((s, at)) = self.scroller
            && now - at < 0.3
        {
            return s;
        }
        let s = self.ask_for_scroller().unwrap_or(Scroller::Wheel);
        self.scroller = Some((s, now));
        s
    }
    fn ask_for_scroller(&self) -> Result<Scroller> {
        // The pointer has the abilities of the device that moved it last.
        let pointer = self.conn.xinput_xi_get_client_pointer(x11rb::NONE)?.reply()?.deviceid;
        let info = self.conn.xinput_xi_query_device(pointer)?.reply()?;
        let mut classes = info.infos.iter().flat_map(|i| &i.classes);
        let Some(axis) = classes.find(|c| matches!(c.data, DeviceClassData::Scroll(_))) else {
            return Ok(Scroller::Buttons);
        };
        let has = |property: Atom| -> Result<bool> {
            let r = self.conn.xinput_xi_get_property(axis.sourceid, false, property, AtomEnum::ANY.into(), 0, 1)?;
            Ok(r.reply()?.num_items > 0)
        };
        // One of these says when the fingers leave, the other does not.
        Ok(match () {
            _ if has(self.atoms.libinput_tapping)? => Scroller::Trackpad(End::Told),
            _ if has(self.atoms.synaptics_off)? => Scroller::Trackpad(End::Silent),
            _ => Scroller::Wheel,
        })
    }

    /// Whether what is behind a window can show through.
    pub fn has_compositor(&self) -> bool {
        let owner = || -> Result<u32> { Ok(self.conn.get_selection_owner(self.compositor)?.reply()?.owner) };
        owner().is_ok_and(|o| o != x11rb::NONE)
    }
    /// Whether the window manager can be told that part of a window is only its shadow.
    pub fn knows_margins(&self) -> bool {
        self.atoms_in(self.root, self.atoms._NET_SUPPORTED).contains(&self.atoms._GTK_FRAME_EXTENTS)
    }
    /// Whether some edges of a window touch those of the screen or another window, without
    /// it being maximised.
    pub fn is_tiled(&self, w: &Window) -> bool {
        let Some(id) = id(w) else { return false };
        let a = &self.atoms;
        let state = self.atoms_in(id, a._NET_WM_STATE);
        let (h, v) = (a._NET_WM_STATE_MAXIMIZED_HORZ, a._NET_WM_STATE_MAXIMIZED_VERT);
        // Every other bit is for an edge that is tiled, the rest for ones that can be moved.
        let edges = self.atoms_in(id, a._GTK_EDGE_CONSTRAINTS).first().is_some_and(|bits| bits & 0b0101_0101 != 0);
        edges || state.contains(&h) != state.contains(&v)
    }
    /// Whether a window is minimised or on another desktop. The X server only tells about
    /// windows that are covered by others, and with a compositor not even that.
    pub fn is_away(&self, w: &Window) -> bool {
        let Some(id) = id(w) else { return false };
        let a = &self.atoms;
        let number = |window, property| self.atoms_in(window, property).first().copied();
        let own = number(id, a._NET_WM_DESKTOP).filter(|d| *d != u32::MAX);
        let elsewhere = own.zip(number(self.root, a._NET_CURRENT_DESKTOP)).is_some_and(|(own, now)| own != now);
        elsewhere || self.atoms_in(id, a._NET_WM_STATE).contains(&a._NET_WM_STATE_HIDDEN)
    }
    /// Asks the window manager for its menu at the pointer.
    pub fn show_window_menu(&self, w: &Window) {
        let Some(id) = id(w) else { return };
        let ask = || -> Result<()> {
            let at = self.conn.query_pointer(self.root)?.reply()?;
            // The first one is the pointer device: the one that is always there.
            let data = [2, at.root_x as u32, at.root_y as u32, 0, 0];
            let e = ClientMessageEvent::new(32, id, self.atoms._GTK_SHOW_WINDOW_MENU, data);
            let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
            self.conn.send_event(false, self.root, to, e)?;
            Ok(self.conn.flush()?)
        };
        if let Err(e) = ask() {
            log::warn!("no menu for the window: {e}");
        }
    }
    /// From now on, changes to this window count too.
    pub fn watch(&self, w: &Window) {
        if let Some(id) = id(w) {
            log(self.listen(id));
        }
    }
    /// Says how many pixels around the window are only its shadow. `None` if there is no
    /// room for one, and the whole window counts.
    pub fn set_margin(&self, w: &Window, margin: Option<u32>) {
        let Some(id) = id(w) else { return };
        let set = || -> Result<()> {
            let property = self.atoms._GTK_FRAME_EXTENTS;
            match margin {
                // Waits for the answer, so that it is known before the window is shown.
                Some(m) => self
                    .conn
                    .change_property32(PropMode::REPLACE, id, property, AtomEnum::CARDINAL, &[m; 4])?
                    .check()?,
                None => {
                    self.conn.delete_property(id, property)?.check()?;
                    self.conn.shape_mask(SO::SET, SK::INPUT, id, 0, 0, x11rb::NONE)?.check()?;
                }
            }
            Ok(())
        };
        log(set());
    }
    /// Lets clicks and touches through to what is behind, except for this part of the window.
    pub fn set_input_area(&self, w: &Window, [x, y, width, height]: [u32; 4]) {
        let Some(id) = id(w) else { return };
        let r = Rectangle { x: x as i16, y: y as i16, width: width as u16, height: height as u16 };
        let set = || -> Result<()> {
            self.conn.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, id, 0, 0, &[r])?;
            self.conn.flush()?;
            Ok(())
        };
        log(set());
    }
}

fn id(w: &Window) -> Option<u32> {
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}
fn log(r: Result<()>) {
    if let Err(e) = r {
        log::warn!("the X server refused a request: {e}");
    }
}
