//! Turns a [`Scene`] into GPU work.
//!
//! The frame is drawn into an offscreen target, which keeps it: the next frame only draws
//! what has changed. When a glass element comes up, the area behind it is blurred into a
//! pyramid that the glass shader samples. One such capture serves every glass element whose
//! backdrop has not changed since, also in later frames, so a window full of separate
//! glass controls usually needs a single one. See `frame.rs` for how that is decided.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use parley::PositionedLayoutItem;

use crate::atlas::{Atlas, AtlasFull, Coords, Entry, GlyphKey};
use crate::frame::{
    Backdrop, Frame, FrameStats, GlassData, GlassQuad, Item, Kind, Op, PaintData, Quad, Region, ShapeData, Solid,
};
use crate::pictures::Pictures;
use crate::scene::{Clip, Prim, PrimKind, Round};
use crate::{Color, Corners, Edge, Gradient, GradientKind, Paint, Point, Rect, Scene, pt, rect};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const LEVELS: u32 = 6;
const RIM_LEVELS: u32 = 2;

/// Why nothing can be drawn. Each comes with what the driver said.
#[derive(Debug)]
pub enum GpuError {
    /// There is no graphics card or software in its place that can be used.
    NoAdapter(String),
    /// There is one, but it could not be opened.
    NoDevice(String),
    /// It cannot draw to this window.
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

/// The graphics device, shared by all windows. Cloning is cheap. The fields are called as in
/// [`wgpu`].
#[allow(missing_docs)]
#[derive(Clone)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    lost: Arc<AtomicBool>,
    pipes: Arc<OnceLock<Pipes>>,
}

impl Gpu {
    /// Whether the device has stopped working, for example because its driver was
    /// updated or the graphics card was unplugged. Everything made with it has to be
    /// created again from a new [`Gpu`].
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Whether the instance can use a graphics card. Otherwise the processor may still be
    /// able to draw.
    pub fn has_card(instance: &wgpu::Instance) -> bool {
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
        adapters.iter().any(|a| a.get_info().device_type != wgpu::DeviceType::Cpu)
    }

    /// Opens the default adapter. Pass a surface to make sure it can present to it.
    ///
    /// The one that saves power is preferred, since drawing an interface is little work. The
    /// environment variable `WGPU_POWER_PREF` can be set to `high` to change that.
    pub fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Self, GpuError> {
        pollster::block_on(async {
            let mut last = GpuError::NoAdapter(String::new());
            // A software adapter is better than no window at all.
            for fallback in [false, true] {
                let adapter = instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower),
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
                return Ok(Gpu { instance, adapter, device, queue, lost, pipes: Default::default() });
            }
            Err(last)
        })
    }
    /// Whether the graphics card can show pictures in the window of this surface.
    pub fn can_present(&self, surface: &wgpu::Surface<'_>) -> bool {
        self.adapter.is_surface_supported(surface)
    }
    /// Compiles what every [`Renderer`] needs. Otherwise the first one does it.
    pub fn compile(&self) {
        self.pipes();
    }
    fn pipes(&self) -> &Pipes {
        self.pipes.get_or_init(|| Pipes::new(&self.device))
    }
    /// Opens a device without a window, for tests and image export.
    pub fn headless() -> Result<Self, GpuError> {
        // Tests do this on many threads at the same time, and apps never do, so drivers may not
        // expect it.
        static ONE_BY_ONE: Mutex<()> = Mutex::new(());
        let _turn = ONE_BY_ONE.lock();
        let open = |backends| {
            let mut d = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
            d.backends = backends;
            Self::new(wgpu::Instance::new(d), None)
        };
        let all = wgpu::InstanceDescriptor::new_without_display_handle_from_env().backends;
        // OpenGL opens a window and a thread of its own, so it is only tried if nothing else works.
        match all & wgpu::Backends::PRIMARY {
            first if first.is_empty() || first == all => open(all),
            first => open(first).or_else(|_| open(all)),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    size: [f32; 2],
    atlas: [f32; 2],
    scale: f32,
    /// The first level that the pyramid has.
    base: f32,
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

struct Targets {
    width: u32,
    height: u32,
    scene: wgpu::Texture,
    scene_view: wgpu::TextureView,
    blit: wgpu::BindGroup,
    pyramid: Option<Pyramid>,
}
/// The backdrop of glass, blurred more and more, each level half as large as the last.
struct Pyramid {
    /// Level 0 is the backdrop itself. Most glass has no use for it, and it takes three
    /// quarters of the memory, so it can be left out.
    sharp: bool,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: [f32; 2],
    /// For each level after the first: the view to draw to, and what to sample.
    steps: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
}

/// A finished picture that the current scene takes the place of.
struct Past {
    of: Arc<Scene>,
    size: (u32, u32),
    view: wgpu::TextureView,
}

/// Pixels read back from the GPU: tightly packed, premultiplied RGBA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    /// Width in device pixels.
    pub width: u32,
    /// Height in device pixels.
    pub height: u32,
    /// The rows from top to bottom, four bytes for each pixel.
    pub data: Vec<u8>,
}
impl Pixels {
    /// Red, green, blue and alpha of one pixel.
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        self.data[i..i + 4].try_into().unwrap_or_default()
    }
    /// Writes the pixels to a PNG file.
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
    dissolve: Option<wgpu::RenderPipeline>,
    /// The longest side the device can draw to.
    max: u32,
    dirty: bool,
    /// Where the next frame goes, and whether the surface should be set up again after it.
    /// See [`Renderer::acquire`].
    next: Option<(wgpu::SurfaceTexture, bool)>,
    border: Border,
    /// Whether the system still has the whole of the last frame.
    shown: bool,
    /// See [`WindowSurface::set_kept`].
    kept: bool,
}
/// What is around the content of a window.
#[derive(Default)]
struct Border {
    /// How many pixels are left free on each side.
    margin: u32,
    shadow: Option<Shadow>,
}
/// Draws the shadow of a window into its margin.
struct Shadow {
    pipe: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    bind: wgpu::BindGroup,
    /// What is in the buffer.
    data: ShadowData,
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
struct ShadowData {
    size: [f32; 2],
    margin: f32,
    radius: f32,
    scale: f32,
    strength: f32,
    pad: [f32; 2],
}

impl WindowSurface {
    /// Prepares a window for drawing. Its size is in device pixels.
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
        // `AutoVsync` prefers a mode that tears whenever the last frame has been shown for more
        // than one refresh, which is so for the first one of every movement.
        config.present_mode = wgpu::PresentMode::Fifo;
        // What is on the screen should follow the pointer closely, so frames never queue up.
        config.desired_maximum_frame_latency = 1;
        use wgpu::CompositeAlphaMode as M;
        let prefer: &[M] = if transparent { &[M::PreMultiplied, M::PostMultiplied, M::Inherit] } else { &[M::Opaque] };
        if let Some(m) = prefer.iter().find(|m| caps.alpha_modes.contains(m)) {
            config.alpha_mode = *m;
        }
        surface.configure(&gpu.device, &config);
        let blit = renderer.gpu.pipes().blit_pipeline(&gpu.device, format);
        Ok(WindowSurface {
            surface,
            config,
            blit,
            dissolve: None,
            max,
            dirty: false,
            next: None,
            border: Border::default(),
            shown: false,
            kept: false,
        })
    }
    /// Follows the size of the window, in device pixels.
    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.min(self.max), height.min(self.max));
        if width > 0 && height > 0 && (width, height) != (self.config.width, self.config.height) {
            (self.config.width, self.config.height) = (width, height);
            self.dirty = true;
        }
    }
    /// The size of all of it, with the margin.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }
    /// Leaves so many pixels free on each side of what is drawn, to hold the window's shadow.
    pub fn set_margin(&mut self, margin: u32) {
        self.shown &= self.border.margin == margin;
        self.border.margin = margin;
    }
    /// Says whether the system keeps what it was last given, so that it only has to be told
    /// about what has changed since. That spares it from putting the whole screen together
    /// again for a blinking cursor. It is not so on X11 without a compositor.
    pub fn set_kept(&mut self, kept: bool) {
        self.kept = kept;
    }
    /// Has the system show all of the next frame, because it may have lost the last one.
    pub fn forget_frame(&mut self) {
        self.shown = false;
    }
    /// The size of what is drawn. A border that leaves no room for it is not there.
    fn content(&mut self) -> (u32, u32) {
        let (w, h) = self.size();
        if w.min(h) <= 2 * self.border.margin {
            self.border.margin = 0;
        }
        (w - 2 * self.border.margin, h - 2 * self.border.margin)
    }
    /// Sets the shadow in the margin. The window has corners with this `radius`, in logical
    /// pixels, and a `strength` of 1 is that of an active window.
    pub fn set_shadow(&mut self, gpu: &Gpu, radius: f32, scale: f32, strength: f32) {
        let format = self.config.view_formats.first().copied().unwrap_or(self.config.format);
        let size = self.size();
        self.shown &= !self.border.set_shadow(gpu, format, size, radius, scale, strength);
    }
    /// Whether what is behind the window can show through.
    pub fn is_transparent(&self) -> bool {
        use wgpu::CompositeAlphaMode as M;
        matches!(self.config.alpha_mode, M::PreMultiplied | M::PostMultiplied | M::Inherit)
    }
}

impl Border {
    /// Returns whether that changes anything.
    fn set_shadow(
        &mut self,
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        (w, h): (u32, u32),
        radius: f32,
        scale: f32,
        strength: f32,
    ) -> bool {
        if self.margin == 0 {
            return self.shadow.take().is_some();
        }
        let data = ShadowData {
            size: [w as f32, h as f32],
            margin: self.margin as f32,
            radius: radius * scale,
            scale,
            strength,
            pad: [0.0; 2],
        };
        let shadow = self.shadow.get_or_insert_with(|| Shadow::new(gpu, format));
        let changed = shadow.data != data;
        if changed {
            shadow.data = data;
            gpu.queue.write_buffer(&shadow.buffer, 0, bytemuck::bytes_of(&data));
        }
        changed
    }
}
impl Shadow {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let entries = [buf_entry(0, false)];
        let layout = device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("shadow"), entries: &entries });
        let source = concat!(include_str!("shaders/round.wgsl"), include_str!("shaders/shadow.wgsl"));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow"),
            size: size_of::<ShadowData>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow"),
            layout: &layout,
            entries: &[entry(0, buffer.as_entire_binding())],
        });
        // It is already thinned out where it meets the content, so the two are added up.
        let pipe = pipeline(device, "shadow", &[&layout], &shader, None, format, ADD);
        Shadow { pipe, buffer, bind, data: Zeroable::zeroed() }
    }
}

struct Pipes {
    quad: wgpu::RenderPipeline,
    /// Like `quad`, but replaces what is there. Rarely needed.
    erase: OnceLock<wgpu::RenderPipeline>,
    glass: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    quad_layout: wgpu::BindGroupLayout,
    image_layout: wgpu::BindGroupLayout,
    glass_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    dissolve_layout: wgpu::BindGroupLayout,
    blit_shader: wgpu::ShaderModule,
    quad_shader: wgpu::ShaderModule,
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
        let quad_layout = layout(
            "quad",
            &[buf_entry(0, false), buf_entry(1, true), tex_entry(2), tex_entry(3), samp_entry(4), buf_entry(5, true)],
        );
        let image_layout = layout("image", &[tex_entry(0)]);
        let glass_layout = layout(
            "glass",
            &[buf_entry(0, false), buf_entry(1, true), buf_entry(2, true), samp_entry(3), tex_entry(4)],
        );
        let blur_layout = layout("blur", &[buf_entry(0, false), tex_entry(1), samp_entry(2)]);
        let blit_layout = layout("blit", &[tex_entry(0)]);
        let dissolve_layout = layout("dissolve", &[tex_entry(0), tex_entry(1), buf_entry(2, false)]);

        let common = concat!(include_str!("shaders/round.wgsl"), include_str!("shaders/common.wgsl"));
        let shader = |label, src: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let blit_shader = shader("blit", include_str!("shaders/blit.wgsl").into());

        // Compiling shaders is a large part of the time until a window first appears.
        let ((quad_shader, quad), glass, blur) = std::thread::scope(|s| {
            let glass = s.spawn(|| {
                let source = shader("glass", format!("{common}\n{}", include_str!("shaders/glass.wgsl")));
                let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
                let buffer = instances(size_of::<GlassQuad>(), &attrs);
                pipeline(device, "glass", &[&glass_layout], &source, Some(buffer), FORMAT, OVER)
            });
            let blur = s.spawn(|| {
                let source = shader("blur", include_str!("shaders/blur.wgsl").into());
                pipeline(device, "blur", &[&blur_layout], &source, None, FORMAT, None)
            });
            let source = shader("quad", format!("{common}\n{}", include_str!("shaders/quad.wgsl")));
            let quad = quad_pipeline(device, &quad_layout, &image_layout, &source, OVER);
            let done =
                |t: std::thread::ScopedJoinHandle<'_, _>| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
            ((source, quad), done(glass), done(blur))
        });
        Pipes {
            quad,
            erase: OnceLock::new(),
            glass,
            blur,
            quad_layout,
            image_layout,
            glass_layout,
            blur_layout,
            blit_layout,
            dissolve_layout,
            blit_shader,
            quad_shader,
        }
    }
    fn erase(&self, device: &wgpu::Device) -> &wgpu::RenderPipeline {
        self.erase.get_or_init(|| quad_pipeline(device, &self.quad_layout, &self.image_layout, &self.quad_shader, None))
    }
    fn blit_pipeline(&self, device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        pipeline(device, "blit", &[&self.blit_layout], &self.blit_shader, None, format, None)
    }
    fn dissolve_pipeline(&self, device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shaders/dissolve.wgsl"));
        pipeline(device, "dissolve", &[&self.dissolve_layout], &shader, None, format, None)
    }
}

/// What is drawn covers what is there, by its own alpha or by the blend constant.
const OVER: Option<wgpu::BlendState> = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
const ADD: Option<wgpu::BlendState> = {
    let sum = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    Some(wgpu::BlendState { color: sum, alpha: sum })
};

fn instances(stride: usize, attributes: &[wgpu::VertexAttribute]) -> wgpu::VertexBufferLayout<'_> {
    let step_mode = wgpu::VertexStepMode::Instance;
    wgpu::VertexBufferLayout { array_stride: stride as u64, step_mode, attributes }
}
fn quad_pipeline(
    device: &wgpu::Device,
    quad: &wgpu::BindGroupLayout,
    image: &wgpu::BindGroupLayout,
    shader: &wgpu::ShaderModule,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4,
        4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
    pipeline(device, "quad", &[quad, image], shader, Some(instances(size_of::<Quad>(), &attrs)), FORMAT, blend)
}

fn pipeline(
    device: &wgpu::Device,
    label: &str,
    layouts: &[&wgpu::BindGroupLayout],
    shader: &wgpu::ShaderModule,
    buffer: Option<wgpu::VertexBufferLayout<'_>>,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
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
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Draws scenes. Create one per window.
pub struct Renderer {
    gpu: Gpu,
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
    pictures: Pictures,
    /// Whether large pictures are to be complete in the next frame, however long that takes.
    waits: bool,
    /// The number of the last frame that needed all of the pyramid.
    fitted: u64,
    /// How many frames have been drawn.
    frames: u64,
    targets: Option<Targets>,
    past: Option<Past>,
    /// What `targets` show.
    frame: Frame,
    /// The one before. Only kept for its memory once the new one is complete.
    last: Frame,
    look: Option<Look>,
    /// How many bitmaps the last frame needed that were new, and the bytes of all that was sent
    /// to the graphics card for them and for new pictures.
    added: (usize, u64),
    preparing: Duration,
}
/// If any of this changes, everything looks different.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    size: (u32, u32),
    scale: f32,
    clear: Color,
    /// Glyphs may be at other places in the atlas.
    atlas: u64,
}

impl Renderer {
    /// Compiles the shaders and creates empty caches.
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let pipes = gpu.pipes();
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
            pictures: Pictures::new(device, &gpu.queue, &pipes.image_layout),
            waits: true,
            fitted: 0,
            targets: None,
            past: None,
            frame: Frame::default(),
            last: Frame::default(),
            look: None,
            added: (0, 0),
            preparing: Duration::ZERO,
            frames: 0,
            gpu: gpu.clone(),
        }
    }
    /// The device it draws with.
    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }
    /// Statistics for the most recent frame.
    pub fn stats(&self) -> FrameStats {
        FrameStats { rasterized: self.added.0, uploaded: self.added.1, ..self.frame.stats() }
    }
    /// How long the processor worked on the most recent frame before it could be handed to the
    /// graphics card.
    pub fn preparing(&self) -> Duration {
        self.preparing
    }

    /// Waits until the window can take another frame. Call this before preparing the scene,
    /// so that it takes everything into account that happened in the meantime.
    ///
    /// Returns `false` when the window cannot be drawn to right now, for example because it
    /// is hidden. Try again when it is next asked to redraw.
    pub fn acquire(&self, surface: &mut WindowSurface) -> Result<bool, GpuError> {
        // Losing the device is only noticed while polling.
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
        if self.gpu.is_lost() {
            return Ok(false);
        }
        if surface.dirty {
            surface.next = None;
            surface.surface.configure(&self.gpu.device, &surface.config);
            (surface.dirty, surface.shown) = (false, false);
        }
        if surface.next.is_some() {
            return Ok(true);
        }
        use wgpu::CurrentSurfaceTexture as C;
        surface.next = match surface.surface.get_current_texture() {
            C::Success(t) => Some((t, false)),
            C::Suboptimal(t) => Some((t, true)),
            C::Outdated | C::Lost => {
                surface.shown = false;
                surface.surface.configure(&self.gpu.device, &surface.config);
                match surface.surface.get_current_texture() {
                    C::Success(t) | C::Suboptimal(t) => Some((t, false)),
                    _ => None,
                }
            }
            C::Timeout | C::Occluded => None,
            C::Validation => return Err(GpuError::Surface("validation failed".into())),
        };
        Ok(surface.next.is_some())
    }

    /// Whether something in the last frame of a window will look better in the next one, because
    /// large pictures are still being prepared.
    pub fn is_unfinished(&self) -> bool {
        self.pictures.awaits()
    }

    /// Draws `scene` to a window. `scale` converts logical to device pixels.
    /// `before_present` runs right before the frame is handed to the system.
    ///
    /// Returns `false` when the window could not be drawn to right now, as explained at
    /// [`Renderer::acquire`].
    pub fn render(
        &mut self,
        surface: &mut WindowSurface,
        scene: &Scene,
        scale: f32,
        clear: Color,
        before_present: impl FnOnce(),
    ) -> Result<bool, GpuError> {
        if !self.acquire(surface)? {
            return Ok(false);
        }
        let Some((tex, again)) = surface.next.take() else { return Ok(false) };
        surface.dirty = again;
        let (w, h) = surface.content();
        self.waits = false;
        self.keep_past(scene, w, h, scale);
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.draw(&mut enc, scene, w, h, scale, clear);
        let format = surface.config.view_formats.first().copied();
        let view = tex.texture.create_view(&wgpu::TextureViewDescriptor { format, ..Default::default() });
        if self.past.is_some() && surface.dissolve.is_none() {
            let format = format.unwrap_or(surface.config.format);
            surface.dissolve = Some(self.gpu.pipes().dissolve_pipeline(&self.gpu.device, format));
        }
        self.present(&mut enc, &view, (scene, scale), &surface.blit, surface.dissolve.as_ref(), &surface.border);
        self.gpu.queue.submit([enc.finish()]);
        before_present();
        self.gpu.queue.present_with_damage(tex, &self.changes_in(surface));
        // While one look turns into another, all of the window changes, and also at the end.
        surface.shown = scene.before.is_none();
        Ok(true)
    }
    /// The parts of the window that look different from the last frame, or nothing if it could
    /// be all of it.
    fn changes_in(&self, surface: &WindowSurface) -> Vec<wgpu::wgt::Rect<u32>> {
        let m = surface.border.margin;
        let known = self.frame.damage.iter().filter(|_| surface.shown && surface.kept);
        known.map(|d| wgpu::wgt::Rect { x: d.x as u32 + m, y: d.y as u32 + m, w: d.w as u32, h: d.h as u32 }).collect()
    }

    /// Shows the finished frame in `view`, within a border.
    fn present(
        &self,
        enc: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        (scene, scale): (&Scene, f32),
        blit: &wgpu::RenderPipeline,
        dissolve: Option<&wgpu::RenderPipeline>,
        border: &Border,
    ) {
        let Some(t) = &self.targets else { return };
        let mut pass = begin(enc, "present", view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
        let at = border.margin;
        pass.set_viewport(at as f32, at as f32, t.width as f32, t.height as f32, 0.0, 1.0);
        pass.set_scissor_rect(at, at, t.width, t.height);
        pass.set_pipeline(blit);
        pass.set_bind_group(0, &t.blit, &[]);
        pass.draw(0..3, 0..1);
        if let Some(p) = dissolve {
            self.show_past(&mut pass, p, scene, scale);
        }
        if let Some(s) = border.shadow.as_ref().filter(|_| at > 0) {
            let (w, h) = (t.width + 2 * at, t.height + 2 * at);
            pass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
            pass.set_scissor_rect(0, 0, w, h);
            pass.set_pipeline(&s.pipe);
            pass.set_bind_group(0, &s.bind, &[]);
            pass.draw(0..6, 0..4);
        }
    }

    /// Draws `scene` offscreen, the way a window would, and returns once that is done.
    /// Sizes are device pixels.
    pub fn render_offscreen(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
        scale: f32,
        clear: Color,
    ) -> Result<FrameStats, GpuError> {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.waits = false;
        self.draw(&mut enc, scene, width.max(1), height.max(1), scale, clear);
        self.gpu.queue.submit([enc.finish()]);
        self.wait()?;
        Ok(self.stats())
    }
    /// Draws everything in the next frame, and not only what has changed.
    pub fn forget_frame(&mut self) {
        self.look = None;
    }
    /// Frees the memory for the picture of the window, which can be large. For windows that
    /// cannot be seen. The next frame needs a little longer.
    pub fn release(&mut self) {
        (self.targets, self.glass_bind, self.past) = (None, None, None);
    }
    /// Has a finished picture of what `scene` takes the place of, if it does that softly.
    fn keep_past(&mut self, scene: &Scene, w: u32, h: u32, scale: f32) {
        let Some(b) = &scene.before else {
            self.past = None;
            return;
        };
        if self.past.as_ref().is_some_and(|p| Arc::ptr_eq(&p.of, &b.scene) && p.size == (w, h)) {
            return;
        }
        // Costs nothing if the last frame showed the same.
        let gpu = self.gpu.clone();
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.draw(&mut enc, &b.scene, w, h, scale, b.clear);
        // That may itself have been about to take the place of something.
        let texture = self.composed(&mut enc, &b.scene, w, h, scale);
        gpu.queue.submit([enc.finish()]);
        self.past = texture.map(|texture| {
            let view = texture.create_view(&Default::default());
            Past { of: b.scene.clone(), size: (w, h), view }
        });
    }
    /// A copy of the last frame with what is left of the past on top.
    fn composed(
        &self,
        enc: &mut wgpu::CommandEncoder,
        scene: &Scene,
        w: u32,
        h: u32,
        scale: f32,
    ) -> Option<wgpu::Texture> {
        use wgpu::TextureUsages as U;
        let t = self.targets.as_ref()?;
        let texture = self.texture("past", (w, h), 1, U::COPY_SRC | U::COPY_DST);
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        enc.copy_texture_to_texture(t.scene.as_image_copy(), texture.as_image_copy(), size);
        if scene.before.is_some() && self.past.is_some() {
            let pipe = self.gpu.pipes().dissolve_pipeline(&self.gpu.device, FORMAT);
            let view = texture.create_view(&Default::default());
            self.show_past(&mut begin(enc, "past", &view, wgpu::LoadOp::Load), &pipe, scene, scale);
        }
        Some(texture)
    }
    fn show_past(&self, pass: &mut wgpu::RenderPass<'_>, pipe: &wgpu::RenderPipeline, scene: &Scene, scale: f32) {
        let (Some(b), Some(p), Some(t)) = (&scene.before, &self.past, &self.targets) else { return };
        if !Arc::ptr_eq(&p.of, &b.scene) {
            return;
        }
        let wipe = b.wipe(p.size.0 as f32, p.size.1 as f32, scale);
        let device = &self.gpu.device;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wipe"),
            size: size_of_val(&wipe) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.gpu.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&wipe));
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dissolve"),
            layout: &self.gpu.pipes().dissolve_layout,
            entries: &[
                entry(0, wgpu::BindingResource::TextureView(&p.view)),
                entry(1, wgpu::BindingResource::TextureView(&t.scene_view)),
                entry(2, buffer.as_entire_binding()),
            ],
        });
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
    fn wait(&self) -> Result<(), GpuError> {
        let done = self.gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
        done.map(|_| ()).map_err(|e| GpuError::Surface(e.to_string()))
    }

    /// Draws all of `scene` offscreen and reads the pixels back. Sizes are device pixels.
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
        self.waits = true;
        self.forget_frame();
        self.keep_past(scene, width, height, scale);
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.draw(&mut enc, scene, width, height, scale, clear);
        let composed = scene.before.as_ref().and_then(|_| self.composed(&mut enc, scene, width, height, scale));
        self.gpu.queue.submit([enc.finish()]);
        self.read_back(composed.as_ref(), width, height, row as u32)
    }
    /// Reads `texture` or the last frame, whose rows take `row` bytes each when copied.
    pub(crate) fn read_back(
        &self,
        texture: Option<&wgpu::Texture>,
        width: u32,
        height: u32,
        row: u32,
    ) -> Result<Pixels, GpuError> {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: row as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        if let Some(t) = texture.or(self.targets.as_ref().map(|t| &t.scene)) {
            enc.copy_texture_to_buffer(
                t.as_image_copy(),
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
        self.wait()?;
        let mapped = slice.get_mapped_range().map_err(|e| GpuError::Surface(e.to_string()))?;
        let mut data = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height as usize {
            let at = y * row as usize;
            data.extend_from_slice(&mapped[at..at + width as usize * 4]);
        }
        Ok(Pixels { width, height, data })
    }

    /// Brings the offscreen target up to date.
    fn draw(&mut self, enc: &mut wgpu::CommandEncoder, scene: &Scene, w: u32, h: u32, scale: f32, clear: Color) {
        let start = Instant::now();
        self.added = (0, 0);
        self.record(enc, scene, w, h, scale, clear);
        self.preparing = start.elapsed();
    }
    fn record(&mut self, enc: &mut wgpu::CommandEncoder, scene: &Scene, w: u32, h: u32, scale: f32, clear: Color) {
        let gpu = self.gpu.clone();
        if self.targets.as_ref().is_none_or(|t| (t.width, t.height) != (w, h)) {
            self.targets = Some(self.make_targets(w, h));
            (self.glass_bind, self.look) = (None, None);
        }
        self.frames += 1;
        self.added.1 += self.pictures.prepare(&gpu.device, &gpu.queue, scene, scale, self.waits);
        std::mem::swap(&mut self.frame, &mut self.last);
        // Making room in the atlas moves glyphs, so start over afterwards.
        loop {
            self.frame.clear();
            match self.encode(scene, w, h, scale, clear) {
                Err(full) if self.atlas.make_room(&gpu, full) => {}
                _ => break,
            }
        }
        let added = self.atlas.end_frame(&gpu.queue);
        self.added = (added.0, self.added.1 + added.1);
        self.fit_pyramid();

        let window = rect(0.0, 0.0, w as f32, h as f32);
        let look = Look { size: (w, h), scale, clear, atlas: self.atlas.generation };
        let changed = match self.look.replace(look) {
            Some(l) if l == look => self.frame.compare(&self.last),
            _ => vec![window],
        };
        self.frame.plan(&changed, window, clear.to_array());
        let f = &self.frame;
        let Some(t) = self.targets.as_ref().filter(|_| !f.damage.is_empty()) else { return };

        self.quads.write(&gpu, &f.quads);
        self.glass_quads.write(&gpu, &f.glass_quads);
        let new_paints = self.paints.write(&gpu, &f.paints);
        let new_glasses = self.glasses.write(&gpu, &f.glasses);
        let new_shapes = self.shapes.write(&gpu, &f.shapes);
        let pyramid = t.pyramid.as_ref();
        gpu.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals {
                size: [w as f32, h as f32],
                atlas: [self.atlas.mask.size as f32, self.atlas.color.size as f32],
                scale,
                base: pyramid.map_or(0.0, |p| !p.sharp as u8 as f32),
                pyramid: pyramid.map_or([1.0; 2], |p| p.size),
            }),
        );
        use wgpu::BindingResource as R;
        let pipes = gpu.pipes();
        if new_paints || new_shapes || self.quad_bind.as_ref().is_none_or(|b| b.1 != self.atlas.generation) {
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("quad"),
                layout: &pipes.quad_layout,
                entries: &[
                    entry(0, self.globals.as_entire_binding()),
                    entry(1, self.paints.buffer.as_entire_binding()),
                    entry(2, R::TextureView(&self.atlas.mask.view)),
                    entry(3, R::TextureView(&self.atlas.color.view)),
                    entry(4, R::Sampler(&self.sampler)),
                    entry(5, self.shapes.buffer.as_entire_binding()),
                ],
            });
            self.quad_bind = Some((bind, self.atlas.generation));
        }
        if new_glasses || new_shapes || self.glass_bind.is_none() {
            // Glass over a single colour needs no texture, but the binding cannot be empty.
            let back = pyramid.map_or(&self.atlas.color.view, |p| &p.view);
            self.glass_bind = Some(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glass"),
                layout: &pipes.glass_layout,
                entries: &[
                    entry(0, self.globals.as_entire_binding()),
                    entry(1, self.glasses.buffer.as_entire_binding()),
                    entry(2, self.shapes.buffer.as_entire_binding()),
                    entry(3, R::Sampler(&self.sampler)),
                    entry(4, R::TextureView(back)),
                ],
            }));
        }
        let (Some((quad_bind, _)), Some(glass_bind)) = (&self.quad_bind, &self.glass_bind) else { return };

        let mut part = Rect::ZERO;
        let mut load = match f.clear {
            Some([r, g, b, a]) => {
                wgpu::LoadOp::Clear(wgpu::Color { r: r as f64, g: g as f64, b: b as f64, a: a as f64 })
            }
            None => wgpu::LoadOp::Load,
        };
        let mut ops = f.ops.iter().peekable();
        loop {
            {
                let mut pass = begin(enc, "scene", &t.scene_view, load);
                load = wgpu::LoadOp::Load;
                let within = |pass: &mut wgpu::RenderPass<'_>, r: Rect| {
                    pass.set_scissor_rect(r.x as u32, r.y as u32, r.w as u32, r.h as u32);
                };
                within(&mut pass, part);
                while let Some(op) = ops.next_if(|o| !matches!(o, Op::Capture(_))) {
                    let (range, image) = match op {
                        Op::Within(r) => {
                            part = *r;
                            within(&mut pass, part);
                            continue;
                        }
                        Op::Glass(range) => {
                            pass.set_pipeline(&pipes.glass);
                            pass.set_bind_group(0, glass_bind, &[]);
                            pass.set_vertex_buffer(0, self.glass_quads.buffer.slice(..));
                            pass.draw(0..4, range.clone());
                            continue;
                        }
                        Op::Erase(i) => {
                            pass.set_pipeline(pipes.erase(&gpu.device));
                            (*i..i + 1, None)
                        }
                        Op::Quads { range, image } => {
                            pass.set_pipeline(&pipes.quad);
                            (range.clone(), *image)
                        }
                        Op::Capture(_) => break,
                    };
                    pass.set_bind_group(0, quad_bind, &[]);
                    pass.set_bind_group(1, self.pictures.bind(image), &[]);
                    pass.set_vertex_buffer(0, self.quads.buffer.slice(..));
                    pass.draw(0..4, range);
                }
            }
            match (ops.next(), &t.pyramid) {
                (Some(Op::Capture(regions)), Some(p)) => self.capture(enc, t, p, regions),
                _ => break,
            }
        }
    }

    /// Blurs `regions` of the scene for the glass above them.
    fn capture(&self, enc: &mut wgpu::CommandEncoder, t: &Targets, p: &Pyramid, regions: &[Region]) {
        for r in regions.iter().filter(|r| r.sharp).map(|r| r.rect) {
            let origin = wgpu::Origin3d { x: r.x as u32, y: r.y as u32, z: 0 };
            let info = |texture| wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin,
                aspect: wgpu::TextureAspect::All,
            };
            enc.copy_texture_to_texture(
                info(&t.scene),
                info(&p.texture),
                wgpu::Extent3d { width: r.w as u32, height: r.h as u32, depth_or_array_layers: 1 },
            );
        }
        let levels = regions.iter().map(|r| r.levels).max().unwrap_or(0);
        for (level, (view, bind)) in (1..=levels).zip(&p.steps) {
            let k = (1u32 << level) as f32;
            let (lw, lh) = (p.size[0] / k, p.size[1] / k);
            let mut pass = begin(enc, "blur", view, wgpu::LoadOp::Load);
            pass.set_pipeline(&self.gpu.pipes().blur);
            pass.set_bind_group(0, bind, &[]);
            for r in regions.iter().filter(|r| r.levels >= level).map(|r| r.rect) {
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

    fn texture(
        &self,
        label: &str,
        (width, height): (u32, u32),
        levels: u32,
        copy: wgpu::TextureUsages,
    ) -> wgpu::Texture {
        use wgpu::TextureUsages as U;
        self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | copy,
            texture_binding_view_dimension: None,
            view_formats: &[],
        })
    }
    fn make_targets(&self, w: u32, h: u32) -> Targets {
        let scene = self.texture("scene", (w, h), 1, wgpu::TextureUsages::COPY_SRC);
        let scene_view = scene.create_view(&Default::default());
        let blit = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &self.gpu.pipes().blit_layout,
            entries: &[entry(0, wgpu::BindingResource::TextureView(&scene_view))],
        });
        Targets { width: w, height: h, scene, scene_view, blit, pyramid: None }
    }
    /// Makes sure that there is a pyramid with all levels if any glass needs one, and that it
    /// does not stay for ever.
    fn fit_pyramid(&mut self) {
        // For how many frames it may be larger than needed. It takes a while to make, but also
        // more memory than the window itself.
        const SPARE: u64 = 600;
        let backdrops = self.frame.items.iter().filter_map(|i| i.backdrop.as_ref());
        // Whether level 0 is needed, or `None` if nothing is.
        let sharp = backdrops.map(|b| b.region.sharp).reduce(|a, b| a || b);
        let Some(t) = &mut self.targets else { return };
        let has = t.pyramid.as_ref().map(|p| p.sharp);
        if has > sharp && self.frames - self.fitted < SPARE {
            return;
        }
        self.fitted = self.frames;
        if has == sharp {
            return;
        }
        t.pyramid = None;
        let p = self.targets.as_ref().zip(sharp).map(|(t, sharp)| self.make_pyramid(t, sharp));
        if let Some(t) = &mut self.targets {
            t.pyramid = p;
        }
        self.glass_bind = None;
        for b in self.last.items.iter_mut().filter_map(|i| i.backdrop.as_mut()) {
            b.kept = None;
        }
    }
    fn make_pyramid(&self, t: &Targets, sharp: bool) -> Pyramid {
        let device = &self.gpu.device;
        let (w, h) = (t.width, t.height);
        // Padding to a multiple of the coarsest texel keeps all levels aligned.
        let max = device.limits().max_texture_dimension_2d;
        let pad = 1 << (LEVELS - 1);
        let (pw, ph) = (w.next_multiple_of(pad).min(max), h.next_multiple_of(pad).min(max));
        let base = !sharp as u32;
        let texture = self.texture("pyramid", (pw >> base, ph >> base), LEVELS - base, wgpu::TextureUsages::COPY_DST);
        let level = |i: u32| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: i - base,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let steps = (1..LEVELS)
            .map(|i| {
                // The first step reads the scene itself, which has no padding.
                let (sw, sh) = if i == 1 { (w, h) } else { ((pw >> (i - 1)).max(1), (ph >> (i - 1)).max(1)) };
                let (sw, sh) = (sw as f32, sh as f32);
                let (tx, ty) = (1.0 / sw, 1.0 / sh);
                let src = (1u32 << (i - 1)) as f32;
                let limit = |full: u32, size: f32, t: f32| (full as f32 / src / size - 0.5 * t).max(0.5 * t);
                let data: [f32; 8] = [tx, ty, limit(w, sw, tx), limit(h, sh, ty), sw / 2.0, sh / 2.0, 0.0, 0.0];
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("blur step"),
                    size: size_of_val(&data) as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.gpu.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&data));
                let view = if i == 1 { &t.scene_view } else { &level(i - 1) };
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("blur step"),
                    layout: &self.gpu.pipes().blur_layout,
                    entries: &[
                        entry(0, buffer.as_entire_binding()),
                        entry(1, wgpu::BindingResource::TextureView(view)),
                        entry(2, wgpu::BindingResource::Sampler(&self.sampler)),
                    ],
                });
                (level(i), bind)
            })
            .collect();
        let view = texture.create_view(&Default::default());
        Pyramid { sharp, texture, view, size: [pw as f32, ph as f32], steps }
    }

    /// Converts the scene to instance data and a list of what is where.
    fn encode(&mut self, scene: &Scene, w: u32, h: u32, k: f32, clear: Color) -> Result<(), AtlasFull> {
        let window = rect(0.0, 0.0, w as f32, h as f32);
        let clear = [clear.r * clear.a, clear.g * clear.a, clear.b * clear.a, clear.a];
        for p in &scene.prims {
            let clip = clip_px(p.clip, window, k);
            if clip.rect.is_empty() {
                continue;
            }
            if matches!(p.kind, PrimKind::Glass(_) | PrimKind::EdgeBlur { .. }) {
                self.push_glass(p, clip, k, window, clear);
                continue;
            }
            let start = self.frame.quads.len();
            self.push_prim(p, clip.rect, k)?;
            self.round_clip(start, &clip);
            let quads = &self.frame.quads[start..];
            let bounds = quads.iter().fold(Rect::ZERO, |a, q| a.union(&unarr(q.bounds))).intersect(&clip.rect);
            if bounds.is_empty() {
                self.frame.quads.truncate(start);
                continue;
            }
            let solid = match &p.kind {
                PrimKind::Fill { rect: r, radii, paint: Paint::Solid(c) } if c.a >= 1.0 && p.opacity >= 1.0 => {
                    let radius = radii.to_array().into_iter().fold(0.0, f32::max) * k;
                    let rect = rect(r.x * k, r.y * k, r.w * k, r.h * k);
                    Some(Solid { rect, radius, clip, color: c.to_array() })
                }
                _ => None,
            };
            let image = if let PrimKind::Image { image, .. } = &p.kind { Some(image.0.id) } else { None };
            let kind = Kind::Quads { range: start as u32..self.frame.quads.len() as u32, image };
            self.frame.items.push(Item { kind, bounds, visible: bounds, solid, backdrop: None });
        }
        Ok(())
    }

    /// Clips the quads from `start` on to rounded corners. Most are nowhere near one, and
    /// the shader has less to do for those.
    fn round_clip(&mut self, start: usize, clip: &Clip) {
        if clip.rounds().next().is_none() {
            return;
        }
        let f = &mut self.frame;
        let near = |q: &Quad| !clip.holds(&unarr(q.bounds).intersect(&clip.rect));
        let radius = if f.quads[start..].iter().any(near) { radius(f, clip) } else { 0.0 };
        f.quads[start..].iter_mut().filter(|q| near(q)).for_each(|q| q.misc[1] = radius);
    }

    fn push_glass(&mut self, p: &Prim, clip: Clip, k: f32, window: Rect, clear: [f32; 4]) {
        let f = &mut self.frame;
        let px = |r: Rect| rect(r.x * k, r.y * k, r.w * k, r.h * k);
        // The body, how far it extends beyond that to flow into its neighbours, the shadow
        // and the blur.
        let (body, merge, shadow, blur, mut data) = match &p.kind {
            PrimKind::Glass(gl) => {
                let (s, cover) = gl.style.emerging(gl.opacity * p.opacity);
                let first = f.shapes.len() as u32;
                let (center, magnify) = (gl.bounds().center(), gl.magnify.max(0.1));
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
                    f: [center.x * k, center.y * k, 1.0 / magnify, 0.0],
                    // Light glass still needs some to smooth what its rim squeezes together.
                    e: [first, gl.shapes.len() as u32, 0, (lod(s.blur * k).ceil() as u32).max(RIM_LEVELS)],
                    ..Zeroable::zeroed()
                };
                let shadow = if s.shadow.a > 0.0 { s.shadow_blur * 3.0 + s.shadow_y.abs() } else { 0.0 };
                (gl.bounds(), gl.merge * 0.25, shadow, s.blur, data)
            }
            PrimKind::EdgeBlur { rect: r, edge, sigma, tint } => {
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
                    f: arr(px(*r)),
                    ..Zeroable::zeroed()
                };
                (*r, 0.0, 0.0, *sigma, data)
            }
            _ => return,
        };
        let edge = data.e[2] == 1;
        // The edge of a fade is sharp, but glass is smoothed over one more pixel.
        let own = if edge { px(body) } else { px(body.expand(shadow + merge + 1.0)).expand(1.0) };
        let bounds = own.intersect(&clip.rect.expand(1.0));
        let seen = p.clip.map_or(body.expand(merge), |c| body.expand(merge).intersect(&c.rect));
        // Refraction only ever looks inwards, so just the blur reaches outside, and a lens that
        // makes things smaller.
        let less = if let PrimKind::Glass(g) = &p.kind { (1.0 / g.magnify.max(0.1) - 1.0).max(0.0) / 2.0 } else { 0.0 };
        let wide = seen.expand_xy(body.w * less, body.h * less);
        let reach = px(wide).expand((blur * 3.0 + 2.0) * k).intersect(&window);
        let mut backdrop = None;
        if let Some(c) = f.flat(&reach, clear) {
            data.a[0] = -1.0;
            data.flat = c;
        } else if !reach.is_empty() {
            let core = body.expand(merge + blur).expand_xy(body.w * less, body.h * less);
            let core = px(p.clip.map_or(core, |c| core.intersect(&c.rect)));
            // Align to blur texels so that partly covered ones are never sampled.
            let a = 32.0;
            let region = Rect::from_points(
                pt((reach.x / a).floor() * a, (reach.y / a).floor() * a),
                pt((reach.right() / a).ceil() * a, (reach.bottom() / a).ceil() * a),
            )
            .intersect(&window);
            // The faint end of a fade is hardly blurred.
            let levels = if edge { data.a[0].ceil() as u32 } else { data.e[3] };
            let region = Region { rect: region, levels, sharp: edge || data.a[0] < 1.0 };
            backdrop = Some(Backdrop { body: px(seen).expand(1.0), core, reach, region, kept: None });
        }
        let i = f.glasses.len() as u32;
        f.glasses.push(data);
        let round = if clip.holds(&bounds.intersect(&clip.rect)) { 0.0 } else { radius(f, &clip) };
        let misc = [round, i as f32, 0.0, 0.0];
        f.glass_quads.push(GlassQuad { bounds: arr(bounds), clip: ltrb(clip.rect), misc });
        let visible = px(body).intersect(&clip.rect);
        f.items.push(Item { kind: Kind::Glass(i), bounds, visible, solid: None, backdrop });
    }

    fn push_prim(&mut self, p: &Prim, clip: Rect, k: f32) -> Result<(), AtlasFull> {
        let base = Quad { clip: ltrb(clip), misc: [0.0, 0.0, p.opacity, -1.0], ..Zeroable::zeroed() };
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
                self.frame.quads.push(q);
            }
            PrimKind::Stroke { rect: r, radii, width, paint } => {
                let mut q = shaped(*r, *radii);
                q.misc[0] = 1.0;
                q.params[0] = width * k;
                self.set_paint(&mut q, paint);
                self.push_ring(q, width * k);
            }
            PrimKind::Shadow { rect: r, radii, sigma, offset, color, knockout } => {
                let mut q = shaped(*r, *radii);
                let b = r.translate(*offset).expand(sigma * 3.0);
                q.bounds = [b.x * k, b.y * k, b.w * k, b.h * k];
                q.misc[0] = 2.0;
                q.color = color.to_array();
                q.params = [sigma * k, offset.x * k, offset.y * k, *knockout as u8 as f32];
                if *knockout {
                    self.push_ring(q, 0.0);
                } else {
                    self.frame.quads.push(q);
                }
            }
            PrimKind::Arc { center, radius, width, start, sweep, paint } => {
                let side = (radius + width) * 2.0;
                let r = Rect::from_center_size(*center, crate::Size::square(side));
                let mut q = shaped(r, Corners::ZERO);
                q.misc[0] = 6.0;
                q.params = [radius * k, width * k, start + sweep / 2.0, (sweep.abs() / 2.0).min(std::f32::consts::PI)];
                self.set_paint(&mut q, paint);
                self.frame.quads.push(q);
            }
            PrimKind::Line { a, b, width, color } => {
                let r = Rect::from_points(*a, *b).expand(*width);
                let mut q = shaped(r, Corners::ZERO);
                q.misc[0] = 7.0;
                q.radii = [width * k; 4];
                q.color = color.to_array();
                q.params = [a.x * k, a.y * k, b.x * k, b.y * k];
                self.frame.quads.push(q);
            }
            PrimKind::Mesh { rect: r, radii, paint, time } => {
                let mut q = shaped(*r, *radii);
                q.misc[0] = 8.0;
                q.params[0] = *time;
                self.set_paint(&mut q, paint);
                self.frame.quads.push(q);
            }
            PrimKind::Image { image, rect: r, radii, uv } => {
                let Some(s) = self.pictures.sampling(image, uv.w / (r.w * k), uv.h / (r.h * k)) else { return Ok(()) };
                let mut q = shaped(*r, *radii);
                q.misc[0] = 5.0;
                // The quad is one pixel larger on each side than the picture.
                let (px, py) = (uv.w / (r.w * k), uv.h / (r.h * k));
                q.uv = [uv.x - px, uv.y - py, uv.w + 2.0 * px, uv.h + 2.0 * py];
                // The shader has no use for the second one, but a new version has to be drawn.
                (q.params[0], q.params[1]) = (s.lod, s.version);
                self.frame.quads.push(q);
            }
            PrimKind::Icon { data, rect: r, rest, color } => {
                // While an icon is being scaled, its bitmap is stretched.
                let near = is_near(r.w / rest.w);
                let (drawn, scale) = if near { (rest.w, r.w / rest.w) } else { (r.w, 1.0) };
                let size = (drawn * k * 4.0).round() / 4.0;
                if let Some(e) = self.atlas.icon(data, size)? {
                    let snap = |v: f32, rest: f32| {
                        if near { v * k + sharpen(rest * k, 1.0, scale) } else { (v * k).round() }
                    };
                    let x = snap(r.x, rest.x) + e.left as f32 * scale;
                    let y = snap(r.y, rest.y) + e.top as f32 * scale;
                    self.push_entry(base, e, rect(x, y, e.w as f32 * scale, e.h as f32 * scale), *color);
                }
            }
            PrimKind::Text { layout, origin, rest, scale, color } => {
                self.push_text(base, layout.parley(), (*origin, *rest), *scale, *color, k, clip)?
            }
            PrimKind::Glass(_) | PrimKind::EdgeBlur { .. } => {}
        }
        Ok(())
    }

    /// Adds a shape that is empty further inside than `width`. The empty part of a large one
    /// is left out, or a hairline around the window would touch every pixel in it.
    fn push_ring(&mut self, q: Quad, width: f32) {
        let ([cx, cy, w, h], out) = (q.shape, unarr(q.bounds));
        // A rounded corner reaches in by 0.3 of its radius.
        let inset = width + 1.0 + 0.3 * q.radii.into_iter().fold(0.0, f32::max);
        let hole = Rect::from_points(
            pt((cx - w + inset).ceil(), (cy - h + inset).ceil()),
            pt((cx + w - inset).floor(), (cy + h - inset).floor()),
        );
        if w.min(h) < inset + 16.0 || !out.contains_rect(&hole) {
            self.frame.quads.push(q);
            return;
        }
        for bounds in [
            [out.x, out.y, out.w, hole.y - out.y],
            [out.x, hole.y, hole.x - out.x, hole.h],
            [hole.right(), hole.y, out.right() - hole.right(), hole.h],
            [out.x, hole.bottom(), out.w, out.bottom() - hole.bottom()],
        ] {
            self.frame.quads.push(Quad { bounds, ..q });
        }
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
        self.frame.quads.push(q);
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
        let still = !near && (stretch - 1.0).abs() < 1.0e-4;
        for line in layout.lines() {
            let m = line.metrics();
            let top = (origin.y + m.block_min_coord * scale) * k;
            let bottom = (origin.y + m.block_max_coord * scale) * k;
            let slack = bottom - top;
            if bottom + slack < visible.y || top - slack > visible.bottom() {
                continue;
            }
            // A line below or through words does not go on along the space where the text wraps.
            let hangs = m.hanging_advance;
            let (from, to) = (m.offset, m.offset + m.advance);
            let (from, to) = if layout.is_rtl() { (from + hangs, to) } else { (from, to - hangs) };
            // Neither does it jump where the font changes, such as at a space between Hebrew words.
            let (mut under, mut low, mut thick) = (Vec::new(), f32::INFINITY, 0.0f32);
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
                    let Some(e) = self.atlas.glyph(key, font.data.data())? else { continue };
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
                let (x0, x1) = (run.offset().max(from), (run.offset() + run.advance()).min(to));
                if x1 <= x0 {
                    continue;
                }
                if let Some(d) = &style.underline {
                    under.push((x0, x1, color));
                    low = low.min(d.offset.unwrap_or(fm.underline_offset));
                    thick = thick.max(d.size.unwrap_or(fm.underline_size));
                }
                if let Some(d) = &style.strikethrough {
                    let up = d.offset.unwrap_or(fm.strikethrough_offset);
                    let t = d.size.unwrap_or(fm.strikethrough_size);
                    self.push_rule(base, origin, (x0, x1, run.baseline() - up, t), (scale, k), color);
                }
            }
            for (x0, x1, color) in under {
                self.push_rule(base, origin, (x0, x1, m.baseline - low, thick), (scale, k), color);
            }
        }
        Ok(())
    }

    /// A line along text, on whole pixels.
    fn push_rule(
        &mut self,
        base: Quad,
        origin: Point,
        (x0, x1, y, thickness): (f32, f32, f32, f32),
        (scale, k): (f32, f32),
        color: Color,
    ) {
        let t = (thickness * scale * k).max(1.0).round();
        let y = ((origin.y + y * scale) * k).round();
        let b = rect((origin.x + x0 * scale) * k, y, (x1 - x0) * scale * k, t);
        let c0 = b.center();
        self.frame.quads.push(Quad {
            bounds: arr(b.expand(1.0)),
            shape: [c0.x, c0.y, b.w / 2.0, b.h / 2.0],
            color: color.to_array(),
            ..base
        });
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
fn unarr([x, y, w, h]: [f32; 4]) -> Rect {
    rect(x, y, w, h)
}
fn ltrb(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.right(), r.bottom()]
}
fn clip_px(c: Option<Clip>, window: Rect, k: f32) -> Clip {
    let Some(c) = c else { return Clip::new(window) };
    // Whole pixels keep the edges of scrolling areas crisp.
    let p = |v: f32| (v * k).round();
    let px = |r: Rect| Rect::from_points(pt(p(r.x), p(r.y)), pt(p(r.right()), p(r.bottom())));
    Clip {
        rect: px(c.rect).intersect(&window),
        // These keep their full shape to stay round.
        rounds: c.rounds.map(|r| Round { rect: px(r.rect), radius: r.radius * k }),
    }
}
/// What tells the shader about the corners of `clip`, as described at [`Quad`].
fn radius(f: &mut Frame, clip: &Clip) -> f32 {
    let mut rounds = clip.rounds();
    match (rounds.next(), rounds.next()) {
        (None, _) => 0.0,
        (Some(r), None) if r.rect == clip.rect => r.radius,
        _ => f.add_clip(clip),
    }
}

/// The pyramid level whose blur is closest to a Gaussian of `sigma` device pixels.
fn lod(sigma: f32) -> f32 {
    if sigma <= 0.3 {
        return 0.0;
    }
    (sigma / 0.95).log2().clamp(0.05, (LEVELS - 1) as f32)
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
    use crate::{Glass, GlassStyle, Image};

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
    fn what_stays_visible_is_not_drawn_again_when_room_is_made() {
        let gpu = Gpu::headless().unwrap();
        let (mut r, mut other) = (Renderer::new(&gpu), Renderer::new(&gpu));
        let mut t = crate::TextSystem::new();
        let mut line = |s: &mut Scene, text: &str, size: f32, y: f32| {
            s.text(&t.layout(text, &crate::TextStyle::new(size, 400.0), Default::default()), pt(4.0, y), Color::BLACK);
        };
        let (mut moved, mut most) = (0, 0);
        for i in 0..400 {
            let mut s = Scene::new();
            for n in 0..6 {
                line(&mut s, "The quick brown fox jumps over the lazy dog", 20.0 + n as f32, 30.0 * n as f32);
            }
            let icon = crate::Icon { name: "corner", path: "M4 4h16v16z", view_box: 24 };
            s.icon(icon, rect(300.0, 180.0, 24.0, 24.0), 2.0, Color::BLACK);
            line(&mut s, "abcdef", 30.0 + i as f32 * 0.1, 180.0);
            let before = r.atlas.generation;
            let picture = r.render_to_image(&s, 600, 240, 1.0, Color::WHITE).unwrap();
            if r.atlas.generation == before {
                most = most.max(if i > 0 { r.stats().rasterized } else { 0 });
                continue;
            }
            moved += 1;
            assert!(r.stats().rasterized <= most, "{:?}", r.stats());
            other.forget_frame();
            let fresh = other.render_to_image(&s, 600, 240, 1.0, Color::WHITE).unwrap();
            // Some cards round a little differently in another place of the atlas.
            let shades = picture.data.iter().zip(&fresh.data).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(shades <= Some(2), "it looks different after moving, by {shades:?} shades");
        }
        assert!(moved > 0 && r.atlas.mask.size == 1024);
    }

    /// Everything an app can put on the screen, at random places. Glass is always there.
    fn anything(rng: &mut impl FnMut(f32) -> f32, image: &Image, text: &Arc<crate::TextLayout>) -> Scene {
        let mut s = Scene::new();
        let r = rect(rng(500.0) - 50.0, rng(400.0) - 50.0, 10.0 + rng(200.0), 10.0 + rng(150.0));
        let color = Color::rgba(rng(1.0), rng(1.0), rng(1.0), if rng(2.0) < 1.0 { 1.0 } else { rng(1.0) });
        let radius = if rng(2.0) < 1.0 { 0.0 } else { rng(40.0) };
        let clips = (rng(8.0) as usize).saturating_sub(5);
        for _ in 0..clips {
            s.push_clip(rect(rng(200.0), rng(100.0), 100.0 + rng(300.0), 100.0 + rng(300.0)), rng(60.0));
        }
        match rng(12.0) as u32 {
            0 | 1 => s.fill(r, radius, color),
            2 => s.fill(r, radius, Gradient::diagonal(&[color, Color::WHITE, Color::BLACK])),
            3 => s.stroke(r, radius, 1.0 + rng(8.0), color),
            4 => s.shadow(r, radius, 1.0 + rng(20.0), pt(0.0, rng(10.0)), color, rng(2.0) < 1.0),
            5 => s.line(r.origin(), pt(r.right(), r.bottom()), 3.0, color),
            6 => s.image(image, r, radius, crate::ContentMode::Fill),
            7 | 8 => s.text(text, r.origin(), color),
            9 => s.edge_blur(r, [Edge::Top, Edge::Left][rng(2.0) as usize], 1.0 + rng(12.0), color),
            _ => {
                let style = [GlassStyle::LIGHT, GlassStyle::DARK, GlassStyle::CLEAR][rng(3.0) as usize];
                s.glass(Glass::new(r, radius, style));
            }
        }
        for _ in 0..clips {
            s.pop_clip();
        }
        s
    }

    #[test]
    fn drawing_only_what_has_changed_looks_like_drawing_everything() {
        let gpu = Gpu::headless().unwrap();
        let mut state = 7u32;
        let mut rng = |max: f32| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as f32 / (1u32 << 24) as f32 * max
        };
        let style = crate::TextStyle::new(18.0, 400.0);
        let text = crate::TextSystem::new().layout("Some words to draw", &style, Default::default());
        let image =
            Image::from_rgba(2, 2, vec![200, 0, 0, 255, 0, 200, 0, 255, 0, 0, 200, 255, 90, 90, 90, 100]).unwrap();
        let (mut part, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
        let (mut saved, mut steps, mut apart) = (0, 0, 0);
        for round in 0..24 {
            let scale = 1.0 + (round % 3) as f32 * 0.5;
            let clear = if round % 4 == 0 { Color::rgba(0.2, 0.4, 0.6, 0.5) } else { Color::WHITE };
            let (w, h) = ((400.0 * scale) as u32, (300.0 * scale) as u32);
            let mut things: Vec<Scene> = (0..16).map(|_| anything(&mut rng, &image, &text)).collect();
            for step in 0..12 {
                for _ in 0..1 + rng(3.0) as usize {
                    let at = rng(things.len() as f32) as usize;
                    match rng(5.0) as u32 {
                        0 => drop(things.remove(at)),
                        1 => things.insert(at, anything(&mut rng, &image, &text)),
                        2 | 3 => things[at] = anything(&mut rng, &image, &text),
                        _ => {}
                    }
                }
                let mut scene = Scene::new();
                scene.prims.extend(things.iter().flat_map(|s| s.prims.clone()));
                let cost = part.render_offscreen(&scene, w, h, scale, clear).unwrap().shaded;
                let a = part.read_back(None, w, h, (w * 4).next_multiple_of(256)).unwrap();
                let b = whole.render_to_image(&scene, w, h, scale, clear).unwrap();
                let (all, far) = a.data.iter().zip(&b.data).fold((0, 0), |(n, m), (x, y)| {
                    let d = x.abs_diff(*y);
                    (n + (d > 3) as usize, m.max(d))
                });
                // Content at the faint outer reach of the blur may or may not be in a capture.
                assert!(all < 200 && far < 10, "round {round}, step {step}: {all} values differ, by up to {far}");
                saved += (cost * 2 < whole.stats().shaded) as usize;
                steps += 1;
                apart += (part.frame.damage.len() > 1) as usize;
            }
        }
        assert!(apart > 5, "only {apart} of {steps} frames changed in several places");
        assert!(saved * 3 > steps, "only {saved} of {steps} frames were cheaper");
    }

    #[test]
    fn small_changes_far_apart_do_not_redraw_what_is_between_them() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        let mut draw = |t: f32| {
            let mut s = Scene::new();
            for at in [pt(10.0, 10.0), pt(900.0, 20.0), pt(500.0, 600.0)] {
                s.fill(rect(at.x + t, at.y, 20.0, 20.0), 10.0, Color::BLACK);
            }
            r.render_offscreen(&s, 1000, 700, 1.0, Color::WHITE).unwrap()
        };
        draw(0.0);
        let s = draw(5.0);
        assert!(s.passes == 1 && s.shaded < 5000, "{s:?}");
    }

    #[test]
    fn what_blurs_the_backdrop_goes_when_no_glass_has_needed_it_for_a_while() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        let mut draw = |style: Option<GlassStyle>, n: usize| {
            let mut s = Scene::new();
            s.fill(rect(0.0, 0.0, 50.0, 100.0), 0.0, Color::BLACK);
            if let Some(style) = style {
                s.glass(Glass::new(rect(20.0, 20.0, 60.0, 60.0), 20.0, style));
            }
            for _ in 0..n {
                r.render_offscreen(&s, 100, 100, 1.0, Color::WHITE).unwrap();
            }
            r.targets.as_ref().and_then(|t| t.pyramid.as_ref()).map(|p| p.sharp)
        };
        let (light, clear) = (GlassStyle::LIGHT, GlassStyle { blur: 0.0, ..GlassStyle::CLEAR });
        assert_eq!(draw(Some(light), 1), Some(false));
        assert_eq!(draw(Some(clear), 1), Some(true));
        assert_eq!(draw(Some(light), 10), Some(true), "it may soon be needed again");
        assert_eq!(draw(Some(light), 600), Some(false));
        assert_eq!(draw(None, 700), None);
        assert_eq!(draw(Some(light), 1), Some(false));
    }

    #[test]
    fn everything_stays_inside_all_the_rounded_clips_around_it() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        let image = Image::from_rgba(1, 1, vec![0, 0, 0, 255]).unwrap();
        let style = crate::TextStyle::new(60.0, 900.0);
        let text = crate::TextSystem::new().layout("MMMMMMM\nMMMMMMM\nMMMMMMM", &style, Default::default());
        // The inner area reaches out of the outer one at the top and the left.
        let (outer, inner) = (rect(20.0, 20.0, 160.0, 160.0), rect(-20.0, 10.0, 180.0, 150.0));
        let all = rect(-50.0, -50.0, 300.0, 300.0);
        let mut dark = GlassStyle::DARK;
        dark.tint = Color::BLACK;
        type Draw<'a> = &'a dyn Fn(&mut Scene);
        let kinds: [(&str, Draw); 5] = [
            ("fill", &|s| s.fill(all, 0.0, Color::BLACK)),
            ("gradient", &|s| s.fill(all, 0.0, Gradient::vertical(&[Color::BLACK, Color::BLACK]))),
            ("image", &|s| s.image(&image, all, 0.0, crate::ContentMode::Fill)),
            ("glass", &|s| s.glass(Glass::new(all, 0.0, dark))),
            ("text", &|s| s.text(&text, pt(-10.0, -10.0), Color::BLACK)),
        ];
        for k in [1.0, 1.5] {
            let side = (200.0 * k) as u32;
            let mut draw = |f: Draw, clips: &[(Rect, f32)]| {
                let mut s = Scene::new();
                clips.iter().for_each(|c| s.push_clip(c.0, c.1));
                f(&mut s);
                r.render_to_image(&s, side, side, k, Color::WHITE).unwrap()
            };
            for (name, f) in kinds {
                let both = draw(f, &[(outer, 40.0), (inner, 30.0)]);
                let alone = [draw(f, &[(outer, 40.0)]), draw(f, &[(inner, 30.0)])];
                for (x, y) in (0..side).flat_map(|y| (0..side).map(move |x| (x, y))) {
                    let want = alone[0].get(x, y)[0].max(alone[1].get(x, y)[0]);
                    let got = both.get(x, y)[0];
                    // Edges that cross are a little darker or lighter at the crossing.
                    let edges = alone.iter().all(|a| !matches!(a.get(x, y)[0], 0..5 | 251..));
                    assert!(got.abs_diff(want) < if edges { 130 } else { 5 }, "{name} at {x} {y}: {got}, not {want}");
                }
            }
        }
    }

    #[test]
    fn the_rim_of_glass_does_not_flicker_over_fine_detail() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        for k in [1.0, 1.25, 1.5, 2.0] {
            let mut draw = |offset: f32| {
                let mut s = Scene::new();
                for i in 0..60 {
                    s.fill(rect(i as f32 * 5.0 + offset, 0.0, 2.0, 160.0), 0.0, Color::BLACK);
                }
                let plain = GlassStyle { edge: 0.0, rim: 0.0, ..GlassStyle::CLEAR };
                s.glass(Glass::new(rect(40.0, 20.0, 100.0, 120.0), 20.0, plain));
                r.render_to_image(&s, (200.0 * k) as u32, (160.0 * k) as u32, k, Color::WHITE).unwrap()
            };
            let (a, b) = (draw(0.0), draw(2.5));
            // The pixels next to the left and right edges, clear of the anti-aliased one.
            for x in [(40.0 * k) as u32 + 1, (140.0 * k) as u32 - 2] {
                let (p, q) = (a.get(x, a.height / 2), b.get(x, a.height / 2));
                let colour = p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap();
                assert!(colour < 100, "{p:?} at {x}, scale {k}");
                assert!((0..3).all(|c| p[c].abs_diff(q[c]) < 100), "{p:?} turns into {q:?} at {x}, scale {k}");
            }
        }
    }

    #[test]
    fn a_lens_changes_the_size_of_what_is_behind_it() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        for k in [1.0, 2.0] {
            let mut width = |magnify: f32| {
                let mut s = Scene::new();
                s.fill(rect(90.0, 0.0, 20.0, 100.0), 0.0, Color::BLACK);
                let clear = GlassStyle { blur: 0.0, tint: Color::TRANSPARENT, ..GlassStyle::CLEAR };
                let lens = Glass::new(rect(40.0, 10.0, 120.0, 80.0), 20.0, clear);
                s.glass(lens.magnify(magnify));
                let p = r.render_to_image(&s, (200.0 * k) as u32, (100.0 * k) as u32, k, Color::WHITE).unwrap();
                let row = (60.0 * k) as u32..(140.0 * k) as u32;
                row.filter(|x| p.get(*x, p.height / 2)[0] < 128).count() as f32 / k
            };
            assert_eq!((width(1.0), width(1.5), width(0.5)), (20.0, 30.0, 10.0));
        }
    }

    #[test]
    fn a_lens_sees_what_is_around_it() {
        // Only where its own edges end is there anything, which it brings into view.
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        let mut s = Scene::new();
        s.fill(rect(20.0, 0.0, 15.0, 100.0), 0.0, Color::BLACK);
        let clear = GlassStyle { blur: 0.0, thickness: 0.0, tint: Color::TRANSPARENT, ..GlassStyle::CLEAR };
        s.glass(Glass::new(rect(40.0, 10.0, 120.0, 80.0), 20.0, clear).magnify(0.5));
        let p = r.render_to_image(&s, 200, 100, 1.0, Color::WHITE).unwrap();
        assert!(p.get(64, 50)[0] < 20 && p.get(75, 50)[0] > 200);
    }

    #[test]
    fn glass_that_has_merged_shows_no_seam() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        let mut s = Scene::new();
        let shape = |x| crate::GlassShape { rect: rect(x, 20.0, 40.0, 40.0), radii: 20.0.into() };
        s.glass(Glass::merged(vec![shape(20.0), shape(66.0)], 24.0, GlassStyle::DARK));
        let p = r.render_to_image(&s, 252, 160, 2.0, Color::hex(0x302040)).unwrap();
        for (x, y) in (100..150).flat_map(|x| (76..84).map(move |y| (x, y))) {
            let (a, b) = (p.get(x, y), p.get(x + 1, y));
            assert!((0..3).all(|c| a[c].abs_diff(b[c]) <= 2), "{a:?} next to {b:?} at {x} {y}");
        }
    }

    #[test]
    fn faint_gradients_have_no_bands_even_when_blurred_or_faded() {
        let mut r = Renderer::new(&Gpu::headless().unwrap());
        let (from, to) = (Color::hex(0x202020), Color::hex(0x2a2a2a));
        type Draw<'a> = &'a dyn Fn(&mut Scene);
        let all = rect(0.0, 0.0, 200.0, 200.0);
        let kinds: [(&str, Draw); 2] = [
            ("blurred", &|s| {
                s.fill(all, 0.0, Gradient::vertical(&[from, to]));
                s.edge_blur(all, Edge::Top, 8.0, to);
            }),
            ("faded", &|s| s.fill(all, 0.0, Gradient::vertical(&[Color::white(0.0), Color::white(0.05)]))),
        ];
        for (name, f) in kinds {
            let mut s = Scene::new();
            f(&mut s);
            let p = r.render_to_image(&s, 200, 200, 1.0, from).unwrap();
            // In a band, all of a row has the same colour, and so has the next.
            let even = |y: u32| (1..200).all(|x| p.get(x, y) == p.get(0, y));
            let widest = (0..200).fold((0, 0), |(now, most), y| {
                let now = if even(y) { now + 1 } else { 0 };
                (now, now.max(most))
            });
            assert!(widest.1 <= 4, "{name}: a band of {} rows", widest.1);
        }
    }

    #[test]
    fn a_window_casts_a_soft_shadow_into_its_margin() {
        let gpu = Gpu::headless().unwrap();
        let mut r = Renderer::new(&gpu);
        let blit = gpu.pipes().blit_pipeline(&gpu.device, FORMAT);
        for (k, name) in [(1.0, "window-shadow"), (2.0, "window-shadow-2x")] {
            let px = |v: f32| (v * k) as u32;
            let (w, h, m) = (px(300.0), px(200.0), px(40.0));
            let mut s = Scene::new();
            let own = rect(0.0, 0.0, 300.0, 200.0);
            // Half see-through, so that a shadow beneath it would show.
            s.fill(own, 14.0, Color::rgba(1.0, 1.0, 1.0, 0.5));
            r.render_offscreen(&s, w, h, k, Color::TRANSPARENT).unwrap();
            let size = (w + 2 * m, h + 2 * m);
            let shot = |strength: f32| {
                let mut b = Border { margin: m, shadow: None };
                b.set_shadow(&gpu, FORMAT, size, 14.0, k, strength);
                let t = r.texture("window", size, 1, wgpu::TextureUsages::COPY_SRC);
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                r.present(&mut enc, &t.create_view(&Default::default()), (&s, k), &blit, None, &b);
                gpu.queue.submit([enc.finish()]);
                r.read_back(Some(&t), size.0, size.1, (size.0 * 4).next_multiple_of(256)).unwrap()
            };
            let (none, idle, active) = (shot(0.0), shot(0.5), shot(1.0));
            active.save_png(format!("../../out/{name}.png")).unwrap();
            let (right, bottom, middle) = (size.0 - 1, size.1 - 1, size.0 / 2);
            for i in 0..size.0 {
                assert_eq!((active.get(i, 0), active.get(i, bottom)), ([0; 4], [0; 4]), "cut off at {i}");
            }
            for i in 0..size.1 {
                assert_eq!((active.get(0, i), active.get(right, i)), ([0; 4], [0; 4]), "cut off at {i}");
            }
            // Down from the lower edge it only ever gets fainter.
            let below = |p: &Pixels| (m + h..size.1).map(|y| p.get(middle, y)[3]).collect::<Vec<_>>();
            assert!(below(&active)[0] > 80 && below(&active).windows(2).all(|p| p[1] <= p[0] + 1));
            assert!(below(&idle)[px(5.0) as usize] < below(&active)[px(5.0) as usize] * 2 / 3);
            assert!(below(&active)[px(8.0) as usize] > active.get(middle, m - px(8.0))[3], "it falls down");
            for (x, y) in (m..m + w).flat_map(|x| (m..m + h).map(move |y| (x, y))) {
                let (a, n) = (active.get(x, y), none.get(x, y));
                assert!(n[3] < 128 || a == n, "nothing falls on the window itself: {a:?} at {x} {y}");
                // It goes on behind round corners.
                let beyond = active.get(x, if y < size.1 / 2 { m - 1 } else { m + h })[3];
                assert!(a[3] >= n[3] && a[3] + 2 >= beyond, "{a:?} within {beyond} at {x} {y}");
            }
        }
    }

    #[test]
    fn images_that_are_too_large_are_an_error() {
        let gpu = Gpu::headless().unwrap();
        let mut r = Renderer::new(&gpu);
        let max = gpu.device.limits().max_texture_dimension_2d;
        assert!(r.render_to_image(&Scene::new(), max + 1, 1, 1.0, Color::WHITE).is_err());
        assert!(r.render_to_image(&Scene::new(), max, 1, 1.0, Color::WHITE).is_ok());
    }

    /// Names that begin like that are reserved in OpenGL, where nothing would be drawn at all.
    #[test]
    fn shaders_have_no_names_that_begin_with_gl() {
        for source in [
            include_str!("shaders/round.wgsl"),
            include_str!("shaders/common.wgsl"),
            include_str!("shaders/quad.wgsl"),
            include_str!("shaders/glass.wgsl"),
            include_str!("shaders/blur.wgsl"),
            include_str!("shaders/blit.wgsl"),
            include_str!("shaders/dissolve.wgsl"),
            include_str!("shaders/shadow.wgsl"),
        ] {
            let mut words = source.split(|c: char| !c.is_alphanumeric() && c != '_');
            // A number is added to names that are used twice, which makes `gl` one of them.
            assert_eq!(words.find(|w| *w == "gl" || w.starts_with("gl_")), None);
        }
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
