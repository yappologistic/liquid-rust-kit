//! Texture atlases for glyphs and icons, and the CPU rasterisers that fill them.

use foldhash::HashMap;
use swash::scale::{Render, ScaleContext, Source, StrikeWith, image::Content};
use swash::zeno;

use crate::gpu::Gpu;
use crate::scene::{IconData, PathData};

/// Where a rasterised bitmap ended up.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// Offset from the pen position to the top left corner, in device pixels.
    pub left: i32,
    pub top: i32,
    pub color: bool,
    /// The number of the last frame it was in.
    used: u64,
}

impl Entry {
    fn now(&mut self, frame: u64) -> Entry {
        self.used = frame;
        *self
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    pub font: u64,
    pub index: u32,
    pub glyph: u32,
    pub size: u32,
    pub sub_x: u8,
    pub skew: i8,
    pub embolden: bool,
    pub coords: Coords,
}
/// Variation coordinates, inline because almost every font has four axes or fewer.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Coords {
    Inline(u8, [i16; 4]),
    Heap(Box<[i16]>),
}
impl Coords {
    pub fn new(c: impl ExactSizeIterator<Item = i16>) -> Self {
        if c.len() <= 4 {
            let mut a = [0; 4];
            let n = c.len() as u8;
            for (d, s) in a.iter_mut().zip(c) {
                *d = s;
            }
            Coords::Inline(n, a)
        } else {
            Coords::Heap(c.collect())
        }
    }
    fn as_slice(&self) -> &[i16] {
        match self {
            Coords::Inline(n, a) => &a[..*n as usize],
            Coords::Heap(v) => v,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct IconKey {
    path: PathData,
    size: u32,
    stroke: u32,
    view_box: u32,
    mirrored: bool,
}

/// A page of the atlas ran out of room. After [`Atlas::make_room`] the frame has to be
/// encoded again.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AtlasFull {
    color: bool,
}

/// Packs rectangles into rows of similar height.
struct Shelves {
    size: u32,
    rows: Vec<(u32, u32, u32)>, // y, height, used width
    bottom: u32,
}
impl Shelves {
    fn new(size: u32) -> Self {
        Shelves { size, rows: Vec::new(), bottom: 0 }
    }
    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        // One pixel of padding stops neighbours from bleeding when filtered.
        let (w, h) = (w + 1, h + 1);
        let best = self
            .rows
            .iter_mut()
            .filter(|r| r.1 >= h && r.1 <= h + h / 3 + 3 && r.2 + w <= self.size)
            .min_by_key(|r| r.1);
        if let Some(r) = best {
            let x = r.2;
            r.2 += w;
            return Some((x, r.0));
        }
        if self.bottom + h > self.size || w > self.size {
            return None;
        }
        let y = self.bottom;
        self.bottom += h;
        self.rows.push((y, h, w));
        Some((0, y))
    }
}

/// One texture. `bpp` is 1 for coverage masks and 4 for colour bitmaps.
pub(crate) struct Page {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    shelves: Shelves,
    pub size: u32,
    bpp: u32,
    /// Places of bitmaps that are not in the texture yet, and all of their pixels.
    fresh: Vec<[u32; 4]>,
    pixels: Vec<u8>,
    /// The number of the frame in which there last had to be made room.
    cleared: Option<u64>,
    /// How many bitmaps were added since the frame began, and how many bytes they had.
    added: (usize, u64),
}
impl Page {
    fn new(device: &wgpu::Device, size: u32, bpp: u32) -> Self {
        let format = if bpp == 1 { wgpu::TextureFormat::R8Unorm } else { wgpu::TextureFormat::Rgba8Unorm };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("liquid atlas"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            texture_binding_view_dimension: None,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Page {
            texture,
            view,
            shelves: Shelves::new(size),
            size,
            bpp,
            fresh: Vec::new(),
            pixels: Vec::new(),
            cleared: None,
            added: (0, 0),
        }
    }
    fn add(&mut self, w: u32, h: u32, data: &[u8]) -> Result<(u32, u32), AtlasFull> {
        let (x, y) = self.shelves.alloc(w, h).ok_or(AtlasFull { color: self.bpp == 4 })?;
        self.added = (self.added.0 + 1, self.added.1 + data.len() as u64);
        self.fresh.push([x, y, w, h]);
        self.pixels.extend_from_slice(data);
        Ok((x, y))
    }
    /// Sends what was added. Each copy has a price of its own, so everything in a row, which is
    /// always side by side, goes at once.
    fn upload(&mut self, queue: &wgpu::Queue) {
        let mut end = 0;
        let mut fresh = Vec::with_capacity(self.fresh.len());
        for p in self.fresh.drain(..) {
            fresh.push((p, end));
            end += p[2] * p[3];
        }
        fresh.sort_by_key(|([x, y, ..], _)| (*y, *x));
        let bpp = self.bpp as usize;
        for row in fresh.chunk_by(|a: &([u32; 4], u32), b| a.0[1] == b.0[1]) {
            let ([left, y, ..], [last, _, end, _]) = (row[0].0, row[row.len() - 1].0);
            let (w, h) = (last + end - left, row.iter().map(|(p, _)| p[3]).max().unwrap_or(0));
            let pitch = w as usize * bpp;
            let mut strip = vec![0; pitch * h as usize];
            for ([x, _, w, h], at) in row {
                let (from, own) = (&self.pixels[*at as usize * bpp..], *w as usize * bpp);
                let to = &mut strip[(x - left) as usize * bpp..];
                for (from, to) in from.chunks_exact(own).zip(to.chunks_mut(pitch)).take(*h as usize) {
                    to[..own].copy_from_slice(from);
                }
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d { x: left, y, z: 0 },
                    ..self.texture.as_image_copy()
                },
                &strip,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pitch as u32), rows_per_image: None },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        self.pixels.clear();
    }
}

pub(crate) struct Atlas {
    pub mask: Page,
    pub color: Page,
    glyphs: HashMap<GlyphKey, Option<Entry>>,
    icons: HashMap<IconKey, Option<Entry>>,
    fonts: HashMap<(u64, u32), Option<(u32, swash::CacheKey)>>,
    scale: ScaleContext,
    max: u32,
    /// Increases whenever the textures are replaced.
    pub generation: u64,
    /// How many frames there were.
    frame: u64,
}

impl Atlas {
    pub fn new(device: &wgpu::Device) -> Self {
        let max = device.limits().max_texture_dimension_2d.min(8192);
        Atlas {
            mask: Page::new(device, 1024.min(max), 1),
            color: Page::new(device, 512.min(max), 4),
            glyphs: HashMap::default(),
            icons: HashMap::default(),
            fonts: HashMap::default(),
            scale: ScaleContext::new(),
            max,
            generation: 0,
            frame: 0,
        }
    }
    /// Gets rid of what is no longer shown in the page that is full. The rest moves to a new
    /// one, which is larger if it would need much of it. Returns `false` if that is no help.
    pub fn make_room(&mut self, gpu: &Gpu, full: AtlasFull) -> bool {
        let page = if full.color { &mut self.color } else { &mut self.mask };
        page.upload(&gpu.queue);
        // Those of the frame that has begun, and of the one before, as most of them come back.
        let shown = |e: &Entry| e.color == full.color && e.used + 1 >= self.frame;
        let glyphs = self.glyphs.values_mut().flatten();
        let mut shown: Vec<_> = glyphs.chain(self.icons.values_mut().flatten()).filter(|e| shown(e)).collect();
        let area: u32 = shown.iter().map(|e| (e.w + 1) * (e.h + 1)).sum();
        let again = page.cleared.replace(self.frame) == Some(self.frame);
        let larger = again || area > page.size * page.size / 3;
        if larger && again && page.size == self.max {
            return false;
        }
        let size = if larger { (page.size * 2).min(self.max) } else { page.size };
        let new = Page { added: page.added, cleared: page.cleared, ..Page::new(&gpu.device, size, page.bpp) };
        let old = std::mem::replace(page, new);
        // The highest first, which fits best.
        shown.sort_by_key(|e| std::cmp::Reverse(e.h));
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        for e in shown {
            let Some((x, y)) = page.shelves.alloc(e.w, e.h) else { continue };
            let at = |texture, x, y| wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..wgpu::Texture::as_image_copy(texture)
            };
            let extent = wgpu::Extent3d { width: e.w, height: e.h, depth_or_array_layers: 1 };
            enc.copy_texture_to_texture(at(&old.texture, e.x, e.y), at(&page.texture, x, y), extent);
            (e.x, e.y, e.used) = (x, y, u64::MAX);
        }
        gpu.queue.submit([enc.finish()]);
        // Only what has moved is there.
        let moved = |e: &mut Option<Entry>| match e {
            Some(e) if e.color == full.color => std::mem::replace(&mut e.used, self.frame) == u64::MAX,
            Some(_) => true,
            None => false,
        };
        self.glyphs.retain(|_, e| moved(e));
        self.icons.retain(|_, e| moved(e));
        self.generation += 1;
        true
    }
    /// Call when a frame is complete. Returns how many bitmaps were added for it, and how many
    /// bytes they had.
    pub fn end_frame(&mut self, queue: &wgpu::Queue) -> (usize, u64) {
        self.frame += 1;
        let mut added = (0, 0);
        for p in [&mut self.mask, &mut self.color] {
            p.upload(queue);
            let (n, bytes) = std::mem::take(&mut p.added);
            added = (added.0 + n, added.1 + bytes);
        }
        added
    }

    pub fn glyph(&mut self, key: GlyphKey, data: &[u8]) -> Result<Option<Entry>, AtlasFull> {
        if let Some(e) = self.glyphs.get_mut(&key) {
            return Ok(e.as_mut().map(|e| e.now(self.frame)));
        }
        let e = self.raster_glyph(&key, data)?;
        self.glyphs.insert(key, e);
        Ok(e)
    }

    fn raster_glyph(&mut self, k: &GlyphKey, data: &[u8]) -> Result<Option<Entry>, AtlasFull> {
        let font = self
            .fonts
            .entry((k.font, k.index))
            .or_insert_with(|| swash::FontRef::from_index(data, k.index as usize).map(|f| (f.offset, f.key)));
        let (Some((offset, ck)), Ok(glyph)) = (*font, u16::try_from(k.glyph)) else { return Ok(None) };
        let font = swash::FontRef { data, offset, key: ck };
        let size = f32::from_bits(k.size);
        if !(size > 0.0 && size < self.max as f32) {
            return Ok(None);
        }
        let mut scaler = self.scale.builder(font).size(size).hint(false).normalized_coords(k.coords.as_slice()).build();
        let sources = [Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline];
        let mut r = Render::new(&sources);
        r.format(zeno::Format::Alpha).offset(zeno::Vector::new(k.sub_x as f32 / 4.0, 0.0));
        if k.skew != 0 {
            r.transform(Some(zeno::Transform::skew(zeno::Angle::from_degrees(k.skew as f32), zeno::Angle::ZERO)));
        }
        if k.embolden {
            r.embolden(size / 40.0);
        }
        let Some(img) = r.render(&mut scaler, glyph) else { return Ok(None) };
        let (w, h) = (img.placement.width, img.placement.height);
        if w == 0 || h == 0 || w >= self.max || h >= self.max {
            return Ok(None);
        }
        let color = !matches!(img.content, Content::Mask);
        let page = if color { &mut self.color } else { &mut self.mask };
        let (x, y) = page.add(w, h, &img.data)?;
        Ok(Some(Entry { x, y, w, h, left: img.placement.left, top: img.placement.top, color, used: self.frame }))
    }

    /// Rasterises an icon so that its view box is `size` device pixels wide.
    pub fn icon(&mut self, d: &IconData, size: f32) -> Result<Option<Entry>, AtlasFull> {
        let key = IconKey {
            path: d.path.clone(),
            size: size.to_bits(),
            stroke: d.stroke.to_bits(),
            view_box: d.view_box.to_bits(),
            mirrored: d.mirrored,
        };
        if let Some(e) = self.icons.get_mut(&key) {
            return Ok(e.as_mut().map(|e| e.now(self.frame)));
        }
        let e = match draw_icon(d, size, self.max as f32 - 2.0) {
            Some(i) => {
                let (x, y) = self.mask.add(i.w, i.h, &i.data)?;
                Some(Entry { x, y, w: i.w, h: i.h, left: i.left, top: i.top, color: false, used: self.frame })
            }
            None => None,
        };
        self.icons.insert(key, e);
        Ok(e)
    }
}

/// How much of each pixel an icon covers, in the smallest rectangle that holds it.
pub(crate) struct Drawing {
    pub left: i32,
    pub top: i32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}
/// Draws an icon so that its view box is `size` pixels wide. `None` if there is nothing to see or
/// if a side would be longer than `max`.
pub(crate) fn draw_icon(d: &IconData, size: f32, max: f32) -> Option<Drawing> {
    let k = size / d.view_box;
    let path = crate::svg::parse(d.path.as_str());
    let mut stroke = zeno::Stroke::new(d.stroke);
    stroke.join(zeno::Join::Round).cap(zeno::Cap::Round);
    let style: zeno::Style = if d.stroke > 0.0 { stroke.into() } else { zeno::Fill::NonZero.into() };
    let mut transform = zeno::Transform::scale(k, k);
    if d.mirrored {
        transform = zeno::Transform::scale(-k, k).then_translate(size, 0.0);
    }
    let transform = Some(transform);
    // A round pen reaches half its width out of the line. Following its outline would take as
    // long as drawing it.
    let b = zeno::bounds(&path, zeno::Fill::NonZero, transform);
    let reach = zeno::Vector::new(1.0, 1.0) * (d.stroke.max(0.0) * k / 2.0);
    let (min, end) = ((b.min - reach).floor(), (b.max + reach).ceil());
    let (w, h) = (end.x - min.x, end.y - min.y);
    // Checked before drawing, which would need memory for all of it.
    let fits = |v: f32| v > 0.0 && v < max;
    if path.is_empty() || !(fits(w) && fits(h)) {
        return None;
    }
    let (w, h) = (w as u32, h as u32);
    let mut m = zeno::Mask::new(&path);
    let (data, _) = m.style(style).transform(transform).size(w, h).offset(min * -1.0).render();
    Some(Drawing { left: min.x as i32, top: min.y as i32, w, h, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_never_overlap_and_report_when_full() {
        let mut s = Shelves::new(64);
        let mut placed: Vec<(u32, u32, u32, u32)> = Vec::new();
        for i in 0.. {
            let (w, h) = (5 + i % 7, 4 + (i * 3) % 9);
            let Some((x, y)) = s.alloc(w, h) else { break };
            assert!(x + w <= 64 && y + h <= 64);
            for p in &placed {
                assert!(x >= p.0 + p.2 || p.0 >= x + w || y >= p.1 + p.3 || p.1 >= y + h);
            }
            placed.push((x, y, w, h));
        }
        assert!(placed.len() > 20);
    }
}
