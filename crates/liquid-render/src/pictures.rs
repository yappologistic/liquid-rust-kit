//! Pictures on their way to the graphics card.
//!
//! A photo has many more pixels than the place where it is shown. Only as many as are needed
//! there are sent, made smaller step by step for clean edges. That takes tens of milliseconds
//! for a large one, so windows have another thread do it and show a rough version until then.

use std::borrow::Cow;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Weak};

use foldhash::HashMap;

use crate::scene::{ImageData, PrimKind};
use crate::{Image, Scene};

/// Pictures with fewer pixels are made ready right away.
const SMALL: u64 = 256 * 256;
/// The longer side of the rough version, in pixels.
const ROUGH: u32 = 24;
/// After so many frames without it, a picture is forgotten.
const FRAMES: u64 = 1000;

/// A picture on the graphics card.
struct Ready {
    bind: wgpu::BindGroup,
    /// How often the original was halved for the largest size that is there.
    first: u32,
    /// How many sizes there are, each half as large as the last.
    sizes: u32,
}
struct Picture {
    source: Weak<ImageData>,
    ready: Ready,
    /// Stands in for `ready.first` levels of detail while the picture is not there yet.
    rough: bool,
    /// The `first` of the version that is being made.
    awaited: Option<u32>,
    /// Counts the versions, because each looks different.
    version: u32,
    /// The number of the last frame it was in.
    used: u64,
}

/// What another thread is asked for, and what comes back.
struct Job {
    source: Weak<ImageData>,
    first: u32,
}
type Done = (u64, Ready);

/// How a picture is drawn: what to bind, how blurred it has to be sampled, and the number of
/// its version.
pub(crate) struct Sampling {
    pub lod: f32,
    pub version: f32,
}

pub(crate) struct Pictures {
    all: HashMap<u64, Picture>,
    layout: wgpu::BindGroupLayout,
    /// What is bound where there is no picture.
    none: wgpu::BindGroup,
    worker: Option<(Sender<Job>, Receiver<Done>)>,
    frame: u64,
}

impl Pictures {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout) -> Self {
        let none = Card { device, queue, layout }.send(&[(vec![0; 4], 1, 1)], 0).bind;
        Pictures { all: HashMap::default(), layout: layout.clone(), none, worker: None, frame: 0 }
    }

    /// Makes sure that there is something to show for each picture in the scene. `k` is the
    /// size of a logical pixel. Returns how many bytes that sent to the graphics card.
    ///
    /// If it may not `wait`, large pictures are prepared by another thread. Draw again as long
    /// as [`awaits`](Pictures::awaits) is true.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene, k: f32, wait: bool) -> u64 {
        self.frame += 1;
        let mut bytes = self.take_in();
        // How large each has to be, which is what the largest of its places needs.
        let mut wanted: Vec<(&Image, u32)> = Vec::new();
        for p in &scene.prims {
            if let PrimKind::Image { image, rect, uv, .. } = &p.kind {
                let first = detail(image, uv.w / (rect.w * k), uv.h / (rect.h * k)) as u32;
                match wanted.iter_mut().find(|w| w.0 == image) {
                    Some(w) => w.1 = w.1.min(first),
                    None => wanted.push((image, first)),
                }
            }
        }
        let layout = self.layout.clone();
        let card = Card { device, queue, layout: &layout };
        let max = device.limits().max_texture_dimension_2d;
        for (Image(data), first) in wanted {
            let sizes = 32 - data.width.max(data.height).leading_zeros();
            let mut first = first.min(sizes - 1);
            while data.width.max(data.height) >> first > max {
                first += 1;
            }
            let known = self.all.get_mut(&data.id);
            if let Some(p) = known {
                p.used = self.frame;
                if !p.rough && p.ready.first <= first || !wait && p.awaited.is_some_and(|a| a <= first) {
                    continue;
                }
            }
            let source = Arc::downgrade(data);
            if wait || data.width as u64 * data.height as u64 <= SMALL {
                let ready = card.send(&smaller(data, first), first);
                bytes += sent(data, first);
                self.put(data.id, source, ready);
                continue;
            }
            let frame = self.frame;
            let p = self.all.entry(data.id).or_insert_with(|| {
                let ready = card.send(&[rough(data)], 0);
                Picture { source: source.clone(), ready, rough: true, awaited: None, version: 0, used: frame }
            });
            p.awaited = Some(first);
            let (jobs, _) = self.worker.get_or_insert_with(|| start(device, queue, &layout));
            if jobs.send(Job { source, first }).is_err() {
                // The other thread has come to an end, so there is no way around it.
                self.worker = None;
                let ready = card.send(&smaller(data, first), first);
                self.put(data.id, Arc::downgrade(data), ready);
            }
        }
        // The app may keep pictures that it has not shown for a long time.
        self.all.retain(|_, p| p.source.strong_count() > 0 && self.frame - p.used < FRAMES);
        bytes
    }
    fn take_in(&mut self) -> u64 {
        let done: Vec<_> = self.worker.iter().flat_map(|w| w.1.try_iter()).collect();
        let mut bytes = 0;
        for (id, ready) in done {
            let Some(p) = self.all.get(&id) else { continue };
            // Two versions may have been asked for shortly after each other.
            if p.rough || ready.first < p.ready.first {
                let source = p.source.clone();
                bytes += source.upgrade().map_or(0, |s| sent(&s, ready.first));
                self.put(id, source, ready);
            }
        }
        bytes
    }
    fn put(&mut self, id: u64, source: Weak<ImageData>, ready: Ready) {
        let old = self.all.get(&id);
        let awaited = old.and_then(|p| p.awaited).filter(|a| *a < ready.first);
        let version = old.map_or(0, |p| p.version + 1);
        self.all.insert(id, Picture { source, ready, rough: false, awaited, version, used: self.frame });
    }
    /// Whether another thread still works on a picture that was in the last frame.
    pub fn awaits(&self) -> bool {
        self.all.values().any(|p| p.awaited.is_some() && p.used == self.frame)
    }

    /// How to draw a picture of which `across` by `down` of its size are in one pixel.
    pub fn sampling(&self, image: &Image, across: f32, down: f32) -> Option<Sampling> {
        let p = self.all.get(&image.0.id)?;
        let lod = if p.rough { 0.0 } else { detail(image, across, down) - p.ready.first as f32 };
        Some(Sampling { lod: lod.clamp(0.0, p.ready.sizes as f32 - 1.0), version: p.version as f32 })
    }
    pub fn bind(&self, id: Option<u64>) -> &wgpu::BindGroup {
        id.and_then(|id| self.all.get(&id)).map_or(&self.none, |p| &p.ready.bind)
    }
}

/// How often a picture should be halved before it is drawn. A little less than what covers a
/// pixel, which looks sharper.
fn detail(image: &Image, across: f32, down: f32) -> f32 {
    let texels = (across * image.0.width as f32).max(down * image.0.height as f32);
    let lod = texels.log2() - 0.35;
    if lod.is_finite() { lod.max(0.0) } else { 0.0 }
}
/// The bytes of a picture that was halved `first` times, and of all smaller sizes.
fn sent(data: &ImageData, first: u32) -> u64 {
    ((data.rgba.len() as u64) >> (2 * first)) * 4 / 3
}

fn start(device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout) -> (Sender<Job>, Receiver<Done>) {
    let (jobs, todo) = channel::<Job>();
    let (done, results) = channel();
    let (device, queue, layout) = (device.clone(), queue.clone(), layout.clone());
    let work = move || {
        let card = Card { device: &device, queue: &queue, layout: &layout };
        for job in todo {
            // It may not be needed any more.
            let Some(data) = job.source.upgrade() else { continue };
            if done.send((data.id, card.send(&smaller(&data, job.first), job.first))).is_err() {
                return;
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("pictures".into()).spawn(work) {
        log::warn!("no thread for preparing pictures: {e}");
    }
    (jobs, results)
}

/// Pixels with premultiplied colour, and their width and height.
type Bitmap = (Vec<u8>, u32, u32);

/// The picture halved `first` times, and then all smaller sizes.
fn smaller(data: &ImageData, first: u32) -> Vec<Bitmap> {
    // Filtering needs premultiplied colour, or transparent texels bleed into edges.
    let opaque = data.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let premultiplied = |p: &[u8; 4]| {
        let a = p[3] as u32;
        let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
        [m(p[0]), m(p[1]), m(p[2]), p[3]]
    };
    let mut now = match opaque {
        true => Cow::Borrowed(&data.rgba[..]),
        false => Cow::Owned(data.rgba.as_chunks().0.iter().flat_map(premultiplied).collect()),
    };
    let (mut w, mut h) = (data.width, data.height);
    for _ in 0..first {
        let half = halve(&now, w, h);
        (now, w, h) = (Cow::Owned(half.0), half.1, half.2);
    }
    let mut all = vec![(now.into_owned(), w, h)];
    while w.max(h) > 1 {
        let half = halve(&all[all.len() - 1].0, w, h);
        (w, h) = (half.1, half.2);
        all.push(half);
    }
    all
}
fn halve(src: &[u8], w: u32, h: u32) -> Bitmap {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let row = w as usize * 4;
    let mut out = vec![0; (nw * nh * 4) as usize];
    for (y, out) in out.chunks_exact_mut(nw as usize * 4).enumerate() {
        let top = &src[2 * y * row..][..row];
        let bottom = &src[(2 * y + 1).min(h as usize - 1) * row..][..row];
        // The pixels next to the ones at the left. There are none if it is one pixel wide.
        let step = if w > 1 { 4 } else { 0 };
        let pairs = top.chunks(8).zip(bottom.chunks(8));
        for (out, (a, b)) in out.as_chunks_mut::<4>().0.iter_mut().zip(pairs) {
            for c in 0..4 {
                let sum = a[c] as u32 + a[c + step] as u32 + b[c] as u32 + b[c + step] as u32;
                out[c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    (out, nw, nh)
}
/// What the picture looks like from far away, made from only a few of its pixels.
fn rough(data: &ImageData) -> Bitmap {
    /// How many pixels count for one that is shown, across and down.
    const FEW: u32 = 6;
    let k = ROUGH as f32 / data.width.max(data.height) as f32;
    let side = |v: u32| ((v as f32 * k).round() as u32).max(1);
    let (w, h) = (side(data.width), side(data.height));
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    let at = |i: u32, n: u32, all: u32| ((i as u64 * 2 + 1) * all as u64 / (n as u64 * 2)) as usize;
    for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))) {
        let mut sum = [0; 4];
        for (i, j) in (0..FEW).flat_map(|i| (0..FEW).map(move |j| (i, j))) {
            let (px, py) = (at(x * FEW + i, w * FEW, data.width), at(y * FEW + j, h * FEW, data.height));
            let p = &data.rgba[(py * data.width as usize + px) * 4..][..4];
            let a = p[3] as u32;
            for (s, v) in sum.iter_mut().zip([p[0] as u32 * a, p[1] as u32 * a, p[2] as u32 * a, a * 255]) {
                *s += v;
            }
        }
        out.extend(sum.map(|s| (s / (255 * FEW * FEW)) as u8));
    }
    (out, w, h)
}

/// Where pictures are sent.
struct Card<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    layout: &'a wgpu::BindGroupLayout,
}
impl Card<'_> {
    /// Copies without holding up others that use the graphics card in the meantime, as
    /// `Queue::write_texture` would.
    fn send(&self, sizes: &[Bitmap], first: u32) -> Ready {
        let extent =
            |(_, width, height): &Bitmap| wgpu::Extent3d { width: *width, height: *height, depth_or_array_layers: 1 };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image"),
            size: extent(&sizes[0]),
            mip_level_count: sizes.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            texture_binding_view_dimension: None,
            view_formats: &[],
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        for (i, size @ (data, w, h)) in sizes.iter().enumerate() {
            let row = *w * 4;
            let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("image"),
                size: padded as u64 * *h as u64,
                usage: wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            });
            if let Ok(mut to) = buffer.get_mapped_range_mut(..) {
                for (y, from) in data.chunks_exact(row as usize).enumerate() {
                    to.slice(y * padded as usize..).slice(..from.len()).copy_from_slice(from);
                }
            }
            buffer.unmap();
            let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: None };
            let to = wgpu::TexelCopyTextureInfo { mip_level: i as u32, ..texture.as_image_copy() };
            enc.copy_buffer_to_texture(wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, to, extent(size));
        }
        self.queue.submit([enc.finish()]);
        let view = texture.create_view(&Default::default());
        let entries = [wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }];
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image"),
            layout: self.layout,
            entries: &entries,
        });
        Ready { bind, first, sizes: sizes.len() as u32 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, ContentMode, FrameStats, Gpu, Pixels, Renderer, rect};

    /// Something with fine detail, large shapes and see-through parts.
    fn photo(w: u32, h: u32, opaque: bool) -> Image {
        let pixel = |i: u32| {
            let (x, y) = (i % w, i / w);
            let a = if opaque { 255 } else { (x * 255 / w) as u8 };
            [(x * 255 / w) as u8, (y * 255 / h) as u8, ((x / 7 + y / 5) % 2 * 60) as u8, a]
        };
        Image::from_rgba(w, h, (0..w * h).flat_map(pixel).collect()).unwrap()
    }
    fn scene(image: &Image, w: f32) -> Scene {
        let mut s = Scene::new();
        s.image(image, rect(0.0, 0.0, w, w * 0.75), 0.0, ContentMode::Fill);
        s
    }
    /// Draws like a window until everything is there. Returns what each frame cost.
    fn draw(r: &mut Renderer, s: &Scene) -> Vec<FrameStats> {
        let mut all = Vec::new();
        for _ in 0..10_000 {
            all.push(r.render_offscreen(s, 400, 300, 1.0, Color::WHITE).unwrap());
            if !r.is_unfinished() {
                return all;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the picture never came");
    }
    fn picture(gpu: &Gpu, s: &Scene) -> Pixels {
        Renderer::new(gpu).render_to_image(s, 400, 300, 1.0, Color::WHITE).unwrap()
    }
    fn apart(a: &Pixels, b: &Pixels) -> u8 {
        a.data.iter().zip(&b.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
    }

    #[test]
    fn large_pictures_come_later_and_only_as_large_as_they_are_shown() {
        let gpu = Gpu::headless().unwrap();
        let mut r = Renderer::new(&gpu);
        for opaque in [true, false] {
            let image = photo(2000, 1500, opaque);
            let small = scene(&image, 100.0);
            let frames = draw(&mut r, &small);
            assert!(frames[0].uploaded < 10_000, "{:?}", frames[0]);
            assert!(frames.len() > 1 && frames[frames.len() - 1].shaded > 0, "the picture took its place");
            let bytes: u64 = frames.iter().map(|f| f.uploaded).sum();
            assert!(bytes < 300_000, "{bytes} for something so small");
            assert_eq!(draw(&mut r, &small).len(), 1);

            // Nothing is rough again when it is shown larger, only not as sharp for a moment.
            let large = scene(&image, 400.0);
            let frames = draw(&mut r, &large);
            assert!(frames[0].uploaded == 0 && frames.len() > 1);
            assert_eq!(draw(&mut r, &small)[0].uploaded, 0, "a larger one will do");
            draw(&mut r, &large);
            let (w, h) = (400, 300);
            let shown = r.read_back(None, w, h, (w * 4).next_multiple_of(256)).unwrap();
            assert_eq!(apart(&shown, &picture(&gpu, &large)), 0);
        }
    }

    #[test]
    fn the_rough_version_has_the_same_colours() {
        let gpu = Gpu::headless().unwrap();
        for opaque in [true, false] {
            let s = scene(&photo(2000, 1500, opaque), 400.0);
            let mut r = Renderer::new(&gpu);
            r.render_offscreen(&s, 400, 300, 1.0, Color::WHITE).unwrap();
            let rough = r.read_back(None, 400, 300, 1600u32.next_multiple_of(256)).unwrap();
            let far = apart(&rough, &picture(&gpu, &s));
            assert!(far < 40, "{far}");
        }
    }

    #[test]
    fn small_pictures_are_there_at_once() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        assert_eq!(draw(&mut r, &scene(&photo(200, 150, true), 400.0)).len(), 1);
    }

    #[test]
    fn halving_averages_four_pixels_at_a_time() {
        for (w, h) in [(1, 1), (1, 5), (6, 1), (5, 7), (8, 4), (3, 2)] {
            let data: Vec<u8> = (0..w * h * 4).map(|i| (i * 37 % 251) as u8).collect();
            let (out, nw, nh) = halve(&data, w, h);
            assert_eq!((nw, nh), ((w / 2).max(1), (h / 2).max(1)));
            let at = |x: u32, y: u32, c: u32| data[((y.min(h - 1) * w + x.min(w - 1)) * 4 + c) as usize] as u32;
            for (i, got) in out.iter().enumerate() {
                let (i, c) = (i as u32 / 4, i as u32 % 4);
                let (x, y) = (2 * (i % nw), 2 * (i / nw));
                let sum = at(x, y, c) + at(x + 1, y, c) + at(x, y + 1, c) + at(x + 1, y + 1, c);
                assert_eq!(*got as u32, (sum + 2) / 4, "{w} {h}");
            }
        }
    }
}
