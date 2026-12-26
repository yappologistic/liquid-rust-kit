//! Texture atlases for glyphs and icons, and the CPU rasterisers that fill them.

use foldhash::HashMap;
use swash::scale::{Render, ScaleContext, Source, StrikeWith, image::Content};
use swash::zeno;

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
    /// How much of the height one frame filled when the page was empty.
    needed: Option<u32>,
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
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            texture_binding_view_dimension: None,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Page { texture, view, shelves: Shelves::new(size), size, bpp, needed: None }
    }
    fn upload(&mut self, queue: &wgpu::Queue, w: u32, h: u32, data: &[u8]) -> Result<(u32, u32), AtlasFull> {
        let (x, y) = self.shelves.alloc(w, h).ok_or(AtlasFull { color: self.bpp == 4 })?;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * self.bpp), rows_per_image: None },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        Ok((x, y))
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
        }
    }
    /// Empties the page that is full, which gets rid of what is no longer shown. It only
    /// becomes larger if a single frame needs most of it. Returns `false` if it cannot.
    pub fn make_room(&mut self, device: &wgpu::Device, full: AtlasFull) -> bool {
        let page = if full.color { &mut self.color } else { &mut self.mask };
        let size = if page.needed.is_some_and(|n| n <= page.size / 2) { page.size } else { page.size * 2 };
        if page.size == self.max && page.needed.is_none() {
            return false;
        }
        *page = Page::new(device, size.min(self.max), page.bpp);
        self.glyphs.retain(|_, e| e.is_some_and(|e| e.color != full.color));
        if !full.color {
            self.icons.clear();
        }
        self.generation += 1;
        true
    }
    /// Call when a frame is complete.
    pub fn end_frame(&mut self) {
        for p in [&mut self.mask, &mut self.color] {
            p.needed.get_or_insert(p.shelves.bottom);
        }
    }

    pub fn glyph(&mut self, queue: &wgpu::Queue, key: GlyphKey, data: &[u8]) -> Result<Option<Entry>, AtlasFull> {
        if let Some(e) = self.glyphs.get(&key) {
            return Ok(*e);
        }
        let e = self.raster_glyph(queue, &key, data)?;
        self.glyphs.insert(key, e);
        Ok(e)
    }

    fn raster_glyph(&mut self, queue: &wgpu::Queue, k: &GlyphKey, data: &[u8]) -> Result<Option<Entry>, AtlasFull> {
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
        let (x, y) = page.upload(queue, w, h, &img.data)?;
        Ok(Some(Entry { x, y, w, h, left: img.placement.left, top: img.placement.top, color }))
    }

    /// Rasterises an icon so that its view box is `size` device pixels wide.
    pub fn icon(&mut self, queue: &wgpu::Queue, d: &IconData, size: f32) -> Result<Option<Entry>, AtlasFull> {
        let key = IconKey {
            path: d.path.clone(),
            size: size.to_bits(),
            stroke: d.stroke.to_bits(),
            view_box: d.view_box.to_bits(),
            mirrored: d.mirrored,
        };
        if let Some(e) = self.icons.get(&key) {
            return Ok(*e);
        }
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
        // Checked before drawing, which would need memory for all of it.
        let b = zeno::bounds(&path, style, transform);
        let fits = |v: f32| v > 0.0 && v < self.max as f32 - 2.0;
        let e = if !(fits(b.width()) && fits(b.height())) {
            None
        } else {
            let mut m = zeno::Mask::new(&path);
            let (data, p) = m.style(style).transform(transform).origin(zeno::Origin::TopLeft).render();
            let (x, y) = self.mask.upload(queue, p.width, p.height, &data)?;
            Some(Entry { x, y, w: p.width, h: p.height, left: p.left, top: p.top, color: false })
        };
        self.icons.insert(key, e);
        Ok(e)
    }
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
