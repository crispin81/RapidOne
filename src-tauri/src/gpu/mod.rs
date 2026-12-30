//! The render engine on the GPU (wgpu: Metal on a Mac, Vulkan on Linux, DirectX 12 or Vulkan on
//! Windows). The same per-pixel steps as the CPU engine (`pipeline::render_core_q` and the display
//! tools in `tools`), as compute shaders (`shaders/`), each named after the Rust function it mirrors.
//! Every table and fitted number reaches the shaders as data from the same Rust source (`params`).
//!
//! The CPU engine stays the reference and the complete fallback: `render` returns None whenever the
//! GPU can't do a render (no usable GPU, an error, a setting it doesn't cover yet), and the caller
//! renders it on the CPU. The Render setting (`set_mode`): Auto (the GPU if usable, else the CPU),
//! GPU (the same, but a fall back is reported in `status`), CPU. Until the app sets it, renders stay
//! on the CPU, so tests and the measuring tools are unchanged.
//!
//! GPU memory is let go when the engine has been idle a while (`IDLE_BUFFERS`, `IDLE_DEVICE`), so it
//! never sits on memory Remove's or Retouch's models want.

pub mod check;
mod definition;
mod detail;
mod params;

use crate::pipeline::{Frame, RenderSettings, SceneImage, ToneCurve, ToneMap, Tuning};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where renders run (the Render setting).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RenderMode {
    /// The GPU if there is a usable one, else the CPU.
    Auto,
    /// The GPU; when it can't, the CPU (and `status` says so).
    Gpu,
    Cpu,
}

static MODE: AtomicU8 = AtomicU8::new(2);

pub fn set_mode(mode: RenderMode) {
    MODE.store(
        match mode {
            RenderMode::Auto => 0,
            RenderMode::Gpu => 1,
            RenderMode::Cpu => 2,
        },
        Ordering::Relaxed,
    );
    if mode == RenderMode::Cpu {
        // The device itself goes when idle (`IDLE_DEVICE`); switching back is then instant.
        release(false);
    } else {
        // A GPU that failed to start may work now (another try, once), and one that was full is
        // tried again now.
        *FAILED.lock().unwrap() = None;
        *FULL.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
    let mut st = STATUS.lock().unwrap();
    st.mode = mode;
}

thread_local! {
    /// A Render setting for this thread only (tests: so a GPU test can't move the other tests,
    /// running alongside, onto the GPU).
    static THREAD_MODE: std::cell::Cell<Option<RenderMode>> = const { std::cell::Cell::new(None) };
}

/// Renders on this thread use `mode` (None: the Render setting).
pub fn set_thread_mode(mode: Option<RenderMode>) {
    THREAD_MODE.with(|m| m.set(mode));
}

pub fn mode() -> RenderMode {
    if let Some(m) = THREAD_MODE.with(|m| m.get()) {
        return m;
    }
    match MODE.load(Ordering::Relaxed) {
        0 => RenderMode::Auto,
        1 => RenderMode::Gpu,
        _ => RenderMode::Cpu,
    }
}

/// What the Render setting shows: the mode, the GPU found, and why the last render (if any) fell
/// back to the CPU.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub mode: RenderMode,
    /// The GPU's name, once one has been found.
    pub adapter: Option<String>,
    /// Whether the last render ran on the GPU.
    pub on_gpu: bool,
    /// Why the GPU wasn't used for the last render (no usable GPU, an error, a setting it doesn't do).
    pub note: Option<String>,
    /// A graphics API left alone because it crashed, and what's used instead (`check`).
    pub skipped: Option<String>,
    /// That was found out in this session or by the last one's end: said on screen, once.
    pub skipped_new: bool,
    /// The graphics card is being tested just now (`check`): the title bar's loading bar says so.
    pub testing: bool,
}

static STATUS: Mutex<Status> = Mutex::new(Status { mode: RenderMode::Cpu, adapter: None, on_gpu: false, note: None, skipped: None, skipped_new: false, testing: false });

pub fn status() -> Status {
    let (skipped, skipped_new) = check::skipped();
    Status { skipped, skipped_new, testing: check::running(), ..STATUS.lock().unwrap().clone() }
}

/// Told the new status when a render lands somewhere else than the last (GPU <-> CPU, or a new
/// reason): the title bar's GPU button follows along. Only on a change, so a slider drag's renders
/// cost nothing extra.
static ON_CHANGE: std::sync::OnceLock<Box<dyn Fn(Status) + Send + Sync>> = std::sync::OnceLock::new();

/// Set once, as the app starts.
pub fn on_change(f: impl Fn(Status) + Send + Sync + 'static) {
    let _ = ON_CHANGE.set(Box::new(f));
}

fn note(on_gpu: bool, why: Option<String>) {
    let mut st = STATUS.lock().unwrap();
    let was = (st.on_gpu, st.note.clone());
    st.on_gpu = on_gpu;
    if why.is_some() || on_gpu {
        st.note = why;
    }
    if was != (st.on_gpu, st.note.clone()) {
        drop(st);
        tell();
    }
}

fn tell() {
    if let Some(f) = ON_CHANGE.get() {
        f(status());
    }
}

/// Everything `render_core_q` has worked out for a render, for the GPU to do the same.
pub struct Job<'a> {
    pub scene: &'a SceneImage,
    /// The settings as rendered (the Mixer's Yellow Saturation extra added).
    pub settings: &'a RenderSettings,
    /// The tone sliders as the bands use them (`render_core_q`'s `bands`).
    pub bands: &'a RenderSettings,
    /// The tuning, with the photo's statistics where they're used.
    pub tuning: &'a Tuning,
    pub light: [[f32; 3]; 3],
    pub gain: f32,
    pub wb_gain: f32,
    /// The chosen white balance's blue multiplier (render_core_q's `wb_blue`).
    pub wb_blue: f32,
    pub camera: Option<&'a ([[f32; 3]; 3], [[f32; 3]; 3])>,
    pub curve: &'a ToneCurve,
    pub display_tools: &'a crate::tools::Prepared,
    /// `ColourAdjust`'s numbers (Shinobi's: Adobe's profile uses no look).
    pub has_look: bool,
    pub kc_full: f32,
    pub vibrance_v: f32,
    pub mix_scene: bool,
    pub mixer_moves: bool,
    pub frame: Option<Frame>,
    pub tone_map: Option<&'a ToneMap>,
    pub adobe: Option<&'a crate::dngcolour::ProfileRender>,
    /// Masks and gradients.
    pub grads: Option<&'a crate::gradient::Prepared<'a>>,
    /// 16 bits a channel (else 8).
    pub sixteen: bool,
    /// Sharpening and grain on the finished picture (`detail`), when the caller wants them done here.
    pub detail: Option<Detail>,
}

/// detail::apply's settings: Sharpening 0..150, Grain 0..100, and the picture's long edge over the
/// sensor's.
#[derive(Clone, Copy, Debug)]
pub struct Detail {
    pub sharpen: f32,
    pub grain: f32,
    pub scale: f32,
}

thread_local! {
    /// Sharpening and grain for the next render on this thread, if the GPU should do them
    /// (`commands::render_image` asks; it does them itself unless `detail_done` says so).
    static DETAIL_WANTED: std::cell::Cell<Option<Detail>> = const { std::cell::Cell::new(None) };
    static DETAIL_DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Asks for the next render on this thread to do sharpening and grain on the GPU.
pub fn want_detail(d: Option<Detail>) {
    DETAIL_WANTED.with(|w| w.set(d));
    DETAIL_DONE.with(|w| w.set(false));
}

/// What `want_detail` asked for (taken: only one render does it).
pub(crate) fn wanted_detail() -> Option<Detail> {
    DETAIL_WANTED.with(|w| w.take())
}

/// Whether the GPU did the sharpening and grain asked for (and forgets the request).
pub fn detail_done() -> bool {
    DETAIL_WANTED.with(|w| w.set(None));
    DETAIL_DONE.with(|w| w.replace(false))
}

/// Which part of a render.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// Scene light to the finished picture.
    Full,
    /// Scene light to the toned colour (Texture, Clarity and Dehaze then run on the CPU).
    Tone,
    /// The toned colour to the finished picture.
    Finish,
    /// The masks' Texture / Clarity / Dehaze amounts at each pixel (inside `definition.rs` only).
    Amounts,
}

/// A render's result.
pub enum Output {
    /// RGB, 8 or 16 bits a channel (`Job::sixteen`).
    Bytes(Vec<u8>),
    Words(Vec<u16>),
    /// The toned colour (`Pass::Tone`).
    Toned(Vec<[f32; 3]>),
}

/// The pass of a render on the GPU, or None (render it on the CPU). `toned`: the input of
/// `Pass::Finish`.
pub fn render(job: &Job, pass: Pass, toned: Option<&[[f32; 3]]>) -> Option<Output> {
    if mode() == RenderMode::Cpu || pass == Pass::Amounts {
        return None;
    }
    // Bokeh, Mist and Relight are whole-image scene-light passes on the CPU (phases 2-4; phase 5
    // ports them), run before this on the scene light and kept between renders
    // (`commands::creative_cached`); the tone and finish passes after them run here as for any
    // photo, so RAW's sliders on a Creative photo are as quick as on any other (24 Nov, Chris).
    if let Some(why) = job_unsupported(job) {
        note_cpu(why);
        return None;
    }
    // The finish pass reads the toned colour, not the scene light a luminosity or colour mask is
    // read from (`gradient::key_lab`): with one, the finish after Texture, Clarity or Dehaze is
    // the CPU's (the tone pass and a render without them, `Pass::Full`, stay here).
    if pass == Pass::Finish && keyed(job) {
        note_cpu("a luminosity or colour mask with Texture, Clarity or Dehaze");
        return None;
    }
    let _p = crate::prof::span(match pass {
        Pass::Full => "  GPU render",
        Pass::Tone => "  GPU tone",
        Pass::Finish | Pass::Amounts => "  GPU finish",
    });
    match run(job, pass, toned) {
        Ok(out) => {
            note(true, None);
            Some(out)
        }
        Err(why) => {
            fell_back(&why);
            None
        }
    }
}

/// The graphics card is being tested again (`check::retry`): said until a render lands.
pub fn note_retry() {
    note(false, Some("The graphics card is being tested again".into()));
}

/// A GPU render failed and goes to the CPU: said in the log (once while the card is full, not for
/// every render of a drag) and in `status`.
pub(crate) fn fell_back(why: &str) {
    if why != FULL_NOTE {
        eprintln!("[gpu] rendering on the CPU: {why}");
    }
    note(false, Some(format!("Rendered on the CPU: {why}")));
}

/// Starts the GPU and builds its shader in the background (a tiny render), so the first photo
/// doesn't wait for it.
pub fn warm_up() {
    std::thread::spawn(|| {
        // However long the check takes (a photo's render doesn't wait past `RENDERS_WAIT`).
        check::wait();
        warm_render();
    });
}

/// The tiny render of `warm_up`, and of the helper that tries the graphics card first (`check`).
fn warm_render() {
    let scene = SceneImage { width: 2, height: 2, px: vec![[0.18; 3]; 4], source_long: 2 };
    let s = RenderSettings { tools: crate::tools::ToolSettings { mixer: [[1.0; 3]; 8], ..Default::default() }, ..Default::default() };
    let _ = crate::pipeline::render(&scene, &s, 0.0, None);
}

/// What the GPU doesn't do yet, so the render stays on the CPU (said in `status`).
pub fn unsupported(tuning: &Tuning) -> Option<&'static str> {
    if tuning.tone_table > 0.5 || tuning.tone_adapt != 0.0 {
        return Some("the measured tone table");
    }
    if crate::pipeline::MIX_SOLVE_COMPARE.load(Ordering::Relaxed) != 1 {
        return Some("a comparison of the Mixer's solves");
    }
    if tuning.tools.mix_table > 0.5 || tuning.tools.grade_table > 0.5 {
        return Some("the measured Mixer / Grade tables");
    }
    None
}

/// Whether the render has a luminosity or colour mask (read from each pixel's scene light).
pub(crate) fn keyed(job: &Job) -> bool {
    job.grads.is_some_and(|g| g.keyed)
}

/// What in a prepared render the GPU can't take (there's room for four of Adobe's look tables; a
/// profile and a look have two at most).
pub(crate) fn job_unsupported(job: &Job) -> Option<&'static str> {
    job.adobe.filter(|a| a.look_tables.len() > params::MAX_LOOKS).map(|_| "a profile with more than four look tables")
}

/// Say that a render stayed on the CPU, and why.
pub fn note_cpu(why: &str) {
    if mode() != RenderMode::Cpu {
        note(false, Some(format!("Rendered on the CPU: the GPU doesn't do {why} yet")));
    }
}

// ---- The device ---------------------------------------------------------------------------------

/// Free the picture buffers after this long unused, and the whole device after this.
const IDLE_BUFFERS: Duration = Duration::from_secs(20);
const IDLE_DEVICE: Duration = Duration::from_secs(600);
/// Scenes kept on the GPU between renders, and the memory they may take together.
const KEEP_SCENES: usize = 3;
const KEEP_SCENE_BYTES: u64 = 400 << 20;
/// What the buffer pool may keep between renders (an export's planes, so the next photo's don't
/// have to be made again: 0.16 s of a 24 MP export on the M1 Max).
const KEEP_POOL_BYTES: u64 = 1 << 30;
/// Pixels a dispatch at most (a strip of the picture): keeps every binding small.
const STRIP: usize = 1 << 22;

struct Engine {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    /// The Definition kernels' layout (`definition.rs`).
    def_layout: wgpu::BindGroupLayout,
    /// The pipelines for the shaders built with this header (the parameters' places).
    header: String,
    pipelines: Option<Pipelines>,
    /// The scenes last rendered, newest last (a drag's small one and the photo's preview, kept
    /// both so going between them doesn't upload again).
    scenes: Vec<SceneBuf>,
    /// Clarity's U-Net weights, uploaded the first time they're needed.
    unet: Option<definition::UnetWeights>,
    /// Small buffers for a kernel's unused bindings.
    spare: Vec<wgpu::Buffer>,
    /// Picture-sized buffers to use again (`buffer` / `give_back`).
    pool: Mutex<Pool>,
    /// With RAPIDONE_GPU_TIMES: timestamps around each compute pass, and the passes' names.
    times: Option<Times>,
    /// Errors wgpu reported outside a scope, and whether the device was lost.
    errors: Arc<Mutex<Vec<String>>>,
    lost: Arc<AtomicBool>,
    /// Why a buffer this render asked for couldn't be made (the card's memory full): the render
    /// stops at its next read back and goes to the CPU (`init_buffer`, `read`).
    broken: Mutex<Option<String>>,
    last_used: Instant,
    max_buffer: u64,
    /// The largest buffer a shader can see whole (the Definition stage binds whole pictures).
    max_binding: u64,
}

struct Pipelines {
    /// render_full, render_tone, render_finish.
    main: [wgpu::ComputePipeline; 4],
    /// The Definition kernels, by entry point name.
    def: std::collections::HashMap<&'static str, wgpu::ComputePipeline>,
}

/// The scene light last uploaded (kept while a photo's sliders move).
struct SceneBuf {
    key: SceneKey,
    buf: wgpu::Buffer,
}

#[derive(Clone, Copy, PartialEq)]
struct SceneKey {
    ptr: usize,
    len: usize,
    width: usize,
    sum: [u32; 4],
}

impl SceneKey {
    /// The scene's place in memory, size and a hash of every pixel. Every pixel, not a sample: a
    /// scene changed only along edges (Defringe) or in one spot (a removal) can come back in the
    /// same place with the same size, and a sample would miss the change.
    fn of(s: &SceneImage) -> SceneKey {
        use rayon::prelude::*;
        let n = s.px.len();
        let mix = |a: [u32; 4], b: [u32; 4]| -> [u32; 4] { std::array::from_fn(|c| a[c].wrapping_mul(0x9E37_79B1).rotate_left(5) ^ b[c]) };
        let sum = s
            .px
            .par_chunks(4096)
            .map(|chunk| {
                let mut h = [0x811C_9DC5u32, 0x0100_0193, 0x2545_F491, 0x6C8E_9CF5];
                for p in chunk {
                    for c in 0..3 {
                        h[c] = (h[c] ^ p[c].to_bits()).wrapping_mul(0x0100_0193);
                    }
                    h[3] = (h[3] ^ p[0].to_bits() ^ p[2].to_bits().rotate_left(7)).wrapping_mul(0x0100_0193);
                }
                h
            })
            .collect::<Vec<_>>()
            .into_iter()
            .fold([0u32; 4], mix);
        SceneKey { ptr: s.px.as_ptr() as usize, len: n, width: s.width, sum }
    }
}

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

/// The engine's lock. Should a render ever have panicked while holding it (8 Dec: a failed upload
/// with the card full, inside wgpu), the engine it left is dropped and the lock used again: a
/// poisoned lock made every later render panic, so Masks and the sliders stopped until a restart.
fn engine_lock() -> std::sync::MutexGuard<'static, Option<Engine>> {
    ENGINE.lock().unwrap_or_else(|poisoned| {
        ENGINE.clear_poison();
        let mut guard = poisoned.into_inner();
        *guard = None;
        guard
    })
}

/// Why the GPU couldn't be started (not tried again until the setting changes).
static FAILED: Mutex<Option<String>> = Mutex::new(None);
static IDLE_WATCH: AtomicBool = AtomicBool::new(false);

/// What the engine holds on the GPU between renders: (whether the device is up, bytes kept: the
/// last scene and Clarity's weights).
pub fn held() -> (bool, u64) {
    let e = engine_lock();
    match e.as_ref() {
        None => (false, 0),
        Some(e) => (true, e.scenes.iter().map(|s| s.buf.size()).sum::<u64>() + e.unet.as_ref().map_or(0, |u| u.size()) + e.pool.lock().unwrap().bytes()),
    }
}

/// Let go of the GPU's memory: the picture buffers, or (`all`) the device too.
pub fn release(all: bool) {
    let mut e = engine_lock();
    if all {
        *e = None;
    } else if let Some(engine) = e.as_mut() {
        engine.scenes.clear();
        engine.unet = None;
        engine.pool.lock().unwrap().clear();
    }
}

fn idle_watch() {
    if IDLE_WATCH.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(5));
        let mut e = engine_lock();
        let idle = e.as_ref().map(|e| e.last_used.elapsed());
        match idle {
            Some(t) if t > IDLE_DEVICE => *e = None,
            Some(t) if t > IDLE_BUFFERS => {
                if let Some(e) = e.as_mut() {
                    e.scenes.clear();
                    e.unet = None;
                    e.pool.lock().unwrap().clear();
                }
            }
            _ => {}
        }
    });
}

/// A hardware GPU on the first of these APIs (`check::order`) that has one. Shared with Deblur's engine.
pub(crate) fn adapter(apis: &[check::Api]) -> Result<wgpu::Adapter, String> {
    // RAPIDONE_GPU_SOFTWARE=1: a software one will do (testing on a computer without a graphics card).
    let software = std::env::var("RAPIDONE_GPU_SOFTWARE").as_deref() == Ok("1");
    let mut why = String::from("no usable GPU");
    for &api in apis {
        check::starting(api);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: api.backends(), ..wgpu::InstanceDescriptor::new_without_display_handle() });
        match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })) {
            Ok(a) if a.get_info().device_type == wgpu::DeviceType::Cpu && !software => why = format!("no usable GPU (only {}, a software one)", a.get_info().name),
            Ok(a) => return Ok(a),
            Err(e) => why = format!("no usable GPU ({e})"),
        }
    }
    Err(why)
}

fn start(apis: &[check::Api]) -> Result<Engine, String> {
    let adapter = adapter(apis)?;
    let info = adapter.get_info();
    // wgpu's default limits (what every Metal, Vulkan and DX12 GPU it supports gives), but buffers
    // as large as this one takes: whole pictures are bound (a 24 MP one is 288 MB); a picture
    // larger than these goes to the CPU (`render`, `definition::run` check).
    let have = adapter.limits();
    let limits = wgpu::Limits { max_buffer_size: have.max_buffer_size, max_storage_buffer_binding_size: have.max_storage_buffer_binding_size, ..wgpu::Limits::default() };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("RapidOne render"),
        required_features: if timing() && adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY) { wgpu::Features::TIMESTAMP_QUERY } else { wgpu::Features::empty() },
        required_limits: limits.clone(),
        ..Default::default()
    }))
    .map_err(|e| format!("the GPU wouldn't start ({e})"))?;
    let errors = Arc::new(Mutex::new(Vec::new()));
    let sink = errors.clone();
    device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| sink.lock().unwrap().push(e.to_string())));
    let lost = Arc::new(AtomicBool::new(false));
    let flag = lost.clone();
    device.set_device_lost_callback(move |_, why| {
        eprintln!("[gpu] device lost: {why}");
        flag.store(true, Ordering::Relaxed);
    });
    let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("render"),
        entries: &[
            storage(0, true),
            storage(1, true),
            storage(2, true),
            storage(3, true),
            storage(4, false),
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
        ],
    });
    let def_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("definition"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
            storage(1, true),
            storage(2, true),
            storage(3, true),
            storage(4, true),
            storage(5, false),
            storage(6, false),
            storage(7, false),
        ],
    });
    let name = format!("{} ({:?})", info.name, info.backend);
    STATUS.lock().unwrap().adapter = Some(name);
    idle_watch();
    let spare = (0..6)
        .map(|_| device.create_buffer(&wgpu::BufferDescriptor { label: Some("spare"), size: 16, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false }))
        .collect();
    let times = Times::new(&device);
    Ok(Engine {
        device,
        queue,
        layout,
        def_layout,
        header: String::new(),
        pipelines: None,
        scenes: Vec::new(),
        unet: None,
        spare,
        pool: Default::default(),
        times,
        errors,
        lost,
        broken: Mutex::new(None),
        last_used: Instant::now(),
        max_buffer: limits.max_buffer_size,
        max_binding: limits.max_storage_buffer_binding_size as u64,
    })
}

/// The main shader's text with the parameters' places.
fn shader_source(header: &str) -> String {
    [header, include_str!("shaders/common.wgsl"), include_str!("shaders/tone.wgsl"), include_str!("shaders/tools.wgsl"), include_str!("shaders/gradients.wgsl"), include_str!("shaders/main.wgsl")].join("\n")
}

/// The Definition kernels (`shaders/definition.wgsl`).
const DEF_KERNELS: [&str; 35] = [
    "lum", "block_avg", "upsample_unet", "upsample_net", "grid_at", "box_v", "transpose", "blend", "clarity_disp", "dehaze_apply", "lab_of", "plane_of", "texture", "clarity_net", "finish_lab",
    "unet_conv", "unet_conv1", "unet_up", "unet_mean", "unet_lin", "unet_add", "unet_out",
    "dz_planes", "gather_step", "gather_enc", "dz_dcn", "min_runs", "min_join", "peaks1024", "local_blend", "mul", "gf_ab", "gf_out", "dz_pow", "sum1024",
];

/// Buffers lent for the render under way, and ones free to lend again (newest last).
#[derive(Default)]
struct Pool {
    lent: Vec<wgpu::Buffer>,
    free: Vec<wgpu::Buffer>,
}

/// Buffers smaller than this aren't pooled.
const POOL_MIN_BYTES: u64 = 1 << 16;

impl Pool {
    /// The render is over: all it was lent is free, as much as `KEEP_POOL_BYTES` of it kept (the
    /// most recently used).
    fn end_render(&mut self) {
        let lent = std::mem::take(&mut self.lent);
        self.free.extend(lent);
        let mut total = 0;
        let mut keep = self.free.len();
        while keep > 0 && total + self.free[keep - 1].size() <= KEEP_POOL_BYTES {
            total += self.free[keep - 1].size();
            keep -= 1;
        }
        self.free.drain(..keep);
    }

    fn bytes(&self) -> u64 {
        self.free.iter().chain(&self.lent).map(|b| b.size()).sum()
    }

    fn clear(&mut self) {
        self.free.clear();
    }
}

/// A Definition kernel's numbers (`definition.wgsl`'s `U`).
#[derive(Clone, Copy, Default)]
pub(crate) struct DefU {
    pub w: u32,
    pub h: u32,
    pub r: u32,
    pub n: u32,
    pub i: [u32; 8],
    pub f: [f32; 8],
}

impl DefU {
    fn words(&self) -> [u32; 20] {
        let mut out = [0u32; 20];
        out[..4].copy_from_slice(&[self.w, self.h, self.r, self.n]);
        out[4..12].copy_from_slice(&self.i);
        for k in 0..8 {
            out[12 + k] = self.f[k].to_bits();
        }
        out
    }
}

/// Workgroups for `count` invocations of 64, laid out in two dimensions.
fn groups(count: usize) -> (u32, u32) {
    let g = count.div_ceil(64).max(1) as u32;
    let x = g.min(32768);
    (x, g.div_ceil(x))
}

impl Engine {
    fn pipelines(&mut self, header: &str) -> Result<(), String> {
        if self.header != header || self.pipelines.is_none() {
            let _p = crate::prof::span("  GPU shader build");
            let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("render"),
                source: wgpu::ShaderSource::Wgsl(shader_source(header).into()),
            });
            // RAPIDONE_GPU_DUMP=folder: the shaders as built, for checking them with other back ends.
            if let Some(dir) = std::env::var_os("RAPIDONE_GPU_DUMP") {
                let dir = std::path::PathBuf::from(dir);
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("render.wgsl"), shader_source(header));
                let _ = std::fs::write(dir.join("definition.wgsl"), [header, include_str!("shaders/definition.wgsl")].join("\n"));
                let _ = std::fs::write(dir.join("detail.wgsl"), include_str!("shaders/detail.wgsl"));
            }
            let def_module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("definition"),
                source: wgpu::ShaderSource::Wgsl([header, include_str!("shaders/definition.wgsl")].join("\n").into()),
            });
            let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("render"), bind_group_layouts: &[Some(&self.layout)], immediate_size: 0 });
            let def_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("definition"), bind_group_layouts: &[Some(&self.def_layout)], immediate_size: 0 });
            let make = |module: &wgpu::ShaderModule, layout: &wgpu::PipelineLayout, entry: &str| {
                self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(layout),
                    module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            };
            // The first two take nearly all the time where the driver hasn't kept them from an earlier start:
            // these four side by side. (A Mac's start is left as it was.)
            const MAIN: [&str; 4] = ["render_full", "render_tone", "render_finish", "render_amounts"];
            let main = if cfg!(target_os = "macos") {
                MAIN.map(|entry| make(&module, &layout, entry))
            } else {
                // wgpu's error scopes are each thread's own.
                let make_scoped = &|entry: &'static str| {
                    let _p = crate::prof::span(entry);
                    let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
                    let pipeline = make(&module, &layout, entry);
                    match pollster::block_on(scope.pop()) {
                        Some(e) => Err(format!("the GPU shader didn't build: {e}")),
                        None => Ok(pipeline),
                    }
                };
                let built = std::thread::scope(|s| {
                    let threads = MAIN.map(|entry| s.spawn(move || make_scoped(entry)));
                    threads.map(|t| t.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
                });
                let [full, tone, finish, amounts] = built;
                [full?, tone?, finish?, amounts?]
            };
            let detail_module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("detail"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/detail.wgsl").into()),
            });
            let def = DEF_KERNELS
                .iter()
                .map(|&k| (k, make(&def_module, &def_layout, k)))
                .chain(detail::KERNELS.iter().map(|&k| (k, make(&detail_module, &def_layout, k))))
                .collect();
            if let Some(e) = pollster::block_on(scope.pop()) {
                return Err(format!("the GPU shader didn't build: {e}"));
            }
            self.pipelines = Some(Pipelines { main, def });
            self.header = header.to_string();
        }
        Ok(())
    }

    /// A buffer of `bytes` the shaders read and write, and that can be copied from and to.
    /// A buffer for this render: one handed back (`give_back`, or by an earlier render) if one is the
    /// same size, else a new one. What's in it is left over; every kernel writes all it reads.
    fn buffer(&self, label: &str, bytes: u64) -> wgpu::Buffer {
        let size = bytes.max(4);
        let mut p = self.pool.lock().unwrap();
        let b = match p.free.iter().rposition(|b| b.size() == size) {
            Some(i) => p.free.remove(i),
            None => self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        };
        // Small ones aren't worth keeping track of.
        if size >= POOL_MIN_BYTES {
            p.lent.push(b.clone());
        }
        b
    }

    /// The render's numbers. (A storage buffer: as a uniform one, read through vec4s, the main
    /// shader ran two to three times slower on Metal.)
    fn params(&self, p: &params::Params) -> wgpu::Buffer {
        self.storage("params", bytemuck::cast_slice(&p.data))
    }

    fn storage(&self, label: &str, bytes: &[u8]) -> wgpu::Buffer {
        self.init_buffer(label, bytes, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST)
    }

    /// A buffer holding `bytes`: what wgpu's `create_buffer_init` does, without its panic when the
    /// buffer couldn't be made (8 Dec: the card full, a 'scene' upload failed and the panic took the
    /// engine's lock with it). Such a buffer is noted in `broken`, and the render goes to the CPU at
    /// its read back.
    fn init_buffer(&self, label: &str, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let contents: &[u8] = if bytes.is_empty() { &[0; 4] } else { bytes };
        // As create_buffer_init: a whole number of 4-byte words.
        let size = (contents.len() as u64).div_ceil(wgpu::COPY_BUFFER_ALIGNMENT) * wgpu::COPY_BUFFER_ALIGNMENT;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: true });
        let view = buf.get_mapped_range_mut(..).map_err(|e| e.to_string());
        // Tests: the scene upload fails as it did with the card full (`gpu_full_goes_to_the_cpu`).
        #[cfg(test)]
        let view = if label == "scene" && tests::FAIL_SCENE.load(Ordering::Relaxed) {
            drop(view);
            Err("Validation Error: Buffer with 'scene' label is invalid (made to fail by a test)".to_string())
        } else {
            view
        };
        match view {
            Ok(mut view) => {
                view.slice(..contents.len()).copy_from_slice(contents);
                drop(view);
                buf.unmap();
            }
            Err(e) => {
                let mut broken = self.broken.lock().unwrap_or_else(|p| p.into_inner());
                broken.get_or_insert_with(|| format!("GPU out of memory: no room for '{label}' ({} MB): {e}", size >> 20));
            }
        }
        buf
    }

    /// Hand a buffer from `buffer` back once nothing recorded after this needs what's in it: a later
    /// `buffer` of the same size may then get it (the GPU runs the commands in order).
    pub(crate) fn give_back(&self, b: wgpu::Buffer) {
        let mut p = self.pool.lock().unwrap();
        if let Some(i) = p.lent.iter().position(|l| *l == b) {
            p.lent.swap_remove(i);
            p.free.push(b);
        }
    }

    /// The scene in a GPU buffer: kept from a recent render when it's the same.
    fn scene(&mut self, s: &SceneImage) -> wgpu::Buffer {
        let key = SceneKey::of(s);
        if let Some(i) = self.scenes.iter().position(|b| b.key == key) {
            let b = self.scenes.remove(i);
            let buf = b.buf.clone();
            self.scenes.push(b);
            return buf;
        }
        let buf = self.storage("scene", bytemuck::cast_slice(&s.px));
        self.scenes.push(SceneBuf { key, buf: buf.clone() });
        // At most a few, and not much memory: the oldest go first.
        while self.scenes.len() > KEEP_SCENES || (self.scenes.len() > 1 && self.scenes.iter().map(|b| b.buf.size()).sum::<u64>() > KEEP_SCENE_BYTES) {
            self.scenes.remove(0);
        }
        buf
    }

    /// Runs what's been encoded, then copies the first `bytes` of `buf` back.
    fn read(&self, encoder: wgpu::CommandEncoder, buf: &wgpu::Buffer, bytes: u64) -> Result<Vec<u32>, String> {
        // A buffer this render needed couldn't be made: nothing is run, the render goes to the CPU.
        if let Some(why) = self.broken.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            return Err(why);
        }
        let mut encoder = encoder;
        let read = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read"),
            size: bytes.max(4),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(buf, 0, &read, 0, bytes.max(4));
        let stamps = self.times.as_ref().and_then(|t| t.resolve(&self.device, &mut encoder));
        let _p = crate::prof::span("  GPU run + read back");
        self.queue.submit([encoder.finish()]);
        let slice = read.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("GPU wait failed: {e}"))?;
        rx.recv().map_err(|_| "GPU readback never came".to_string())?.map_err(|e| format!("GPU readback failed: {e}"))?;
        drop(_p);
        let _q = crate::prof::span("  GPU copy out");
        let data = read.slice(..).get_mapped_range().map_err(|e| format!("GPU readback failed: {e}"))?;
        let words = bytemuck::cast_slice::<u8, u32>(&data[..bytes as usize]).to_vec();
        drop(data);
        read.unmap();
        if let (Some(t), Some(b)) = (&self.times, stamps) {
            t.print(&self.device, &self.queue, &b);
        }
        Ok(words)
    }

    fn encoder(&self) -> wgpu::CommandEncoder {
        self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("render") })
    }

    /// One pass of the main shader over a picture of `n` pixels (`w` wide), a strip at a time.
    #[allow(clippy::too_many_arguments)]
    fn encode_pass(&self, encoder: &mut wgpu::CommandEncoder, pass: Pass, dims: (usize, usize, usize), prm: &wgpu::Buffer, lut: &wgpu::Buffer, input: &wgpu::Buffer, offs: Option<&wgpu::Buffer>, out: &wgpu::Buffer, words: usize) {
        let (n, w, h) = dims;
        let pipeline = &self.pipelines.as_ref().unwrap().main[match pass {
            Pass::Full => 0,
            Pass::Tone => 1,
            Pass::Finish => 2,
            Pass::Amounts => 3,
        }];
        let dummy = offs.is_none().then(|| self.storage("offsets", bytemuck::cast_slice(&[0f32; 64])));
        let mut base = 0usize;
        while base < n {
            let count = STRIP.min(n - base);
            let u = self.init_buffer("job", bytemuck::cast_slice(&[base as u32, count as u32, w as u32, h as u32]), wgpu::BufferUsages::UNIFORM);
            let offs_binding = match offs {
                Some(o) => strip_binding(o, base, count, 1),
                None => wgpu::BufferBinding { buffer: dummy.as_ref().unwrap(), offset: 0, size: None },
            };
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("render"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: prm.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: lut.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Buffer(strip_binding(input, base, count, 3)) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Buffer(offs_binding) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Buffer(strip_binding(out, base, count, words)) },
                    wgpu::BindGroupEntry { binding: 5, resource: u.as_entire_binding() },
                ],
            });
            let tw = self.stamp("render pass");
            let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("render"), timestamp_writes: tw });
            cp.set_pipeline(pipeline);
            cp.set_bind_group(0, &group, &[]);
            let (x, y) = groups(count);
            cp.dispatch_workgroups(x, y, 1);
            drop(cp);
            base += count;
        }
    }

    /// One Definition kernel over `count` invocations: inputs (read) and outputs (read and write).
    pub(crate) fn kernel(&self, encoder: &mut wgpu::CommandEncoder, name: &str, count: usize, u: DefU, prm: &wgpu::Buffer, ins: [Option<&wgpu::Buffer>; 3], outs: [Option<&wgpu::Buffer>; 3]) {
        let (pipeline, group, (x, y)) = self.bound(name, count, u, prm, ins, outs);
        let tw = self.stamp(name);
        let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some(name), timestamp_writes: tw });
        cp.set_pipeline(&pipeline);
        cp.set_bind_group(0, &group, &[]);
        cp.dispatch_workgroups(x, y, 1);
    }

    /// A kernel's pipeline, its bindings and its workgroups, ready to record (several can go in one
    /// compute pass: `kernels`).
    pub(crate) fn bound(&self, name: &str, count: usize, u: DefU, prm: &wgpu::Buffer, ins: [Option<&wgpu::Buffer>; 3], outs: [Option<&wgpu::Buffer>; 3]) -> (wgpu::ComputePipeline, wgpu::BindGroup, (u32, u32)) {
        let pipeline = self.pipelines.as_ref().unwrap().def[name].clone();
        let ub = self.init_buffer("u", bytemuck::cast_slice(&u.words()), wgpu::BufferUsages::UNIFORM);
        // Unused bindings get a small buffer of their own each (a buffer can't be read and written in
        // one dispatch), made once.
        let spare = &self.spare;
        let all: [&wgpu::Buffer; 6] = std::array::from_fn(|k| if k < 3 { ins[k].unwrap_or(&spare[k]) } else { outs[k - 3].unwrap_or(&spare[k]) });
        let pick = |k: usize| all[k].as_entire_binding();
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(name),
            layout: &self.def_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: prm.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: pick(0) },
                wgpu::BindGroupEntry { binding: 3, resource: pick(1) },
                wgpu::BindGroupEntry { binding: 4, resource: pick(2) },
                wgpu::BindGroupEntry { binding: 5, resource: pick(3) },
                wgpu::BindGroupEntry { binding: 6, resource: pick(4) },
                wgpu::BindGroupEntry { binding: 7, resource: pick(5) },
            ],
        });
        (pipeline, group, groups(count))
    }

    /// Several kernels (from `bound`) recorded in one compute pass, in order.
    pub(crate) fn kernels(&self, encoder: &mut wgpu::CommandEncoder, list: &[(wgpu::ComputePipeline, wgpu::BindGroup, (u32, u32))]) {
        let tw = self.stamp("kernels (sharpening rounds)");
        let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("kernels"), timestamp_writes: tw });
        for (pipeline, group, (x, y)) in list {
            cp.set_pipeline(pipeline);
            cp.set_bind_group(0, group, &[]);
            cp.dispatch_workgroups(*x, *y, 1);
        }
    }
}

/// Runs `f` with the engine (started if it isn't), catching wgpu's errors; on any, the engine is
/// let go so the next render starts it afresh.
///
/// The engine's lock is never held on a rayon worker thread (11 Nov: Apply Style + straighten froze
/// the app on Linux). The render inside the lock uses rayon (the scene's hash, unpacking the result,
/// Definition's sort), and a rayon worker waiting on those picks up other queued jobs meanwhile: with
/// background renders queued (a style going through a folder), it could start another render on the
/// same thread, which then waited forever for the lock that thread already held, and every other
/// render after it. So from a worker thread the render runs on a plain thread of its own, which only
/// waits, never takes other work.
///
/// And the rayon work inside the lock runs on a pool of its own (`locked_pool`): with every thread of
/// the shared pool waiting for the lock (Train Style measures photos on it, each a render), the
/// render holding it would otherwise wait for a free thread of that pool forever. Only one render
/// holds the lock, so that pool only ever has one render's work in it.
fn with_engine<R: Send>(header: &str, f: impl FnOnce(&mut Engine) -> Result<R, String> + Send) -> Result<R, String> {
    if rayon::current_thread_index().is_none() {
        return with_engine_here(header, f);
    }
    let (result, detail_done) = std::thread::scope(|s| {
        s.spawn(|| {
            let result = with_engine_here(header, f);
            (result, DETAIL_DONE.with(|d| d.get()))
        })
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    });
    // The sharpening and grain done on the GPU was noted on that thread: noted here too, for
    // `detail_done` (asked on this one).
    if detail_done {
        DETAIL_DONE.with(|d| d.set(true));
    }
    result
}

/// The threads for the rayon work of the render holding the engine's lock (`with_engine`).
fn locked_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().thread_name(|i| format!("gpu-cpu-{i}")).build().expect("GPU render thread pool"))
}

fn with_engine_here<R: Send>(header: &str, f: impl FnOnce(&mut Engine) -> Result<R, String> + Send) -> Result<R, String> {
    if let Some(why) = memory_full() {
        return Err(why);
    }
    // Which graphics APIs are safe to use, before the lock: the first time, it waits for the helper
    // that tries them (`check`).
    let apis = check::order()?;
    let mut guard = engine_lock();
    if guard.as_ref().is_some_and(|e| e.lost.load(Ordering::Relaxed)) {
        *guard = None;
    }
    if guard.is_none() {
        if let Some(why) = FAILED.lock().unwrap().clone() {
            return Err(why);
        }
        let _p = crate::prof::span("  GPU start");
        match start(&apis) {
            Ok(e) => *guard = Some(e),
            Err(why) => {
                check::unmark();
                // Just after the card was found full, a GPU that won't start is most likely still
                // full: tried again later, not given up on for the session.
                if memory_was_full() {
                    return Err(note_memory_full(&why));
                }
                *FAILED.lock().unwrap() = Some(why.clone());
                return Err(why);
            }
        }
    }
    let engine = guard.as_mut().unwrap();
    engine.last_used = Instant::now();
    *engine.broken.lock().unwrap_or_else(|p| p.into_inner()) = None;
    engine.pipelines(header).inspect_err(|_| check::unmark())?;
    let oom = engine.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let invalid = engine.device.push_error_scope(wgpu::ErrorFilter::Validation);
    // On `locked_pool`'s threads; the sharpening and grain done on the GPU, noted on the one `f` ran
    // on, noted here too (for `detail_done`, asked on this thread). A panic inside (wgpu's own, say)
    // is caught here, so it can't take the engine's lock with it: the engine is dropped and this
    // render goes to the CPU. (A release build aborts on a panic instead, so the GPU code itself
    // must not panic: `init_buffer`.)
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        locked_pool().install(|| {
            let result = f(&mut *engine);
            (result, DETAIL_DONE.with(|d| d.replace(false)))
        })
    }));
    let (result, detail_done) = match caught {
        Ok(r) => r,
        Err(panic) => {
            let what = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default();
            let broken = engine.broken.lock().unwrap_or_else(|p| p.into_inner()).clone();
            let late = engine.errors.lock().unwrap_or_else(|p| p.into_inner()).first().cloned();
            *guard = None;
            check::unmark();
            let why = format!("GPU error: {}", broken.or(late).unwrap_or(what));
            return Err(if is_memory(&why) { note_memory_full(&why) } else { why });
        }
    };
    if detail_done {
        DETAIL_DONE.with(|d| d.set(true));
    }
    engine.pool.lock().unwrap().end_render();
    if result.is_ok() {
        check::rendered();
    } else {
        check::unmark();
    }
    let invalid = pollster::block_on(invalid.pop());
    let oom = pollster::block_on(oom.pop());
    let late: Vec<String> = std::mem::take(&mut *engine.errors.lock().unwrap());
    let broken = engine.broken.lock().unwrap_or_else(|p| p.into_inner()).take();
    let err = invalid
        .map(|e| format!("GPU validation error: {e}"))
        .or(oom.map(|e| format!("GPU out of memory: {e}")))
        .or(late.first().map(|e| format!("GPU error: {e}")))
        .or(broken);
    if let Some(e) = err {
        // Something went wrong on the device: start again next time. Dropping the engine also lets
        // go of all it kept on the card (scenes, buffers, Clarity's weights).
        *guard = None;
        return Err(if is_memory(&e) { note_memory_full(&e) } else { e });
    }
    if result.is_ok() {
        memory_ok();
    }
    if result.is_err() && guard.as_ref().is_some_and(|e| e.lost.load(Ordering::Relaxed)) {
        *guard = None;
    }
    result
}

pub use definition::render_definition;

// ---- When the card's memory is full -------------------------------------------------------------
//
// Other programs can fill the card (8 Dec: a 6 GB language model and a wallpaper engine beside the
// app on a 16 GB card). A render that runs out goes to the CPU, as any failed GPU render does; the
// engine is dropped (all it kept on the card let go), and for a while renders go straight to the CPU
// instead of starting the GPU again for each one. Then the GPU is tried again: the wait doubles each
// time it's still full (10 s up to 2 minutes), and the first render that works ends it.

const RETRY_FIRST: Duration = Duration::from_secs(10);
const RETRY_MOST: Duration = Duration::from_secs(120);

/// While the card is full: when to try the GPU again, and the wait used last.
static FULL: Mutex<Option<(Instant, Duration)>> = Mutex::new(None);

/// What the GPU button says while renders are on the CPU for this.
const FULL_NOTE: &str = "the graphics card's memory is full, so the CPU is rendering for now (the GPU is tried again shortly)";

/// Whether a GPU error is the card running out of memory (wgpu's "Out of Memory", or a buffer that
/// couldn't be made: `init_buffer`).
fn is_memory(why: &str) -> bool {
    why.to_ascii_lowercase().contains("out of memory")
}

/// The card's memory was found full: wait before trying the GPU again. The reason to show.
fn note_memory_full(why: &str) -> String {
    let mut full = FULL.lock().unwrap_or_else(|p| p.into_inner());
    let wait = match *full {
        Some((_, last)) => (last * 2).min(RETRY_MOST),
        None => RETRY_FIRST,
    };
    *full = Some((Instant::now() + wait, wait));
    eprintln!("[gpu] {why}: the CPU renders for {} s, then the GPU is tried again", wait.as_secs());
    FULL_NOTE.to_string()
}

/// While waiting to try the GPU again after it was full: the reason to show (the render goes to the
/// CPU without trying).
fn memory_full() -> Option<String> {
    let full = FULL.lock().unwrap_or_else(|p| p.into_inner());
    full.filter(|(at, _)| Instant::now() < *at).map(|_| FULL_NOTE.to_string())
}

/// Whether the card was found full and no render has worked on it since.
fn memory_was_full() -> bool {
    FULL.lock().unwrap_or_else(|p| p.into_inner()).is_some()
}

/// A render worked on the GPU: the card isn't full (any more).
fn memory_ok() {
    let mut full = FULL.lock().unwrap_or_else(|p| p.into_inner());
    if full.take().is_some() {
        eprintln!("[gpu] the GPU is rendering again");
    }
}

fn run(job: &Job, pass: Pass, toned: Option<&[[f32; 3]]>) -> Result<Output, String> {
    let (params, lut) = params::build(job);
    let header = params.header();
    with_engine(&header, |engine| {
        let (w, h) = (job.scene.width, job.scene.height);
        let n = w * h;
        let words = match pass {
            Pass::Tone => 3,
            _ if job.sixteen => 2,
            _ => 1,
        };
        let out_bytes = (n * words * 4) as u64;
        if out_bytes > engine.max_buffer || (n * 12) as u64 > engine.max_buffer {
            return Err(format!("the picture ({n} pixels) is larger than the GPU's buffers"));
        }
        let input = match (pass, toned) {
            (Pass::Finish, Some(t)) => engine.storage("toned", bytemuck::cast_slice(t)),
            (Pass::Finish, None) => return Err("no toned picture to finish".into()),
            _ => {
                let _p = crate::prof::span("  GPU upload scene");
                engine.scene(job.scene)
            }
        };
        let prm = engine.params(&params);
        let lut_buf = engine.storage("lut", bytemuck::cast_slice(&lut));
        let offs = match job.tone_map {
            Some(m) if pass != Pass::Finish && !m.offset.is_empty() => Some(engine.storage("offsets", bytemuck::cast_slice(&m.offset))),
            _ => None,
        };
        let out = engine.buffer("out", out_bytes);
        let mut encoder = engine.encoder();
        engine.encode_pass(&mut encoder, pass, (n, w, h), &prm, &lut_buf, &input, offs.as_ref(), &out, words);
        let out = match (pass, job.detail) {
            (Pass::Full | Pass::Finish, Some(d)) => detail::encode(engine, &mut encoder, &out, (n, w, h), job.sixteen, d),
            _ => out,
        };
        let words_back = engine.read(encoder, &out, out_bytes)?;
        if pass != Pass::Tone && job.detail.is_some() {
            DETAIL_DONE.with(|d| d.set(true));
        }
        Ok(unpack(&words_back, pass, job.sixteen))
    })
}

/// Whether to time the GPU's passes (RAPIDONE_GPU_TIMES), for speed work.
fn timing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RAPIDONE_GPU_TIMES").is_some())
}

/// Timestamps at the start and end of each compute pass, printed with the passes' names at each
/// read back (RAPIDONE_GPU_TIMES).
struct Times {
    set: wgpu::QuerySet,
    names: Mutex<Vec<String>>,
}

const MAX_STAMPS: u32 = 1024;

impl Times {
    fn new(device: &wgpu::Device) -> Option<Times> {
        (timing() && device.features().contains(wgpu::Features::TIMESTAMP_QUERY)).then(|| Times {
            set: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("times"), ty: wgpu::QueryType::Timestamp, count: MAX_STAMPS }),
            names: Mutex::new(Vec::new()),
        })
    }

    fn resolve(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) -> Option<wgpu::Buffer> {
        let n = self.names.lock().unwrap().len() as u32 * 2;
        if n == 0 {
            return None;
        }
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("stamps"), size: n as u64 * 8, usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: Some("stamps read"), size: n as u64 * 8, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        encoder.resolve_query_set(&self.set, 0..n, &buf, 0);
        encoder.copy_buffer_to_buffer(&buf, 0, &read, 0, n as u64 * 8);
        Some(read)
    }

    fn print(&self, device: &wgpu::Device, queue: &wgpu::Queue, read: &wgpu::Buffer) {
        let slice = read.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let Ok(data) = slice.get_mapped_range() else { return };
        let t: Vec<u64> = bytemuck::cast_slice(&data).to_vec();
        drop(data);
        read.unmap();
        let period = queue.get_timestamp_period() as f64;
        let mut names = self.names.lock().unwrap();
        let mut total = 0.0;
        for (k, name) in names.iter().enumerate() {
            let ms = t[2 * k + 1].saturating_sub(t[2 * k]) as f64 * period / 1e6;
            total += ms;
            eprintln!("[gpu time] {name:<34} {ms:>8.3} ms");
        }
        eprintln!("[gpu time] {:<34} {total:>8.3} ms", "(passes)");
        names.clear();
    }
}

impl Engine {
    /// Timestamp writes for the next compute pass (RAPIDONE_GPU_TIMES).
    fn stamp(&self, name: &str) -> Option<wgpu::ComputePassTimestampWrites<'_>> {
        let t = self.times.as_ref()?;
        let mut names = t.names.lock().unwrap();
        let k = names.len() as u32;
        if 2 * k + 1 >= MAX_STAMPS {
            return None;
        }
        names.push(name.to_string());
        Some(wgpu::ComputePassTimestampWrites { query_set: &t.set, beginning_of_pass_write_index: Some(2 * k), end_of_pass_write_index: Some(2 * k + 1) })
    }
}

/// Words read back as the floats they hold.
fn floats_of(words: &[u32]) -> Vec<f32> {
    words.iter().map(|&w| f32::from_bits(w)).collect()
}

/// The finished picture (or the toned colour) from the words the shader wrote.
fn unpack(w: &[u32], pass: Pass, sixteen: bool) -> Output {
    let _p = crate::prof::span("  GPU unpack");
    use rayon::prelude::*;
    match pass {
        Pass::Tone => Output::Toned(w.par_chunks(3).map(|c| [f32::from_bits(c[0]), f32::from_bits(c[1]), f32::from_bits(c[2])]).collect()),
        _ if sixteen => Output::Words(w.par_chunks(2).flat_map_iter(|c| [(c[0] & 0xffff) as u16, (c[0] >> 16) as u16, (c[1] & 0xffff) as u16]).collect()),
        _ => Output::Bytes(w.par_iter().flat_map_iter(|&v| [v as u8, (v >> 8) as u8, (v >> 16) as u8]).collect()),
    }
}

/// Pixels `base .. base + count` of a buffer of `per` words a pixel.
fn strip_binding(buffer: &wgpu::Buffer, base: usize, count: usize, per: usize) -> wgpu::BufferBinding<'_> {
    wgpu::BufferBinding { buffer, offset: (base * per * 4) as u64, size: std::num::NonZeroU64::new((count * per * 4) as u64) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{render, Profile, RenderSettings};

    /// `init_buffer` fails the scene's upload (the render runs on the GPU's own threads, so not a
    /// thread's setting; the GPU tests run one at a time).
    pub(super) static FAIL_SCENE: AtomicBool = AtomicBool::new(false);

    /// The GPU tests one at a time: the card-full wait (`FULL`) is the whole app's.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    /// A scene upload that fails as on 8 Dec (the card full: "Buffer with 'scene' label is invalid")
    /// doesn't panic or leave the engine's lock poisoned: the render comes from the CPU, the next
    /// ones go straight to the CPU while the card is taken as full, and the GPU renders again after.
    #[test]
    fn gpu_full_goes_to_the_cpu() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        let scene = grid();
        let s = RenderSettings { exposure: 0.4, contrast: 20.0, ..Default::default() };
        set_thread_mode(Some(RenderMode::Cpu));
        let cpu = render(&scene, &s, 0.0, None);
        // The GPU works here at all (else there's nothing to test).
        set_thread_mode(Some(RenderMode::Gpu));
        let _ = render(&scene, &s, 0.0, None);
        if !status().on_gpu {
            set_thread_mode(None);
            eprintln!("no usable GPU here: {:?}", status().note);
            return;
        }
        // A new scene (not one kept on the card), whose upload fails.
        let mut other = grid();
        other.px[0] = [0.5, 0.25, 0.125];
        let cpu_other = { set_thread_mode(Some(RenderMode::Cpu)); let r = render(&other, &s, 0.0, None); set_thread_mode(Some(RenderMode::Gpu)); r };
        FAIL_SCENE.store(true, Ordering::Relaxed);
        let failed = render(&other, &s, 0.0, None);
        FAIL_SCENE.store(false, Ordering::Relaxed);
        assert!(!status().on_gpu, "the failed render said it ran on the GPU");
        assert_eq!(status().note.as_deref(), Some(format!("Rendered on the CPU: {FULL_NOTE}").as_str()));
        assert!(failed.as_raw() == cpu_other.as_raw(), "the fallen-back render isn't the CPU's");
        assert!(ENGINE.lock().is_ok(), "the engine's lock was poisoned");
        assert!(memory_full().is_some());
        // While the card is taken as full: the CPU, without trying the GPU.
        let waiting = render(&scene, &s, 0.0, None);
        assert!(!status().on_gpu);
        assert!(waiting.as_raw() == cpu.as_raw());
        // The wait over: the GPU again.
        if let Some((at, _)) = FULL.lock().unwrap().as_mut() {
            *at = Instant::now();
        }
        let again = render(&scene, &s, 0.0, None);
        set_thread_mode(None);
        assert!(status().on_gpu, "the GPU wasn't tried again: {:?}", status().note);
        assert!(!memory_was_full());
        let over = cpu.as_raw().iter().zip(again.as_raw().iter()).filter(|(a, b)| (**a as i32 - **b as i32).abs() > 2).count();
        assert!(over * 500 <= cpu.as_raw().len(), "{over} values over 2 levels apart");
    }

    /// Colours from black to six times white.
    fn grid() -> SceneImage {
        let levels = [0.0f32, 0.003, 0.01, 0.03, 0.08, 0.18, 0.4, 0.8, 1.5, 3.0, 6.0];
        let mut px = Vec::new();
        for &r in &levels {
            for &g in &levels {
                for &b in &levels {
                    px.push([r, g, b]);
                }
            }
        }
        let n = px.len();
        SceneImage { width: n, height: 1, px, source_long: 6000 }
    }

    /// The GPU engine renders as the CPU engine does, within 2 levels for nearly every value
    /// (the Mixer's solve may tip either way for a few colours held at the gamut edge). Runs only
    /// where there's a usable GPU.
    #[test]
    fn gpu_renders_as_the_cpu_does() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        let scene = grid();
        let mut cases = vec![RenderSettings::default()];
        cases.push(RenderSettings { exposure: 0.6, contrast: 30.0, highlights: -50.0, shadows: 40.0, whites: 15.0, blacks: -20.0, vibrance: 25.0, saturation: 15.0, ..Default::default() });
        // Astro's own Shadows, each way.
        cases.push(RenderSettings { shadows: 80.0, astro_shadows: 1.0, ..Default::default() });
        cases.push(RenderSettings { shadows: -80.0, astro_shadows: 1.0, highlights: -40.0, ..Default::default() });
        // And in masks: one read from its place, one from the colour, with the slider too.
        let astro_masks = vec![
            crate::gradient::Gradient { kind: crate::gradient::Kind::Linear, full: [0.1, 0.5], zero: [0.6, 0.5], shadows: 90.0, exposure: 0.4, ..Default::default() },
            crate::gradient::Gradient { kind: crate::gradient::Kind::Luminosity, near: 0.4, far: 0.0, fade: 0.1, shadows: -70.0, contrast: 20.0, ..Default::default() },
        ];
        cases.push(RenderSettings { gradients: astro_masks.clone(), astro_shadows: 1.0, ..Default::default() });
        cases.push(RenderSettings { gradients: astro_masks, astro_shadows: 1.0, shadows: 40.0, blacks: -30.0, ..Default::default() });
        let mut tools = RenderSettings { profile: Profile::ShinobiStandard, ..Default::default() };
        tools.tools.mixer[3] = [-20.0, -30.0, 10.0];
        tools.tools.curve_rgb = vec![[0.0, 0.0], [128.0, 140.0], [255.0, 255.0]];
        tools.tools.grade.highs.sat = 20.0;
        tools.tools.grade.highs.hue = 50.0;
        tools.tools.vignette = -30.0;
        cases.push(tools.clone());
        // Black and white, with every band's Luminance moved, and toned by the Curves and Grade above.
        tools.tools.bw = 1.0;
        for (b, band) in tools.tools.mixer.iter_mut().enumerate() {
            band[2] = if b % 2 == 0 { 60.0 } else { -60.0 };
        }
        tools.saturation = -100.0;
        cases.push(tools);
        let mut definition = RenderSettings::default();
        definition.tools.texture = 30.0;
        definition.tools.clarity = 40.0;
        definition.tools.dehaze = 25.0;
        definition.tools.sharpen = 40.0;
        cases.push(definition);
        // Texture, Clarity and Dehaze inside masks, each way.
        use crate::gradient::{Gradient, Kind};
        let masks = vec![
            Gradient { kind: Kind::Linear, full: [0.1, 0.2], zero: [0.6, 0.7], texture: 35.0, clarity: 40.0, dehaze: 25.0, ..Default::default() },
            Gradient { kind: Kind::Radial, centre: [0.55, 0.5], rx: 0.3, ry: 0.25, feather: 50.0, texture: -30.0, clarity: -35.0, dehaze: -20.0, ..Default::default() },
        ];
        cases.push(RenderSettings { gradients: masks, ..Default::default() });
        // Depth masks: the band is a map in `lut` too (as a subject mask is), as its own layer or a
        // part taken away, so the CPU and GPU agree on it.
        use crate::gradient::Part;
        let control = crate::gradient::Grid { w: 64, h: 64, data: (0..64 * 64).map(|i| (i % 64) as f32 / 63.0).collect() };
        // With the two surfaces where the map jumps (phase 1c), so the CPU and GPU agree on those too.
        let edges = crate::edges::edges(&control, None, None, 2);
        let depth = std::sync::Arc::new(crate::scene::Refined {
            control: std::sync::Arc::new(control),
            sky: None,
            edges: Some(std::sync::Arc::new(edges)),
            anchors: None,
            focal_px: None,
            ground: None,
            normals: None,
        });
        let depth_masks = vec![
            Gradient { kind: Kind::Depth, near: 0.9, far: 0.4, fade: 0.1, exposure: 0.8, invert: false, ..Default::default() },
            Gradient {
                kind: Kind::Linear,
                full: [0.0, 0.5],
                zero: [0.9, 0.5],
                contrast: 35.0,
                parts: vec![Part { subtract: true, shape: Gradient { kind: Kind::Depth, near: 0.7, far: 0.3, fade: 0.2, ..Default::default() } }],
                ..Default::default()
            },
        ];
        cases.push(RenderSettings { gradients: depth_masks, depth_map: Some(depth), ..Default::default() });
        // Luminosity and colour masks (read from each pixel's own colour), as their own layers and as
        // parts added and taken away, at an exposure, so the CPU and GPU read the colour alike.
        let ok = crate::pipeline::Oklab::new();
        let picked = [crate::gradient::key_lab([0.3, 0.12, 0.05], 2f32.powf(0.5), &ok), crate::gradient::key_lab([0.05, 0.1, 0.3], 2f32.powf(0.5), &ok)];
        let range_masks = vec![
            Gradient { kind: Kind::Luminosity, near: 0.8, far: 0.45, fade: 0.1, exposure: -0.6, ..Default::default() },
            Gradient { kind: Kind::Colour, colours: picked.to_vec(), range: 40.0, saturation: -40.0, temperature: 20.0, ..Default::default() },
            Gradient {
                kind: Kind::Radial,
                centre: [0.5, 0.5],
                rx: 0.4,
                ry: 0.4,
                feather: 60.0,
                contrast: 30.0,
                highlights: -40.0,
                parts: vec![
                    Part { subtract: true, shape: Gradient { kind: Kind::Luminosity, near: 0.3, far: 0.0, fade: 0.05, ..Default::default() } },
                    Part { subtract: false, shape: Gradient { kind: Kind::Colour, colours: vec![picked[0]], range: 20.0, invert: true, ..Default::default() } },
                ],
                ..Default::default()
            },
        ];
        cases.push(RenderSettings { gradients: range_masks, exposure: 0.5, ..Default::default() });
        for s in cases {
            set_thread_mode(Some(RenderMode::Cpu));
            let cpu = render(&scene, &s, 0.0, None);
            set_thread_mode(Some(RenderMode::Gpu));
            let gpu = render(&scene, &s, 0.0, None);
            set_thread_mode(None);
            if !status().on_gpu {
                if FAILED.lock().unwrap().is_some() {
                    eprintln!("no usable GPU here: {:?}", status().note);
                    return;
                }
                panic!("the GPU render fell back to the CPU: {:?}", status().note);
            }
            let over = cpu.as_raw().iter().zip(gpu.as_raw().iter()).filter(|(a, b)| (**a as i32 - **b as i32).abs() > 2).count();
            assert!(over * 500 <= cpu.as_raw().len(), "{over} values over 2 levels apart");
            // The same bytes again (a kernel writing past a buffer's end, or reading what it didn't
            // write, shows up here), with buffers left from the render before.
            set_thread_mode(Some(RenderMode::Gpu));
            let again = render(&scene, &s, 0.0, None);
            set_thread_mode(None);
            assert!(gpu.as_raw() == again.as_raw(), "the GPU gave different bytes the second time");
        }
    }

    /// The post-crop vignette (on the finished picture: crop, straighten, quarter turns and
    /// keystone) comes out the same on the GPU as on the CPU, for the whole photo and a part.
    #[test]
    fn gpu_post_crop_vignette_as_the_cpu_does() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        let (w, h) = (96usize, 64usize);
        let px = (0..w * h).map(|i| { let t = 0.05 + 0.6 * ((i % w) as f32 / w as f32); [t, t * 0.9, t * 0.8] }).collect();
        let scene = SceneImage { width: w, height: h, px, source_long: 6000 };
        let mut cases = Vec::new();
        for (amount, round) in [(-60.0, 0.0), (-45.0, 60.0), (40.0, -50.0)] {
            let mut s = RenderSettings::default();
            s.tools.vignette = amount;
            s.tools.vignette_roundness = round;
            s.tools.vignette_highlights = 30.0;
            s.crop = crate::crop::Crop { quarter: 1, angle: 6.0, x0: 0.1, y0: 0.05, x1: 0.75, y1: 0.9 };
            s.keystone = crate::keystone::Keystone { vertical: 25.0, horizontal: -10.0, rotate: 1.5, scale: 105.0 };
            cases.push(s.clone());
            // A part of the photo, as zoom::render_part asks (its own geometry cleared, the shown
            // photo's carried in the region).
            let mut part = s.clone();
            part.region = Some(std::sync::Arc::new(crate::pipeline::Region {
                frame: crate::pipeline::Frame { x0: 20.0, y0: 10.0, full_w: 192.0, full_h: 128.0 },
                measured: Default::default(),
                geometry: (s.crop, s.keystone),
            }));
            part.crop = Default::default();
            part.keystone = Default::default();
            cases.push(part);
        }
        for s in cases {
            set_thread_mode(Some(RenderMode::Cpu));
            let cpu = render(&scene, &s, 0.0, None);
            set_thread_mode(Some(RenderMode::Gpu));
            let gpu = render(&scene, &s, 0.0, None);
            set_thread_mode(None);
            if !status().on_gpu {
                if FAILED.lock().unwrap().is_some() {
                    eprintln!("no usable GPU here: {:?}", status().note);
                    return;
                }
                panic!("the GPU render fell back to the CPU: {:?}", status().note);
            }
            let over = cpu.as_raw().iter().zip(gpu.as_raw().iter()).filter(|(a, b)| (**a as i32 - **b as i32).abs() > 2).count();
            assert!(over * 500 <= cpu.as_raw().len(), "{over} values over 2 levels apart");
        }
    }
    /// The post-crop Adaptive vignette (its weights on the finished picture, subject::frame_for)
    /// comes out the same on the GPU as on the CPU, for the whole photo and a part.
    #[test]
    fn gpu_post_crop_adaptive_vignette_as_the_cpu_does() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        let (w, h) = (96usize, 64usize);
        let px = (0..w * h).map(|i| { let t = 0.05 + 0.6 * ((i % w) as f32 / w as f32); [t, t * 0.9, t * 0.8] }).collect();
        let scene = SceneImage { width: w, height: h, px, source_long: 6000 };
        // A round subject left of middle.
        let n = 128;
        let mask = crate::mask::Mask {
            size: n,
            data: (0..n * n).map(|i| { let (x, y) = ((i % n) as f32 / n as f32, (i / n) as f32 / n as f32); if (x - 0.35).powi(2) + (y - 0.5).powi(2) < 0.01 { 1.0 } else { 0.0 } }).collect(),
        };
        let mut cases = Vec::new();
        for (crop, keystone) in [
            (crate::crop::Crop { x0: 0.1, y0: 0.15, x1: 0.7, y1: 0.95, ..Default::default() }, crate::keystone::Keystone::default()),
            (crate::crop::Crop { quarter: 1, angle: 6.0, x0: 0.1, y0: 0.05, x1: 0.75, y1: 0.9 }, crate::keystone::Keystone { vertical: 25.0, horizontal: -10.0, rotate: 1.5, scale: 105.0 }),
        ] {
            let mut s = RenderSettings { crop, keystone, ..Default::default() };
            s.tools.adaptive_vignette = -70.0;
            let frame = crate::subject::frame_for(&s, w, h);
            assert!(frame.is_some());
            s.tools.vignette_map = crate::subject::from_mask_framed(&mask, w, h, frame).map(std::sync::Arc::new);
            assert!(s.tools.vignette_map.is_some());
            cases.push(s.clone());
            let mut part = s.clone();
            part.region = Some(std::sync::Arc::new(crate::pipeline::Region {
                frame: crate::pipeline::Frame { x0: 20.0, y0: 10.0, full_w: 192.0, full_h: 128.0 },
                measured: Default::default(),
                geometry: (s.crop, s.keystone),
            }));
            part.crop = Default::default();
            part.keystone = Default::default();
            cases.push(part);
        }
        for s in cases {
            set_thread_mode(Some(RenderMode::Cpu));
            let cpu = render(&scene, &s, 0.0, None);
            set_thread_mode(Some(RenderMode::Gpu));
            let gpu = render(&scene, &s, 0.0, None);
            set_thread_mode(None);
            if !status().on_gpu {
                if FAILED.lock().unwrap().is_some() {
                    eprintln!("no usable GPU here: {:?}", status().note);
                    return;
                }
                panic!("the GPU render fell back to the CPU: {:?}", status().note);
            }
            let over = cpu.as_raw().iter().zip(gpu.as_raw().iter()).filter(|(a, b)| (**a as i32 - **b as i32).abs() > 2).count();
            assert!(over * 500 <= cpu.as_raw().len(), "{over} values over 2 levels apart");
        }
    }
}
