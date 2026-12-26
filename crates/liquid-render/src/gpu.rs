//! Turns a [`Scene`] into GPU work.
//!
//! The frame is drawn into an offscreen target. When a glass element comes up, the
//! area behind it is copied into a blur pyramid that the glass shader samples. One
//! copy serves every glass element whose backdrop has not changed since, so a window
//! full of separate glass controls usually needs a single copy.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use bytemuck::{Pod, Zeroable};
use parley::PositionedLayoutItem;

use crate::atlas::{Atlas, AtlasFull, Coords, Entry, GlyphKey};
use crate::scene::{Clip, Glass, ImageData, Prim, PrimKind};
use crate::{Color, Corners, Edge, Gradient, GradientKind, Image, Paint, Point, Rect, Scene, pt, rect};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const LEVELS: u32 = 6;

#[derive(Debug)]
pub enum GpuError {
    NoAdapter(String),
    NoDevice(String),
    Surface(String),
}
impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuError::NoAdapter(e) => write!(f, "no usable graphics adapter: {e}"),
            GpuError::NoDevice(e) => write!(f, "could not open the graphics device: {e}"),
            GpuError::Surface(e) => write!(f, "could not draw to the window: {e}"),
        }
    }
}
impl std::error::Error for GpuError {}

/// The graphics device, shared by all windows. Cloning is cheap.
#[derive(Clone)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    lost: Arc<AtomicBool>,
}

impl Gpu {
    /// Whether the device has stopped working, for example because its driver was
    /// updated or the graphics card was unplugged. Everything made with it has to be
    /// created again from a new [`Gpu`].
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Opens the default adapter. Pass a surface to make sure it can present to it.
    pub fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Self, GpuError> {
        pollster::block_on(async {
            let mut last = GpuError::NoAdapter(String::new());
            // A software adapter is better than no window at all.
            for fallback in [false, true] {
                let adapter = instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        force_fallback_adapter: fallback,
                        compatible_surface: surface,
                        ..Default::default()
                    })
                    .await;
                let adapter = match adapter {
                    Ok(a) => a,
                    Err(e) => {
                        if !matches!(last, GpuError::NoDevice(_)) {
                            last = GpuError::NoAdapter(e.to_string());
                        }
                        continue;
                    }
                };
                log::info!("graphics adapter: {:?}", adapter.get_info());
                let device = adapter
                    .request_device(&wgpu::DeviceDescriptor {
                        label: Some("liquid-render"),
                        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                        ..Default::default()
                    })
                    .await;
                let (device, queue) = match device {
                    Ok(d) => d,
                    // For example a driver that is too old.
                    Err(e) => {
                        last = GpuError::NoDevice(e.to_string());
                        continue;
                    }
                };
                let lost = Arc::new(AtomicBool::new(false));
                device.set_device_lost_callback({
                    let lost = lost.clone();
                    move |reason, message| {
                        // Dropping the device at exit also ends up here.
                        if !message.is_empty() {
                            log::warn!("the graphics device was lost ({reason:?}): {message}");
                        }
                        lost.store(true, Ordering::Relaxed);
                    }
                });
                // A wrong frame is better than a crash of the whole app. While developing,
                // mistakes should be loud.
                if !cfg!(debug_assertions) {
                    device.on_uncaptured_error(Arc::new(|e: wgpu::Error| log::error!("graphics error: {e}")));
                }
                return Ok(Gpu { instance, adapter, device, queue, lost });
            }
            Err(last)
        })
    }
    /// Opens a device without a window, for tests and image export.
    pub fn headless() -> Result<Self, GpuError> {
        Self::new(wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env()), None)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Quad {
    bounds: [f32; 4],
    shape: [f32; 4],
    radii: [f32; 4],
    color: [f32; 4],
    params: [f32; 4],
    uv: [f32; 4],
    clip: [f32; 4],
    misc: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PaintData {
    geo: [f32; 4],
    info: [f32; 4],
    offsets: [f32; 8],
    colors: [[f32; 4]; 8],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlassQuad {
    bounds: [f32; 4],
    clip: [f32; 4],
    misc: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlassData {
    tint: [f32; 4],
    shadow: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
    d: [f32; 4],
    e: [u32; 4],
    f: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShapeData {
    c: [f32; 4],
    r: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    size: [f32; 2],
    atlas: [f32; 2],
    scale: f32,
    pad: f32,
    pyramid: [f32; 2],
}

/// A buffer that grows as needed.
struct Buf {
    buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
    capacity: u64,
}
impl Buf {
    fn new(device: &wgpu::Device, usage: wgpu::BufferUsages, capacity: u64) -> Self {
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: capacity,
            usage,
            mapped_at_creation: false,
        });
        Buf { buffer, usage, capacity }
    }
    /// Returns `true` if the buffer was replaced and must be bound again.
    fn write<T: Pod>(&mut self, gpu: &Gpu, data: &[T]) -> bool {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let grew = bytes.len() as u64 > self.capacity;
        if grew {
            *self = Buf::new(&gpu.device, self.usage, (bytes.len() as u64).next_power_of_two());
        }
        if !bytes.is_empty() {
            gpu.queue.write_buffer(&self.buffer, 0, bytes);
        }
        grew
    }
}

enum Op {
    Quads { range: Range<u32>, image: Option<u64> },
    Capture(Vec<Rect>),
    Glass(Range<u32>),
}

#[derive(Default)]
struct Frame {
    quads: Vec<Quad>,
    paints: Vec<PaintData>,
    glass_quads: Vec<GlassQuad>,
    glasses: Vec<GlassData>,
    shapes: Vec<ShapeData>,
    ops: Vec<Op>,
    /// Number of blurred levels any glass in this frame samples.
    levels: usize,
}
impl Frame {
    fn clear(&mut self) {
        self.quads.clear();
        self.paints.clear();
        self.glass_quads.clear();
        self.glasses.clear();
        self.shapes.clear();
        self.ops.clear();
        self.levels = 0;
    }
    fn push_quad(&mut self, q: Quad, image: Option<u64>) {
        let i = self.quads.len() as u32;
        self.quads.push(q);
        if let Some(Op::Quads { range, image: cur }) = self.ops.last_mut() {
            // Quads that need no image can join a batch that has one, and vice versa.
            if image.is_none() || cur.is_none() || *cur == image {
                range.end = i + 1;
                *cur = cur.or(image);
                return;
            }
        }
        self.ops.push(Op::Quads { range: i..i + 1, image });
    }
}

struct Targets {
    width: u32,
    height: u32,
    scene: wgpu::Texture,
    scene_view: wgpu::TextureView,
    blit: wgpu::BindGroup,
    pyramid: wgpu::Texture,
    pyramid_view: wgpu::TextureView,
    pyramid_size: [f32; 2],
    /// For each level after the first: the view to draw to, and what to sample.
    steps: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
}

struct CachedImage {
    bind: wgpu::BindGroup,
    levels: u32,
    source: Weak<ImageData>,
}

/// What one frame cost. Useful for tests and performance overlays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStats {
    pub quads: usize,
    pub glasses: usize,
    pub draw_calls: usize,
    /// How many times the backdrop had to be copied and blurred.
    pub captures: usize,
}

/// Pixels read back from the GPU: tightly packed, premultiplied RGBA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}
impl Pixels {
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        self.data[i..i + 4].try_into().unwrap_or_default()
    }
    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> Result<(), image::ImageError> {
        if let Some(dir) = path.as_ref().parent() {
            std::fs::create_dir_all(dir).map_err(image::ImageError::IoError)?;
        }
        image::save_buffer(path, &self.data, self.width, self.height, image::ColorType::Rgba8)
    }
}

/// A window's drawable area.
pub struct WindowSurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    blit: wgpu::RenderPipeline,
    /// The longest side the device can draw to.
    max: u32,
    dirty: bool,
}

impl WindowSurface {
    pub fn new(
        gpu: &Gpu,
        renderer: &Renderer,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
        transparent: bool,
    ) -> Result<Self, GpuError> {
        let caps = surface.get_capabilities(&gpu.adapter);
        // Colours are blended as sRGB values, so the surface must not convert them.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or_else(|| caps.formats.first().map(|f| f.remove_srgb_suffix()))
            .ok_or_else(|| GpuError::Surface("no supported format".into()))?;
        let max = gpu.device.limits().max_texture_dimension_2d;
        let mut config = surface
            .get_default_config(&gpu.adapter, width.clamp(1, max), height.clamp(1, max))
            .ok_or_else(|| GpuError::Surface("not supported by this adapter".into()))?;
        if !caps.formats.contains(&format) {
            config.view_formats = vec![format];
        } else {
            config.format = format;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 2;
        use wgpu::CompositeAlphaMode as M;
        let prefer: &[M] = if transparent { &[M::PreMultiplied, M::PostMultiplied, M::Inherit] } else { &[M::Opaque] };
        if let Some(m) = prefer.iter().find(|m| caps.alpha_modes.contains(m)) {
            config.alpha_mode = *m;
        }
        surface.configure(&gpu.device, &config);
        let blit = renderer.pipes.blit_pipeline(&gpu.device, format);
        Ok(WindowSurface { surface, config, blit, max, dirty: false })
    }
    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.min(self.max), height.min(self.max));
        if width > 0 && height > 0 && (width, height) != (self.config.width, self.config.height) {
            (self.config.width, self.config.height) = (width, height);
            self.dirty = true;
        }
    }
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }
    /// Whether what is behind the window can show through.
    pub fn is_transparent(&self) -> bool {
        use wgpu::CompositeAlphaMode as M;
        matches!(self.config.alpha_mode, M::PreMultiplied | M::PostMultiplied | M::Inherit)
    }
}

struct Pipes {
    quad: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    quad_layout: wgpu::BindGroupLayout,
    image_layout: wgpu::BindGroupLayout,
    glass_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    blit_shader: wgpu::ShaderModule,
}

fn entry(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}
fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}
fn samp_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}
fn buf_entry(binding: u32, storage: bool) -> wgpu::BindGroupLayoutEntry {
    let (visibility, ty) = if storage {
        (wgpu::ShaderStages::FRAGMENT, wgpu::BufferBindingType::Storage { read_only: true })
    } else {
        (wgpu::ShaderStages::VERTEX_FRAGMENT, wgpu::BufferBindingType::Uniform)
    };
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

impl Pipes {
    fn new(device: &wgpu::Device) -> Self {
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
        };
        let quad_layout =
            layout("quad", &[buf_entry(0, false), buf_entry(1, true), tex_entry(2), tex_entry(3), samp_entry(4)]);
        let image_layout = layout("image", &[tex_entry(0)]);
        let glass_layout = layout(
            "glass",
            &[buf_entry(0, false), buf_entry(1, true), buf_entry(2, true), samp_entry(3), tex_entry(4)],
        );
        let blur_layout = layout("blur", &[buf_entry(0, false), tex_entry(1), samp_entry(2)]);
        let blit_layout = layout("blit", &[tex_entry(0)]);

        let common = include_str!("shaders/common.wgsl");
        let shader = |label, src: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let quad_s = shader("quad", format!("{common}\n{}", include_str!("shaders/quad.wgsl")));
        let glass_s = shader("glass", format!("{common}\n{}", include_str!("shaders/glass.wgsl")));
        let blur_s = shader("blur", include_str!("shaders/blur.wgsl").into());
        let blit_shader = shader("blit", include_str!("shaders/blit.wgsl").into());

        let quad_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4,
            4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
        let glass_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let vb = |stride: usize, attributes| wgpu::VertexBufferLayout {
            array_stride: stride as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes,
        };
        let quad = pipeline(
            device,
            "quad",
            &[&quad_layout, &image_layout],
            &quad_s,
            Some(vb(size_of::<Quad>(), &quad_attrs)),
            FORMAT,
            true,
        );
        let glass = pipeline(
            device,
            "glass",
            &[&glass_layout],
            &glass_s,
            Some(vb(size_of::<GlassQuad>(), &glass_attrs)),
            FORMAT,
            true,
        );
        let blur = pipeline(device, "blur", &[&blur_layout], &blur_s, None, FORMAT, false);
        Pipes { quad, glass, blur, quad_layout, image_layout, glass_layout, blur_layout, blit_layout, blit_shader }
    }
    fn blit_pipeline(&self, device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        pipeline(device, "blit", &[&self.blit_layout], &self.blit_shader, None, format, false)
    }
}

fn pipeline(
    device: &wgpu::Device,
    label: &str,
    layouts: &[&wgpu::BindGroupLayout],
    shader: &wgpu::ShaderModule,
    buffer: Option<wgpu::VertexBufferLayout<'_>>,
    format: wgpu::TextureFormat,
    blend: bool,
) -> wgpu::RenderPipeline {
    let layouts: Vec<_> = layouts.iter().map(|l| Some(*l)).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    });
    let strip = buffer.is_some();
    let buffers: Vec<_> = buffer.into_iter().map(Some).collect();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: if strip {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: blend.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Draws scenes. Create one per window.
pub struct Renderer {
    gpu: Gpu,
    pipes: Pipes,
    atlas: Atlas,
    sampler: wgpu::Sampler,
    globals: wgpu::Buffer,
    quads: Buf,
    paints: Buf,
    glass_quads: Buf,
    glasses: Buf,
    shapes: Buf,
    quad_bind: Option<(wgpu::BindGroup, u64)>,
    glass_bind: Option<wgpu::BindGroup>,
    no_image: wgpu::BindGroup,
    images: HashMap<u64, CachedImage>,
    targets: Option<Targets>,
    frame: Frame,
    stats: FrameStats,
}

impl Renderer {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let pipes = Pipes::new(device);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        use wgpu::BufferUsages as U;
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: size_of::<Globals>() as u64,
            usage: U::UNIFORM | U::COPY_DST,
            mapped_at_creation: false,
        });
        let blank = Image::from_rgba(1, 1, vec![0; 4]);
        let no_image = blank.map(|i| upload_image(gpu, &pipes, &i.0).bind);
        Renderer {
            atlas: Atlas::new(device),
            sampler,
            globals,
            quads: Buf::new(device, U::VERTEX, 64 * 1024),
            paints: Buf::new(device, U::STORAGE, size_of::<PaintData>() as u64 * 16),
            glass_quads: Buf::new(device, U::VERTEX, 1024),
            glasses: Buf::new(device, U::STORAGE, size_of::<GlassData>() as u64 * 16),
            shapes: Buf::new(device, U::STORAGE, size_of::<ShapeData>() as u64 * 32),
            quad_bind: None,
            glass_bind: None,
            no_image: no_image.expect("a 1x1 image is valid"),
            images: HashMap::new(),
            targets: None,
            frame: Frame::default(),
            stats: FrameStats::default(),
            pipes,
            gpu: gpu.clone(),
        }
    }
    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }
    /// Statistics for the most recent frame.
    pub fn stats(&self) -> FrameStats {
        self.stats
    }

    /// Draws `scene` to a window. `scale` converts logical to device pixels.
    /// `before_present` runs right before the frame is handed to the system.
    ///
    /// Returns `false` when the window could not be drawn to right now, for example
    /// because it is hidden. Try again when it is next asked to redraw.
    pub fn render(
        &mut self,
        surface: &mut WindowSurface,
        scene: &Scene,
        scale: f32,
        clear: Color,
        before_present: impl FnOnce(),
    ) -> Result<bool, GpuError> {
        // Losing the device is only noticed while polling.
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
        if self.gpu.is_lost() {
            return Ok(false);
        }
        if surface.dirty {
            surface.surface.configure(&self.gpu.device, &surface.config);
            surface.dirty = false;
        }
        use wgpu::CurrentSurfaceTexture as C;
        let tex = match surface.surface.get_current_texture() {
            C::Success(t) => t,
            C::Suboptimal(t) => {
                surface.dirty = true;
                t
            }
            C::Outdated | C::Lost => {
                surface.surface.configure(&self.gpu.device, &surface.config);
                match surface.surface.get_current_texture() {
                    C::Success(t) | C::Suboptimal(t) => t,
                    _ => return Ok(false),
                }
            }
            C::Timeout | C::Occluded => return Ok(false),
            C::Validation => return Err(GpuError::Surface("validation failed".into())),
        };
        let (w, h) = (surface.config.width, surface.config.height);
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.draw(&mut enc, scene, w, h, scale, clear);
        let format = surface.config.view_formats.first().copied();
        let view = tex.texture.create_view(&wgpu::TextureViewDescriptor { format, ..Default::default() });
        if let Some(t) = &self.targets {
            let mut pass = begin(&mut enc, "present", &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(&surface.blit);
            pass.set_bind_group(0, &t.blit, &[]);
            pass.draw(0..3, 0..1);
        }
        self.gpu.queue.submit([enc.finish()]);
        before_present();
        self.gpu.queue.present(tex);
        Ok(true)
    }

    /// Draws `scene` offscreen and reads the pixels back. Sizes are device pixels.
    pub fn render_to_image(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
        scale: f32,
        clear: Color,
    ) -> Result<Pixels, GpuError> {
        let (width, height) = (width.max(1), height.max(1));
        let limits = self.gpu.device.limits();
        let row = (width.saturating_mul(4) as u64).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64);
        if width.max(height) > limits.max_texture_dimension_2d || row * height as u64 > limits.max_buffer_size {
            return Err(GpuError::Surface(format!("{width} by {height} pixels are too many")));
        }
        let row = row as u32;
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.draw(&mut enc, scene, width, height, scale, clear);
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: row as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        if let Some(t) = &self.targets {
            enc.copy_texture_to_buffer(
                t.scene.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
                },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
        }
        self.gpu.queue.submit([enc.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.gpu
            .device
            .poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
            .map_err(|e| GpuError::Surface(e.to_string()))?;
        let mapped = slice.get_mapped_range().map_err(|e| GpuError::Surface(e.to_string()))?;
        let mut data = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height as usize {
            let at = y * row as usize;
            data.extend_from_slice(&mapped[at..at + width as usize * 4]);
        }
        Ok(Pixels { width, height, data })
    }

    fn draw(&mut self, enc: &mut wgpu::CommandEncoder, scene: &Scene, w: u32, h: u32, scale: f32, clear: Color) {
        let gpu = self.gpu.clone();
        if self.targets.as_ref().is_none_or(|t| (t.width, t.height) != (w, h)) {
            self.targets = Some(self.make_targets(w, h));
            self.glass_bind = None;
        }
        self.images.retain(|_, i| i.source.strong_count() > 0);
        for p in &scene.prims {
            if let PrimKind::Image { image, .. } = &p.kind
                && !self.images.contains_key(&image.0.id)
            {
                self.images.insert(image.0.id, upload_image(&gpu, &self.pipes, &image.0));
            }
        }
        // Making room in the atlas moves glyphs, so start over afterwards.
        loop {
            self.frame.clear();
            match self.encode(scene, w, h, scale) {
                Err(full) if self.atlas.make_room(&gpu.device, full) => {}
                _ => break,
            }
        }
        self.atlas.end_frame();

        let f = &self.frame;
        self.quads.write(&gpu, &f.quads);
        self.glass_quads.write(&gpu, &f.glass_quads);
        let new_paints = self.paints.write(&gpu, &f.paints);
        let new_glasses = self.glasses.write(&gpu, &f.glasses);
        let new_shapes = self.shapes.write(&gpu, &f.shapes);
        let Some(t) = &self.targets else { return };
        gpu.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals {
                size: [w as f32, h as f32],
                atlas: [self.atlas.mask.size as f32, self.atlas.color.size as f32],
                scale,
                pad: 0.0,
                pyramid: t.pyramid_size,
            }),
        );
        use wgpu::BindingResource as R;
        if new_paints || self.quad_bind.as_ref().is_none_or(|b| b.1 != self.atlas.generation) {
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("quad"),
                layout: &self.pipes.quad_layout,
                entries: &[
                    entry(0, self.globals.as_entire_binding()),
                    entry(1, self.paints.buffer.as_entire_binding()),
                    entry(2, R::TextureView(&self.atlas.mask.view)),
                    entry(3, R::TextureView(&self.atlas.color.view)),
                    entry(4, R::Sampler(&self.sampler)),
                ],
            });
            self.quad_bind = Some((bind, self.atlas.generation));
        }
        if new_glasses || new_shapes || self.glass_bind.is_none() {
            self.glass_bind = Some(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glass"),
                layout: &self.pipes.glass_layout,
                entries: &[
                    entry(0, self.globals.as_entire_binding()),
                    entry(1, self.glasses.buffer.as_entire_binding()),
                    entry(2, self.shapes.buffer.as_entire_binding()),
                    entry(3, R::Sampler(&self.sampler)),
                    entry(4, R::TextureView(&t.pyramid_view)),
                ],
            }));
        }
        let (Some((quad_bind, _)), Some(glass_bind)) = (&self.quad_bind, &self.glass_bind) else { return };

        let mut stats = FrameStats { quads: f.quads.len(), glasses: f.glass_quads.len(), ..Default::default() };
        let c = |v: f32| (v * clear.a) as f64;
        let mut load =
            wgpu::LoadOp::Clear(wgpu::Color { r: c(clear.r), g: c(clear.g), b: c(clear.b), a: clear.a as f64 });
        let mut i = 0;
        while i < f.ops.len() || matches!(load, wgpu::LoadOp::Clear(_)) {
            {
                let mut pass = begin(enc, "scene", &t.scene_view, load);
                load = wgpu::LoadOp::Load;
                while let Some(op) = f.ops.get(i) {
                    match op {
                        Op::Quads { range, image } => {
                            let img = image.and_then(|id| self.images.get(&id)).map_or(&self.no_image, |c| &c.bind);
                            pass.set_pipeline(&self.pipes.quad);
                            pass.set_bind_group(0, quad_bind, &[]);
                            pass.set_bind_group(1, img, &[]);
                            pass.set_vertex_buffer(0, self.quads.buffer.slice(..));
                            pass.draw(0..4, range.clone());
                        }
                        Op::Glass(range) => {
                            pass.set_pipeline(&self.pipes.glass);
                            pass.set_bind_group(0, glass_bind, &[]);
                            pass.set_vertex_buffer(0, self.glass_quads.buffer.slice(..));
                            pass.draw(0..4, range.clone());
                        }
                        Op::Capture(_) => break,
                    }
                    stats.draw_calls += 1;
                    i += 1;
                }
            }
            if let Some(Op::Capture(regions)) = f.ops.get(i) {
                self.capture(enc, t, regions);
                stats.captures += 1;
                i += 1;
            }
        }
        self.stats = stats;
    }

    /// Copies `regions` of the scene and builds the blurred levels for them.
    fn capture(&self, enc: &mut wgpu::CommandEncoder, t: &Targets, regions: &[Rect]) {
        for r in regions {
            let origin = wgpu::Origin3d { x: r.x as u32, y: r.y as u32, z: 0 };
            let info = |texture| wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin,
                aspect: wgpu::TextureAspect::All,
            };
            enc.copy_texture_to_texture(
                info(&t.scene),
                info(&t.pyramid),
                wgpu::Extent3d { width: r.w as u32, height: r.h as u32, depth_or_array_layers: 1 },
            );
        }
        for (level, (view, bind)) in t.steps.iter().take(self.frame.levels).enumerate() {
            let k = (2u32 << level) as f32;
            let (lw, lh) = (t.pyramid_size[0] / k, t.pyramid_size[1] / k);
            let mut pass = begin(enc, "blur", view, wgpu::LoadOp::Load);
            pass.set_pipeline(&self.pipes.blur);
            pass.set_bind_group(0, bind, &[]);
            for r in regions {
                let x0 = (r.x / k).floor();
                let y0 = (r.y / k).floor();
                let x1 = (r.right() / k).ceil().min(lw);
                let y1 = (r.bottom() / k).ceil().min(lh);
                if x1 > x0 && y1 > y0 {
                    pass.set_scissor_rect(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32);
                    pass.draw(0..3, 0..1);
                }
            }
        }
    }

    fn make_targets(&self, w: u32, h: u32) -> Targets {
        let device = &self.gpu.device;
        use wgpu::TextureUsages as U;
        let texture = |label, width, height, mip_level_count, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage,
                texture_binding_view_dimension: None,
                view_formats: &[],
            })
        };
        let scene = texture("scene", w, h, 1, U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | U::COPY_SRC);
        // Padding to a multiple of the coarsest texel keeps all levels aligned.
        let max = device.limits().max_texture_dimension_2d;
        let pad = 1 << (LEVELS - 1);
        let (pw, ph) = (w.next_multiple_of(pad).min(max), h.next_multiple_of(pad).min(max));
        let pyramid = texture("pyramid", pw, ph, LEVELS, U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | U::COPY_DST);
        let level = |i| {
            pyramid.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: i,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let steps = (1..LEVELS)
            .map(|i| {
                let src = 1u32 << (i - 1);
                let (sw, sh) = ((pw / src).max(1) as f32, (ph / src).max(1) as f32);
                let (tx, ty) = (1.0 / sw, 1.0 / sh);
                let limit = |full: u32, padded: u32, t: f32| (full as f32 / padded as f32 - 0.5 * t).max(0.5 * t);
                let data: [f32; 8] = [
                    tx,
                    ty,
                    limit(w, pw, tx),
                    limit(h, ph, ty),
                    (pw >> i).max(1) as f32,
                    (ph >> i).max(1) as f32,
                    0.0,
                    0.0,
                ];
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("blur step"),
                    size: size_of_val(&data) as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.gpu.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&data));
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("blur step"),
                    layout: &self.pipes.blur_layout,
                    entries: &[
                        entry(0, buffer.as_entire_binding()),
                        entry(1, wgpu::BindingResource::TextureView(&level(i - 1))),
                        entry(2, wgpu::BindingResource::Sampler(&self.sampler)),
                    ],
                });
                (level(i), bind)
            })
            .collect();
        let scene_view = scene.create_view(&Default::default());
        let blit = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &self.pipes.blit_layout,
            entries: &[entry(0, wgpu::BindingResource::TextureView(&scene_view))],
        });
        Targets {
            width: w,
            height: h,
            scene,
            scene_view,
            blit,
            pyramid_view: pyramid.create_view(&Default::default()),
            pyramid,
            pyramid_size: [pw as f32, ph as f32],
            steps,
        }
    }

    /// Converts the scene to instance data and an operation list.
    fn encode(&mut self, scene: &Scene, w: u32, h: u32, k: f32) -> Result<(), AtlasFull> {
        let window = rect(0.0, 0.0, w as f32, h as f32);
        // Device-pixel bounds of everything drawn since the last capture.
        let mut drawn: Vec<Rect> = Vec::new();
        let mut captured: Vec<Rect> = Vec::new();
        for (i, p) in scene.prims.iter().enumerate() {
            let clip = clip_px(p.clip, window, k);
            if clip.rect.is_empty() {
                continue;
            }
            if let Some(region) = backdrop_region(p, k, window) {
                let core = backdrop_core(p, k);
                let fresh =
                    captured.iter().any(|c| c.contains_rect(&region)) && !drawn.iter().any(|d| d.intersects(&core));
                if !fresh {
                    captured = plan_capture(&scene.prims[i..], region, k, window);
                    drawn.clear();
                    self.frame.ops.push(Op::Capture(captured.clone()));
                }
                self.push_glass(p, clip, k);
            } else {
                self.push_prim(p, clip, k)?;
            }
            drawn.push(solid_bounds(p, k).intersect(&clip.rect));
        }
        Ok(())
    }

    fn push_glass(&mut self, p: &Prim, clip: Clip, k: f32) {
        let f = &mut self.frame;
        let (bounds, data) = match &p.kind {
            PrimKind::Glass(gl) => {
                let (s, cover) = gl.style.emerging(gl.opacity * p.opacity);
                let first = f.shapes.len() as u32;
                f.shapes.extend(gl.shapes.iter().map(|s| {
                    let c = s.rect.center();
                    ShapeData {
                        c: [c.x * k, c.y * k, s.rect.w * k / 2.0, s.rect.h * k / 2.0],
                        r: s.radii.map(|r| r * k).to_array(),
                    }
                }));
                let glow =
                    gl.glow.map_or([0.0; 4], |(at, r, i)| [at.x * k, at.y * k, r * k, i * gl.opacity * p.opacity]);
                let data = GlassData {
                    tint: s.tint.to_array(),
                    shadow: s.shadow.to_array(),
                    a: [lod(s.blur * k), s.bezel * k, s.thickness * k, s.dispersion],
                    b: [s.saturation, s.adapt, s.rim, s.edge],
                    c: [(s.shadow_blur * k).max(0.5), s.shadow_y * k, gl.merge * k, cover],
                    d: glow,
                    e: [first, gl.shapes.len() as u32, 0, 0],
                    f: [0.0; 4],
                };
                (prim_bounds(p, k), data)
            }
            PrimKind::EdgeBlur { rect: r, edge, sigma, tint } => {
                let r = rect(r.x * k, r.y * k, r.w * k, r.h * k);
                let side = match edge {
                    Edge::Top => 0,
                    Edge::Bottom => 1,
                    Edge::Left => 2,
                    Edge::Right => 3,
                };
                let data = GlassData {
                    tint: tint.to_array(),
                    a: [lod(sigma * k), 0.0, 0.0, 0.0],
                    c: [0.0, 0.0, 0.0, p.opacity],
                    e: [0, 0, 1, side],
                    f: arr(r),
                    ..Zeroable::zeroed()
                };
                (r, data)
            }
            _ => return,
        };
        let i = f.glasses.len();
        f.levels = f.levels.max(data.a[0].ceil() as usize);
        f.glasses.push(data);
        let n = f.glass_quads.len() as u32;
        f.glass_quads.push(GlassQuad {
            bounds: arr(bounds.intersect(&clip.rect.expand(1.0))),
            clip: ltrb(clip.rect),
            misc: [clip.radius, i as f32, 0.0, 0.0],
        });
        if let Some(Op::Glass(r)) = f.ops.last_mut() {
            r.end = n + 1;
        } else {
            f.ops.push(Op::Glass(n..n + 1));
        }
    }

    fn push_prim(&mut self, p: &Prim, clip: Clip, k: f32) -> Result<(), AtlasFull> {
        let base = Quad { clip: ltrb(clip.rect), misc: [0.0, clip.radius, p.opacity, -1.0], ..Zeroable::zeroed() };
        let shaped = |r: Rect, radii: Corners| {
            let r = rect(r.x * k, r.y * k, r.w * k, r.h * k);
            let c = r.center();
            Quad {
                bounds: arr(r.expand(1.0)),
                shape: [c.x, c.y, r.w / 2.0, r.h / 2.0],
                radii: radii.map(|v| v * k).to_array(),
                ..base
            }
        };
        match &p.kind {
            PrimKind::Fill { rect: r, radii, paint } => {
                let mut q = shaped(*r, *radii);
                self.set_paint(&mut q, paint);
                self.frame.push_quad(q, None);
            }
            PrimKind::Stroke { rect: r, radii, width, paint } => {
                let mut q = shaped(*r, *radii);
                q.misc[0] = 1.0;
                q.params[0] = width * k;
                self.set_paint(&mut q, paint);
                self.frame.push_quad(q, None);
            }
            PrimKind::Shadow { rect: r, radii, sigma, offset, color, knockout } => {
                let mut q = shaped(*r, *radii);
                let b = r.translate(*offset).expand(sigma * 3.0);
                q.bounds = [b.x * k, b.y * k, b.w * k, b.h * k];
                q.misc[0] = 2.0;
                q.color = color.to_array();
                q.params = [sigma * k, offset.x * k, offset.y * k, *knockout as u8 as f32];
                self.frame.push_quad(q, None);
            }
            PrimKind::Arc { center, radius, width, start, sweep, paint } => {
                let side = (radius + width) * 2.0;
                let r = Rect::from_center_size(*center, crate::Size::square(side));
                let mut q = shaped(r, Corners::ZERO);
                q.misc[0] = 6.0;
                q.params = [radius * k, width * k, start + sweep / 2.0, (sweep.abs() / 2.0).min(std::f32::consts::PI)];
                self.set_paint(&mut q, paint);
                self.frame.push_quad(q, None);
            }
            PrimKind::Line { a, b, width, color } => {
                let r = Rect::from_points(*a, *b).expand(*width);
                let mut q = shaped(r, Corners::ZERO);
                q.misc[0] = 7.0;
                q.radii = [width * k; 4];
                q.color = color.to_array();
                q.params = [a.x * k, a.y * k, b.x * k, b.y * k];
                self.frame.push_quad(q, None);
            }
            PrimKind::Mesh { rect: r, radii, paint, time } => {
                let mut q = shaped(*r, *radii);
                q.misc[0] = 8.0;
                q.params[0] = *time;
                self.set_paint(&mut q, paint);
                self.frame.push_quad(q, None);
            }
            PrimKind::Image { image, rect: r, radii, uv } => {
                let Some(img) = self.images.get(&image.0.id) else { return Ok(()) };
                let mut q = shaped(*r, *radii);
                q.misc[0] = 5.0;
                // The quad is one pixel larger on each side than the picture.
                let (px, py) = (uv.w / (r.w * k), uv.h / (r.h * k));
                q.uv = [uv.x - px, uv.y - py, uv.w + 2.0 * px, uv.h + 2.0 * py];
                let texels = (uv.w * image.0.width as f32 / (r.w * k)).max(uv.h * image.0.height as f32 / (r.h * k));
                q.params[0] = (texels.log2() - 0.35).clamp(0.0, img.levels as f32 - 1.0);
                self.frame.push_quad(q, Some(image.0.id));
            }
            PrimKind::Icon { data, rect: r, rest, color } => {
                // While an icon is being scaled, its bitmap is stretched.
                let near = is_near(r.w / rest.w);
                let (drawn, scale) = if near { (rest.w, r.w / rest.w) } else { (r.w, 1.0) };
                let size = (drawn * k * 4.0).round() / 4.0;
                if let Some(e) = self.atlas.icon(&self.gpu.queue, data, size)? {
                    let snap = |v: f32, rest: f32| {
                        if near { v * k + sharpen(rest * k, 1.0, scale) } else { (v * k).round() }
                    };
                    let x = snap(r.x, rest.x) + e.left as f32 * scale;
                    let y = snap(r.y, rest.y) + e.top as f32 * scale;
                    self.push_entry(base, e, rect(x, y, e.w as f32 * scale, e.h as f32 * scale), *color);
                }
            }
            PrimKind::Text { layout, origin, rest, scale, color } => {
                self.push_text(base, layout.parley(), (*origin, *rest), *scale, *color, k, clip.rect)?
            }
            PrimKind::Glass(_) | PrimKind::EdgeBlur { .. } => {}
        }
        Ok(())
    }

    fn push_entry(&mut self, base: Quad, e: Entry, r: Rect, color: Color) {
        let s = if e.color { self.atlas.color.size } else { self.atlas.mask.size } as f32;
        let q = Quad {
            bounds: arr(r),
            color: color.to_array(),
            uv: [e.x as f32 / s, e.y as f32 / s, e.w as f32 / s, e.h as f32 / s],
            misc: [if e.color { 4.0 } else { 3.0 }, base.misc[1], base.misc[2], -1.0],
            ..base
        };
        self.frame.push_quad(q, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_text(
        &mut self,
        base: Quad,
        layout: &parley::Layout<crate::TextBrush>,
        (origin, rest): (Point, Point),
        scale: f32,
        color: Color,
        k: f32,
        visible: Rect,
    ) -> Result<(), AtlasFull> {
        let total = scale * k;
        // While text is being scaled, reuse bitmaps of a nearby size and stretch them.
        let near = is_near(scale);
        let raster = if near || scale == 1.0 { k } else { k * 2f32.powf((scale.log2() * 4.0).round() / 4.0) };
        let stretch = total / raster;
        let still = (stretch - 1.0).abs() < 1.0e-4;
        for line in layout.lines() {
            let m = line.metrics();
            let top = (origin.y + m.block_min_coord * scale) * k;
            let bottom = (origin.y + m.block_max_coord * scale) * k;
            let slack = bottom - top;
            if bottom + slack < visible.y || top - slack > visible.bottom() {
                continue;
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let style = run.style();
                let color = style.brush.0.map_or(color, |c| c.fade(color.a));
                let r = run.run();
                let font = r.font();
                let size = r.font_size() * raster;
                let syn = r.synthesis();
                let coords = Coords::new(r.normalized_coords().iter().map(|c| c.to_bits()));
                for g in run.positioned_glyphs() {
                    let x = (origin.x + g.x * scale) * k;
                    let mut y = (origin.y + g.y * scale) * k;
                    let (mut ix, mut sub) = (x, 0);
                    if still {
                        // Quarter-pixel positions keep spacing even without blurring stems.
                        let q = (x * 4.0).round() / 4.0;
                        ix = q.floor();
                        sub = ((q - ix) * 4.0) as u8;
                        y = y.round();
                    } else if near {
                        // The same bitmap in the same place as at rest, once it gets there.
                        let at = (rest.x + g.x) * k;
                        let q = (at * 4.0).round() / 4.0;
                        sub = ((q - q.floor()) * 4.0) as u8;
                        ix += sharpen(at, 0.25, scale) - sub as f32 * 0.25 * stretch;
                        y += sharpen((rest.y + g.y) * k, 1.0, scale);
                    }
                    let key = GlyphKey {
                        font: font.data.id(),
                        index: font.index,
                        glyph: g.id,
                        size: size.to_bits(),
                        sub_x: sub,
                        skew: syn.skew().unwrap_or(0.0) as i8,
                        embolden: syn.embolden(),
                        coords: coords.clone(),
                    };
                    let Some(e) = self.atlas.glyph(&self.gpu.queue, key, font.data.data())? else { continue };
                    let gr = rect(
                        ix + e.left as f32 * stretch,
                        y - e.top as f32 * stretch,
                        e.w as f32 * stretch,
                        e.h as f32 * stretch,
                    );
                    if gr.intersects(&visible) {
                        self.push_entry(base, e, gr, color);
                    }
                }
                let fm = r.font_metrics();
                let mut rule = |offset: f32, thickness: f32, c: Color| {
                    let t = (thickness * total).max(1.0).round();
                    let y = ((origin.y + (run.baseline() - offset) * scale) * k).round();
                    let b = rect((origin.x + run.offset() * scale) * k, y, run.advance() * total, t);
                    let c0 = b.center();
                    let q = Quad {
                        bounds: arr(b.expand(1.0)),
                        shape: [c0.x, c0.y, b.w / 2.0, b.h / 2.0],
                        color: c.to_array(),
                        ..base
                    };
                    self.frame.push_quad(q, None);
                };
                if let Some(d) = &style.underline {
                    rule(d.offset.unwrap_or(fm.underline_offset), d.size.unwrap_or(fm.underline_size), color);
                }
                if let Some(d) = &style.strikethrough {
                    rule(d.offset.unwrap_or(fm.strikethrough_offset), d.size.unwrap_or(fm.strikethrough_size), color);
                }
            }
        }
        Ok(())
    }

    fn set_paint(&mut self, q: &mut Quad, p: &Paint) {
        match p {
            Paint::Solid(c) => q.color = c.to_array(),
            Paint::Gradient(g) => {
                q.misc[3] = self.frame.paints.len() as f32;
                self.frame.paints.push(paint_data(g));
            }
        }
    }
}

fn paint_data(g: &Gradient) -> PaintData {
    let mut d: PaintData = Zeroable::zeroed();
    let n = g.stops.len().min(Gradient::MAX_STOPS);
    for (i, (o, c)) in g.stops.iter().take(n).enumerate() {
        d.offsets[i] = *o;
        d.colors[i] = c.to_array();
    }
    let (kind, geo, angle) = match g.kind {
        GradientKind::Linear { start, end } => (0.0, [start.x, start.y, end.x, end.y], 0.0),
        GradientKind::Radial { center, radius } => (1.0, [center.x, center.y, radius, 0.0], 0.0),
        GradientKind::Conic { center, start } => (2.0, [center.x, center.y, 0.0, 0.0], start),
    };
    d.geo = geo;
    d.info = [kind, n as f32, angle, 0.0];
    d
}

fn upload_image(gpu: &Gpu, pipes: &Pipes, data: &Arc<ImageData>) -> CachedImage {
    let max = gpu.device.limits().max_texture_dimension_2d;
    // Filtering needs premultiplied colour, or transparent texels bleed into edges.
    let mut level: Vec<u8> = data
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as u32;
            let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            [m(p[0]), m(p[1]), m(p[2]), p[3]]
        })
        .collect();
    let (mut w, mut h) = (data.width, data.height);
    while w > max || h > max {
        (level, w, h) = halve(&level, w, h);
    }
    let levels = 32 - w.max(h).leading_zeros();
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("image"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        texture_binding_view_dimension: None,
        view_formats: &[],
    });
    for i in 0..levels {
        if i > 0 {
            (level, w, h) = halve(&level, w, h);
        }
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: i,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &level,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }
    let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("image"),
        layout: &pipes.image_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
        }],
    });
    CachedImage { bind, levels, source: Arc::downgrade(data) }
}

fn halve(src: &[u8], w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = (x * 2, y * 2);
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            for c in 0..4 {
                let at = |x: u32, y: u32| src[((y * w + x) * 4 + c) as usize] as u32;
                out.push(((at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1) + 2) / 4) as u8);
            }
        }
    }
    (out, nw, nh)
}

fn begin<'e>(
    enc: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'e> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    })
}

fn arr(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.w, r.h]
}
fn ltrb(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.right(), r.bottom()]
}
fn clip_px(c: Option<Clip>, window: Rect, k: f32) -> Clip {
    match c {
        None => Clip { rect: window, radius: 0.0 },
        Some(c) => {
            // Whole pixels keep the edges of scrolling areas crisp.
            let p = |v: f32| (v * k).round();
            let r = Rect::from_points(pt(p(c.rect.x), p(c.rect.y)), pt(p(c.rect.right()), p(c.rect.bottom())));
            // A rounded clip must keep its full shape to stay round.
            let rect = if c.radius > 0.0 { r } else { r.intersect(&window) };
            Clip { rect, radius: c.radius * k }
        }
    }
}

/// The pyramid level whose blur is closest to a Gaussian of `sigma` device pixels.
fn lod(sigma: f32) -> f32 {
    if sigma <= 0.3 {
        return 0.0;
    }
    (sigma / 0.95).log2().clamp(0.05, (LEVELS - 1) as f32)
}

/// Device-pixel bounds of what a primitive may touch.
fn prim_bounds(p: &Prim, k: f32) -> Rect {
    let r = match &p.kind {
        PrimKind::Fill { rect, .. }
        | PrimKind::Stroke { rect, .. }
        | PrimKind::Mesh { rect, .. }
        | PrimKind::Image { rect, .. }
        | PrimKind::EdgeBlur { rect, .. } => *rect,
        PrimKind::Icon { rect, .. } => rect.expand(rect.w * 0.1 + 1.0),
        PrimKind::Shadow { rect, sigma, offset, .. } => rect.translate(*offset).expand(sigma * 3.0),
        PrimKind::Arc { center, radius, width, .. } => {
            Rect::from_center_size(*center, crate::Size::square((radius + width) * 2.0))
        }
        PrimKind::Line { a, b, width, .. } => Rect::from_points(*a, *b).expand(*width),
        PrimKind::Text { layout, origin, scale, .. } => {
            let s = layout.size();
            rect(origin.x, origin.y, s.w * scale, s.h * scale).expand(8.0 * scale)
        }
        PrimKind::Glass(g) => glass_bounds(g),
    };
    rect(r.x * k, r.y * k, r.w * k, r.h * k).expand(1.0)
}
fn glass_bounds(g: &Glass) -> Rect {
    let s = &g.style;
    let shadow = if s.shadow.a > 0.0 { s.shadow_blur * 3.0 + s.shadow_y.abs() } else { 0.0 };
    g.bounds().expand(shadow + g.merge * 0.25 + 1.0)
}

/// The part of the scene a glass primitive reads, in whole device pixels.
fn backdrop_region(p: &Prim, k: f32, window: Rect) -> Option<Rect> {
    let (r, reach) = match &p.kind {
        // Refraction only ever looks inwards, so just the blur reaches outside.
        PrimKind::Glass(g) => (g.bounds().expand(g.merge * 0.25), g.style.blur * 3.0 + 2.0),
        PrimKind::EdgeBlur { rect, sigma, .. } => (*rect, sigma * 3.0 + 2.0),
        _ => return None,
    };
    let r = match p.clip {
        Some(c) => r.intersect(&c.rect),
        None => r,
    };
    let r = rect(r.x * k, r.y * k, r.w * k, r.h * k).expand(reach * k);
    // Align to blur texels so that partly covered ones are never sampled.
    let a = 32.0;
    let r = Rect::from_points(
        pt((r.x / a).floor() * a, (r.y / a).floor() * a),
        pt((r.right() / a).ceil() * a, (r.bottom() / a).ceil() * a),
    );
    Some(r.intersect(&window))
}

/// The part of the backdrop that visibly affects the glass. Content that only touches
/// the faint outer reach of the blur is not worth another copy.
fn backdrop_core(p: &Prim, k: f32) -> Rect {
    let r = match &p.kind {
        PrimKind::Glass(g) => g.bounds().expand(g.merge * 0.25 + g.style.blur),
        PrimKind::EdgeBlur { rect, sigma, .. } => rect.expand(*sigma),
        _ => Rect::ZERO,
    };
    let r = p.clip.map_or(r, |c| r.intersect(&c.rect));
    rect(r.x * k, r.y * k, r.w * k, r.h * k)
}
/// Bounds without the soft shadow around glass, which neighbours need not refract.
fn solid_bounds(p: &Prim, k: f32) -> Rect {
    match &p.kind {
        PrimKind::Glass(g) => {
            let r = g.bounds();
            rect(r.x * k, r.y * k, r.w * k, r.h * k)
        }
        _ => prim_bounds(p, k),
    }
}

/// Finds the regions to capture now so that as many upcoming glass elements as
/// possible can share the copy.
fn plan_capture(prims: &[Prim], first: Rect, k: f32, window: Rect) -> Vec<Rect> {
    let mut regions = vec![first];
    let mut drawn: Vec<Rect> = Vec::new();
    for p in prims {
        if let Some(r) = backdrop_region(p, k, window)
            && !r.is_empty()
            && !drawn.iter().any(|d| d.intersects(&backdrop_core(p, k)))
            && !regions.iter().any(|c| c.contains_rect(&r))
        {
            // Join overlapping regions so no pixel is processed twice.
            let mut r = r;
            while let Some(i) = regions.iter().position(|c| c.intersects(&r)) {
                r = r.union(&regions.swap_remove(i));
            }
            regions.push(r);
        }
        let b = solid_bounds(p, k);
        drawn.push(match p.clip {
            Some(c) => b.intersect(&rect(c.rect.x * k, c.rect.y * k, c.rect.w * k, c.rect.h * k).expand(1.0)),
            None => b,
        });
    }
    regions.retain(|r| !r.is_empty());
    regions
}

/// Whether something is being scaled so little that its bitmap at rest will do.
fn is_near(scale: f32) -> bool {
    scale != 1.0 && (scale - 1.0).abs() < 0.3
}
/// How far to move something at `rest`, in device pixels, to where it is sharp. That takes
/// hold bit by bit as a scale approaches 1, so that nothing jumps at the end.
fn sharpen(rest: f32, step: f32, scale: f32) -> f32 {
    ((rest / step).round() * step - rest) * (1.0 - (scale - 1.0).abs() / 0.03).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_that_are_no_longer_used_make_room_for_new_ones() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        let mut t = crate::TextSystem::new();
        let mut draw = |r: &mut Renderer, lines: std::ops::Range<usize>| {
            let mut s = Scene::new();
            for i in lines {
                let style = crate::TextStyle::new(20.0 + i as f32 * 0.1, 400.0);
                let l = t.layout("The quick brown fox jumps over the lazy dog", &style, Default::default());
                s.text(&l, pt(0.0, 0.0), Color::BLACK);
            }
            r.render_to_image(&s, 1200, 100, 1.0, Color::WHITE).unwrap();
        };
        let sizes = |r: &Renderer| (r.atlas.mask.size, r.atlas.color.size);
        for i in 0..300 {
            draw(&mut r, i..i + 1);
        }
        assert_eq!(sizes(&r), (1024, 512));
        draw(&mut r, 0..300);
        assert!(sizes(&r).0 > 1024, "one frame needs more");
        assert_eq!(sizes(&r).1, 512, "none of the glyphs has colours");
    }

    #[test]
    fn images_that_are_too_large_are_an_error() {
        let gpu = Gpu::headless().unwrap();
        let mut r = Renderer::new(&gpu);
        let max = gpu.device.limits().max_texture_dimension_2d;
        assert!(r.render_to_image(&Scene::new(), max + 1, 1, 1.0, Color::WHITE).is_err());
        assert!(r.render_to_image(&Scene::new(), max, 1, 1.0, Color::WHITE).is_ok());
    }

    #[test]
    fn notices_a_lost_device() {
        let gpu = Gpu::headless().unwrap();
        assert!(!gpu.is_lost());
        gpu.device.destroy();
        gpu.device.poll(wgpu::PollType::Poll).ok();
        assert!(gpu.is_lost());
    }
}
