//! The shadow of a window without decorations on Wayland.
//!
//! It is made of surfaces of its own that lie around the window, and the desktop does not count
//! them as part of it. They only change together with the next frame of the window, so the
//! two never come apart, not even while it is being resized.

use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, FromRawFd};

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_shm::{Format, WlShm};
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_subcompositor::WlSubcompositor;
use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use winit::window::Window;

/// How far the shadow reaches, in logical pixels.
const REACH: i32 = 40;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Shares the connection of winit, with a queue of events of its own.
pub(crate) struct Wayland {
    conn: Connection,
    queue: EventQueue<Nothing>,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    shm: WlShm,
    viewporter: WpViewporter,
    /// Last, because the connection has to outlive everything above.
    _display: OwnedDisplayHandle,
}

/// None of the events matters here, apart from the one below.
struct Nothing;
/// Every buffer is used once. It goes when the desktop has finished with it: Weston 13 does not
/// survive it when that happens before the window has shown the frame that it belongs to.
impl Dispatch<WlBuffer, ()> for Nothing {
    fn event(_: &mut Self, b: &WlBuffer, e: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            b.destroy();
        }
    }
}
impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Nothing: ignore WlCompositor);
delegate_noop!(Nothing: ignore WlSubcompositor);
delegate_noop!(Nothing: ignore WlSubsurface);
delegate_noop!(Nothing: ignore WlRegion);
delegate_noop!(Nothing: ignore WlSurface);
delegate_noop!(Nothing: ignore WlShm);
delegate_noop!(Nothing: ignore WlShmPool);
delegate_noop!(Nothing: ignore WpViewporter);
delegate_noop!(Nothing: ignore WpViewport);

impl Wayland {
    /// `None` on X11 and where the desktop cannot do this.
    pub fn open(el: &ActiveEventLoop) -> Option<Self> {
        let display = el.owned_display_handle();
        let RawDisplayHandle::Wayland(h) = display.display_handle().ok()?.as_raw() else { return None };
        // SAFETY: winit promises a valid display, and `_display` keeps it open for as long as
        // the connection made from it is used.
        let backend = unsafe { Backend::from_foreign_display(h.display.as_ptr().cast()) };
        let open = || -> Result<Self> {
            let conn = Connection::from_backend(backend);
            let (globals, queue) = registry_queue_init::<Nothing>(&conn)?;
            let q = queue.handle();
            Ok(Wayland {
                compositor: globals.bind(&q, 4..=4, ())?,
                subcompositor: globals.bind(&q, 1..=1, ())?,
                shm: globals.bind(&q, 1..=1, ())?,
                viewporter: globals.bind(&q, 1..=1, ())?,
                conn,
                queue,
                _display: display.clone(),
            })
        };
        open().inspect_err(|e| log::warn!("windows get no shadow: {e}")).ok()
    }

    /// Prepares a shadow for a window. It cannot be seen before [`Shadow::fit`].
    pub fn shadow(&self, w: &Window) -> Option<Shadow> {
        let RawWindowHandle::Wayland(h) = w.window_handle().ok()?.as_raw() else { return None };
        // SAFETY: winit promises a valid `wl_surface` for as long as the window exists.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), h.surface.as_ptr().cast()) }.ok()?;
        let window = WlSurface::from_id(&self.conn, id).ok()?;
        Some(Shadow { parts: std::array::from_fn(|_| Part::new(self, &window)), look: None, size: (0, 0) })
    }

    /// Hands square pictures over to the desktop, each as often as `places` asks for it. They
    /// are black, and as opaque as `alphas` say.
    fn buffers(&self, side: i32, alphas: &[Vec<u8>], places: &[Place]) -> Result<Vec<WlBuffer>> {
        // SAFETY: the name ends with a zero, and the result is a new file or an error.
        let mut file = unsafe {
            let fd = libc::memfd_create(c"shadow".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            File::from_raw_fd(fd)
        };
        let pixels: Vec<u8> =
            alphas.iter().flatten().flat_map(|a| u32::from(*a).rotate_right(8).to_ne_bytes()).collect();
        file.write_all(&pixels)?;
        let q = self.queue.handle();
        let pool = self.shm.create_pool(file.as_fd(), pixels.len() as i32, &q, ());
        let one = |i| pool.create_buffer(i * side * side * 4, side, side, side * 4, Format::Argb8888, &q, ());
        let buffers = places.iter().map(|p| one(p.corner)).collect();
        pool.destroy();
        Ok(buffers)
    }
}

/// One of the pieces that a shadow consists of: a corner, or an edge between two of them.
struct Part {
    surface: WlSurface,
    sub: WlSubsurface,
    viewport: WpViewport,
}
impl Part {
    fn new(w: &Wayland, window: &WlSurface) -> Self {
        let q = w.queue.handle();
        let surface = w.compositor.create_surface(&q, ());
        let sub = w.subcompositor.get_subsurface(&surface, window, &q, ());
        sub.place_below(window);
        // Clicks go to what is behind.
        let nothing = w.compositor.create_region(&q, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();
        let viewport = w.viewporter.get_viewport(&surface, &q, ());
        Part { surface, sub, viewport }
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        self.viewport.destroy();
        self.sub.destroy();
        self.surface.destroy();
    }
}

/// Where a part goes, and which corner it takes its looks from, in the order of
/// [`corners_of_shadow`].
struct Place {
    column: usize,
    row: usize,
    corner: i32,
}
const fn place(column: usize, row: usize, corner: i32) -> Place {
    Place { column, row, corner }
}
const PLACES: [Place; 8] = [
    place(0, 0, 0),
    place(1, 0, 0),
    place(2, 0, 1),
    place(0, 1, 0),
    place(2, 1, 1),
    place(0, 2, 2),
    place(1, 2, 2),
    place(2, 2, 3),
];

/// The shadow of one window.
pub(crate) struct Shadow {
    /// See [`PLACES`].
    parts: [Part; 8],
    /// The radius of the window's corners and the strength that it was drawn with, or `None`
    /// if there is nothing to see.
    look: Option<(f32, f32)>,
    /// Of the window, in logical pixels.
    size: (i32, i32),
}
impl Shadow {
    /// Makes the shadow fit the next frame of a window of this size. With a strength of 0
    /// there is none.
    pub fn fit(&mut self, w: &mut Wayland, size: (i32, i32), radius: f32, strength: f32) {
        // Nobody asked for these, but they would pile up.
        let _ = w.queue.dispatch_pending(&mut Nothing);
        let inside = inside(radius);
        let visible = strength > 0.0 && size.0.min(size.1) > 2 * inside;
        let look = visible.then_some((radius, strength));
        if (self.look, self.size) == (look, size) {
            return;
        }
        let mut buffers = Vec::new();
        if visible && self.look != look {
            match w.buffers(REACH + inside, &corners_of_shadow(radius, strength), &PLACES) {
                Ok(b) => buffers = b,
                Err(e) => log::warn!("a window gets no shadow: {e}"),
            }
        }
        // Where columns and rows begin, how large they are, and which part of a corner they
        // show. All of an edge looks like where the corner next to it ends.
        let side = (REACH + inside) as f64;
        let spans = |len: i32| {
            let middle = (inside, len - 2 * inside, side - 1.0, 1.0);
            [(-REACH, REACH + inside, 0.0, side), middle, (len - inside, REACH + inside, 0.0, side)]
        };
        let (columns, rows) = (spans(size.0), spans(size.1));
        for (i, (part, place)) in self.parts.iter().zip(&PLACES).enumerate() {
            if visible {
                let ((x, w, sx, sw), (y, h, sy, sh)) = (columns[place.column], rows[place.row]);
                part.sub.set_position(x, y);
                part.viewport.set_destination(w, h);
                part.viewport.set_source(sx, sy, sw, sh);
                if let Some(b) = buffers.get(i) {
                    part.surface.attach(Some(b), 0, 0);
                    part.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
                }
            } else {
                part.surface.attach(None, 0, 0);
            }
            part.surface.commit();
        }
        (self.look, self.size) = (look, size);
    }
}

/// How far from the corners of the window the shadow of an edge starts to look the same.
fn inside(radius: f32) -> i32 {
    (radius + WIDER + FALL).ceil() as i32 + 2
}
/// How much rounder the shadow is than the window, and how far it falls.
const WIDER: f32 = 6.0;
const FALL: f32 = 5.0;

/// How opaque the shadow is at the top left, top right, bottom left and bottom right, in rows
/// of pixels. It looks like the one in `shadow.wgsl`, which X11 gets.
fn corners_of_shadow(radius: f32, strength: f32) -> [Vec<u8>; 4] {
    let side = REACH + inside(radius);
    // The distance from the outline of a round corner. Both coordinates grow inwards.
    let distance = |x: f32, y: f32, r: f32| {
        let (x, y) = (r - x, r - y);
        if x > 0.0 && y > 0.0 { x.hypot(y) - r } else { x.max(y) - r }
    };
    let soft = |d: f32, sigma: f32| 1.0 / (1.0 + (1.7 * d / sigma).exp());
    // `down` is 1 at the top of the window and -1 at its bottom.
    let alpha = |x: f32, y: f32, down: f32| {
        // Goes on beneath the rim, where the window lets a little through.
        let outside = (distance(x, y, radius) + 2.0).clamp(0.0, 1.0);
        let wide = distance(x, y - FALL * down, radius + WIDER);
        let small = distance(x, y - down, radius);
        let end = ((x.min(y) + REACH as f32) / (0.4 * REACH as f32)).clamp(0.0, 1.0);
        let end = end * end * (3.0 - 2.0 * end);
        (0.34 * soft(wide, 11.0) + 0.16 * soft(small, 2.5)) * end * outside * strength
    };
    [(false, false), (true, false), (false, true), (true, true)].map(|(right, bottom)| {
        let at = |i: i32, far: bool| (if far { side - 1 - i } else { i } - REACH) as f32 + 0.5;
        let pixels = (0..side).flat_map(|y| (0..side).map(move |x| (x, y)));
        let down = if bottom { -1.0 } else { 1.0 };
        pixels.map(|(x, y)| (alpha(at(x, right), at(y, bottom), down) * 255.0).round() as u8).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shadow_ends_softly_and_goes_on_evenly_along_the_edges() {
        for radius in [0.0, 14.0, 30.0] {
            let side = (REACH + inside(radius)) as usize;
            let corners = corners_of_shadow(radius, 1.0);
            let at = |c: usize, x: usize, y: usize| corners[c][y * side + x];
            for i in 0..side {
                // Nothing is left at the outer end.
                assert!(at(0, i, 0) <= 1 && at(0, 0, i) <= 1 && at(3, i, side - 1) <= 1 && at(3, side - 1, i) <= 1);
                assert_eq!(at(0, i, i), at(1, side - 1 - i, i), "left and right are alike");
                // Edges are made of the last pixel, so the one before has to be the same.
                assert_eq!(at(0, side - 1, i), at(0, side - 2, i), "along the top");
                assert_eq!(at(2, side - 1, i), at(2, side - 2, i), "along the bottom");
                assert_eq!(at(0, i, side - 1), at(0, i, side - 2), "along the sides");
            }
            let (above, below) = (at(0, side - 1, 30), at(2, side - 1, side - 1 - 30));
            assert!(above > 0 && below > 2 * above, "it falls down: {above} above, {below} below");
        }
    }
}
