mod backend;

use std::fmt;
use std::time::{Duration, Instant};

use engine_platform::SurfaceSource;
use wgpu::CurrentSurfaceTexture;

use crate::canvas::{Canvas, CanvasRenderer, Rect, Viewport};
use crate::graph::{CompiledGraph, GraphError, RenderGraph};
use crate::profile::gpu::GpuProfiler;
use crate::profile::{GpuSample, Graphics as CaptureGraphics, PassProfile, RenderSample, Span};
use crate::resources::{BindingMode, ResourceError, ResourceTable, StorageArrayKind};
use crate::scene::{
    DirectionalLight, HemisphereLight, MeshRegistry, SCENE_COLOR_FORMATS, Scene, SceneRenderer,
};

/// A GPU or surface failure reported without exposing backend types.
#[derive(Debug)]
pub struct RenderError(pub(crate) String);

impl fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RenderError {}

impl From<ResourceError> for RenderError {
    fn from(error: ResourceError) -> Self {
        Self(error.to_string())
    }
}

/// The result of trying to present a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawOutcome {
    /// The frame was submitted and presented.
    Presented,
    /// Request another redraw after a temporary acquisition failure.
    Retry,
    /// Wait for the drawable to become visible or nonempty.
    Idle,
}

/// The GPU and pipeline configuration validated for the Render v1 benchmark.
#[derive(Debug)]
pub struct BenchmarkGraphics {
    /// Name of the selected adapter.
    pub adapter: String,
    /// Driver version or backend-specific driver information.
    pub driver: String,
    /// Configured SDR surface format.
    pub format: String,
    /// Full keys of the scene pipelines prepared on this device.
    pub pipelines: Vec<String>,
}

/// Device-scoped state with a detachable native surface.
/// Call [`Self::detach_surface`] synchronously on native invalidation.
pub struct Drawable {
    surface: Option<wgpu::Surface<'static>>,
    source: Option<SurfaceSource>,
    gpu_timing: bool,
    storage: Vec<StorageArrayKind>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    resources: ResourceTable,
    frame_graph: CompiledGraph<()>,
    scene: SceneRenderer,
    canvas: CanvasRenderer,
    size: [u32; 2],
    surface_format: Option<wgpu::TextureFormat>,
    present_mode: Option<wgpu::PresentMode>,
    capture: Option<(usize, RenderSample)>,
    capture_frame_id: Option<usize>,
    gpu_profiler: Option<GpuProfiler>,
    immediate: bool,
    last_present: Option<Instant>,
}

struct SceneFrame<'a> {
    meshes: &'a MeshRegistry,
    scene: &'a Scene,
    bounds: Option<Rect>,
}

impl Drawable {
    /// Initializes the GPU backend for a live surface. Call outside native
    /// lifecycle callbacks, since adapter and device creation can block.
    pub fn new(source: SurfaceSource, size: [u32; 2]) -> Result<Self, RenderError> {
        Self::open(source, size, false, false, &[])
    }

    /// Requests timestamp queries when the selected adapter supports them.
    pub fn new_with_gpu_timing(source: SurfaceSource, size: [u32; 2]) -> Result<Self, RenderError> {
        Self::open(source, size, false, true, &[])
    }

    /// Opens a drawable that requires Immediate presentation, DX12 and classic bindings.
    pub fn new_for_benchmark(source: SurfaceSource, size: [u32; 2]) -> Result<Self, RenderError> {
        Self::open(source, size, true, false, &[])
    }

    /// Requests the listed compute storage array kinds independently. Check
    /// ResourceTable::supports_storage_array before scheduling a pass.
    pub fn new_with_storage_arrays(
        source: SurfaceSource,
        size: [u32; 2],
        kinds: &[StorageArrayKind],
    ) -> Result<Self, RenderError> {
        Self::open(source, size, false, false, kinds)
    }

    fn open(
        source: SurfaceSource,
        size: [u32; 2],
        immediate: bool,
        gpu_timing: bool,
        storage: &[StorageArrayKind],
    ) -> Result<Self, RenderError> {
        let frame_graph = clear_graph().map_err(|error| RenderError(error.to_string()))?;
        let backend::Graphics {
            surface,
            instance,
            adapter,
            resources,
        } = backend::open(&source, gpu_timing, storage)?;
        let gpu_profiler = if gpu_timing {
            GpuProfiler::new(&resources.device, &resources.queue)
        } else {
            None
        };
        let info = adapter.get_info();
        if immediate
            && (info.backend != wgpu::Backend::Dx12
                || resources.binding_mode() != BindingMode::Classic)
        {
            return Err(RenderError(format!(
                "benchmark requires DX12 and classic bindings; selected {:?} with {:?}",
                info.backend,
                resources.binding_mode()
            )));
        }
        tracing::info!(
            adapter = %info.name,
            backend = ?info.backend,
            binding_mode = ?resources.binding_mode(),
            non_uniform_materials = resources.non_uniform_materials(),
            "graphics device ready"
        );
        Ok(Self {
            surface: Some(surface),
            source: Some(source),
            gpu_timing,
            storage: storage.to_vec(),
            instance,
            adapter,
            resources,
            frame_graph,
            scene: SceneRenderer::default(),
            canvas: CanvasRenderer::default(),
            size,
            surface_format: None,
            present_mode: None,
            capture: None,
            capture_frame_id: None,
            gpu_profiler,
            immediate,
            last_present: None,
        })
    }

    /// Accesses this device's resource table before preparing the next frame.
    pub fn resources(&mut self) -> &mut ResourceTable {
        &mut self.resources
    }

    /// Starts CPU and workload profiling before the application builds its canvas.
    pub fn begin_frame_capture(&mut self) {
        if self.capture.is_none() {
            self.capture = Some((self.pipeline_count(), RenderSample::default()));
            self.resources.profile_uploads = Some(Default::default());
        }
    }

    /// Captures CPU work and attempts GPU timing for the caller's frame ID.
    pub fn begin_gpu_frame_capture(&mut self, frame_id: usize) {
        self.begin_frame_capture();
        self.capture_frame_id = Some(frame_id);
    }

    /// Collects completed GPU samples. Use the bounded final wait after measurement ends.
    pub fn collect_gpu_timings(&mut self, finish: bool) -> Vec<(usize, GpuSample)> {
        self.gpu_profiler
            .as_mut()
            .map_or_else(Vec::new, |gpu| gpu.poll(&self.resources.device, finish))
    }

    /// Finishes the current capture, including work done before acquisition.
    pub fn finish_frame_capture(&mut self) -> Option<RenderSample> {
        self.capture_frame_id = None;
        let (before, mut sample) = self.capture.take()?;
        sample.pipeline_creations = self.pipeline_count() - before;
        sample.uploads = self.resources.profile_uploads.take().unwrap_or_default();
        Some(sample)
    }

    /// Configuration of the drawable's most recently configured surface.
    pub fn capture_graphics(&self) -> Option<CaptureGraphics> {
        let format = self.surface_format?;
        let info = self.adapter.get_info();
        Some(CaptureGraphics {
            adapter: info.name,
            driver: format!("{} {}", info.driver, info.driver_info)
                .trim()
                .into(),
            backend: format!("{:?}", info.backend),
            binding_mode: format!("{:?}", self.resources.binding_mode()),
            drawable_size: self.size,
            surface_format: format!("{format:?}"),
            present_mode: format!("{:?}", self.present_mode?),
        })
    }

    fn pipeline_count(&self) -> usize {
        self.scene_pipeline_creations() + self.canvas.pipeline_creations()
    }

    /// Returns the current drawable extent and native display scale for canvas layout.
    pub fn canvas_viewport(&self) -> Result<Viewport, RenderError> {
        Viewport::new(self.size, self.source()?.scale_factor() as f32).ok_or_else(|| {
            RenderError("drawable size or display scale is invalid for canvas layout".into())
        })
    }

    /// Sets the direct light for subsequent scene draws.
    pub fn set_directional_light(&mut self, light: DirectionalLight) {
        self.scene.light = light;
    }

    /// Sets the upper and lower diffuse lighting for subsequent scene draws.
    pub fn set_hemisphere_light(&mut self, light: HemisphereLight) {
        self.scene.hemisphere_light = light;
    }

    /// Draws the procedural sky behind opaque geometry when a scene has a camera.
    pub fn set_skybox_enabled(&mut self, enabled: bool) {
        self.scene.skybox_enabled = enabled;
    }

    /// Prepares scene pipelines for the current device, drawable format and skybox setting.
    /// Call after configuring the scene and before starting a timed render loop with a nonzero size.
    pub fn prepare_scene_pipelines(&mut self) -> Result<(), RenderError> {
        if self.size.contains(&0) {
            return Err(RenderError(
                "cannot prepare a zero-sized scene drawable".into(),
            ));
        }
        let format = self.configure_if_needed()?;
        self.scene.prepare_pipelines(&mut self.resources, format)
    }

    /// Rebuilds affected scene pipelines and publishes them after every candidate validates.
    /// Returns whether any currently prepared pipeline changed.
    #[cfg(feature = "shader-reload")]
    pub fn reload_scene_shaders(
        &mut self,
        sources: &crate::SceneShaderSources,
    ) -> Result<bool, RenderError> {
        self.prepare_scene_pipelines()?;
        self.scene.reload_shaders(&mut self.resources, sources)
    }

    /// Counts successful scene pipeline creations on this drawable's device.
    /// Take the difference between samples before and after a measured pass.
    pub fn scene_pipeline_creations(&self) -> usize {
        self.scene.pipeline_creations()
    }

    /// Returns the active graphics configuration after preparing the benchmark pipelines.
    pub fn benchmark_graphics(&self) -> Option<BenchmarkGraphics> {
        let format = self.surface_format.filter(|_| self.immediate)?;
        let info = self.adapter.get_info();
        Some(BenchmarkGraphics {
            adapter: info.name,
            driver: format!("{} {}", info.driver, info.driver_info)
                .trim()
                .into(),
            format: format!("{format:?}"),
            pipelines: self.scene.pipeline_keys(),
        })
    }

    /// Returns the monotonic timestamp captured at return from the last benchmark present.
    pub fn last_benchmark_present(&self) -> Option<Instant> {
        self.last_present
    }

    /// Waits once for work submitted on this drawable and returns the wait duration.
    pub fn drain(&self) -> Result<Duration, RenderError> {
        let start = Instant::now();
        self.resources
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| RenderError(format!("could not drain the graphics queue: {error}")))?;
        Ok(start.elapsed())
    }

    /// Records the current size in physical pixels for the next redraw.
    pub fn resize(&mut self, size: [u32; 2]) {
        if self.size != size {
            self.size = size;
            self.surface_format = None;
        }
    }

    fn source(&self) -> Result<&SurfaceSource, RenderError> {
        self.source
            .as_ref()
            .ok_or_else(|| RenderError("native surface is detached".into()))
    }

    /// Synchronously releases the surface and all window references, keeping the device.
    pub fn detach_surface(&mut self) {
        self.surface = None;
        self.source = None;
        self.size = [0, 0];
        self.surface_format = None;
        self.present_mode = None;
        self.last_present = None;
    }

    /// Attaches a new window. Returns true if the resource table and its handles survived.
    /// An incompatible surface or lost device starts a fresh table. Scene meshes are
    /// uploaded from their registry on the next draw.
    pub fn attach_surface(
        &mut self,
        source: SurfaceSource,
        size: [u32; 2],
    ) -> Result<bool, RenderError> {
        self.detach_surface();
        if !self.device_lost()
            && let Ok(surface) = create_surface(&self.instance, &source)
            && self.adapter.is_surface_supported(&surface)
            && surface
                .get_capabilities(&self.adapter)
                .formats
                .iter()
                .any(|f| SCENE_COLOR_FORMATS.contains(f))
        {
            self.surface = Some(surface);
            self.source = Some(source);
            self.size = size;
            tracing::info!("reattached surface to retained graphics device");
            return Ok(true);
        }
        let mut replacement =
            Self::open(source, size, self.immediate, self.gpu_timing, &self.storage)?;
        replacement.scene.copy_settings(&self.scene);
        *self = replacement;
        tracing::info!("rebuilt graphics device for replacement surface");
        Ok(false)
    }

    /// Reports loss of this drawable's device, including explicit destruction.
    pub fn device_lost(&self) -> bool {
        self.resources.device_lost()
    }

    /// Replaces the surface while its native source is still valid.
    pub fn recreate(&mut self) -> Result<(), RenderError> {
        self.attach_surface(self.source()?.clone(), self.size)
            .map(|_| ())
    }

    fn configure_if_needed(&mut self) -> Result<wgpu::TextureFormat, RenderError> {
        if let Some(format) = self.surface_format {
            return Ok(format);
        }
        let surface = self
            .surface
            .as_ref()
            .ok_or_else(|| RenderError("graphics surface is unavailable".into()))?;
        let [width, height] = self.size;
        let limit = self.resources.device.limits().max_texture_dimension_2d;
        if width > limit || height > limit {
            return Err(RenderError(format!(
                "drawable size {width}x{height} exceeds the device limit of {limit}"
            )));
        }
        let mut config = surface
            .get_default_config(&self.adapter, width, height)
            .ok_or_else(|| RenderError("graphics adapter does not support the surface".into()))?;
        if self.immediate {
            let caps = surface.get_capabilities(&self.adapter);
            if !caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
                return Err(RenderError(
                    "graphics surface does not support Immediate presentation".into(),
                ));
            }
            config.present_mode = wgpu::PresentMode::Immediate;
            config.format = caps
                .formats
                .into_iter()
                .find(|format| {
                    matches!(
                        format,
                        wgpu::TextureFormat::Bgra8UnormSrgb
                            | wgpu::TextureFormat::Bgra8Unorm
                            | wgpu::TextureFormat::Rgba8UnormSrgb
                            | wgpu::TextureFormat::Rgba8Unorm
                    )
                })
                .ok_or_else(|| RenderError("graphics surface offers no 8-bit SDR format".into()))?;
        } else if !SCENE_COLOR_FORMATS.contains(&config.format) {
            config.format = surface
                .get_capabilities(&self.adapter)
                .formats
                .into_iter()
                .find(|format| SCENE_COLOR_FORMATS.contains(format))
                .ok_or_else(|| RenderError("surface offers no supported color format".into()))?;
        }
        surface.configure(&self.resources.device, &config);
        self.surface_format = Some(config.format);
        self.present_mode = Some(config.present_mode);
        Ok(config.format)
    }

    /// Clears the drawable to the given linear RGBA color and presents it.
    pub fn draw(&mut self, clear: [f64; 4]) -> Result<DrawOutcome, RenderError> {
        self.present(clear, None, None)
    }

    /// Clears the drawable and composites an ordered screen-space canvas.
    pub fn draw_with_canvas(
        &mut self,
        clear: [f64; 4],
        canvas: &Canvas,
    ) -> Result<DrawOutcome, RenderError> {
        self.present(clear, None, Some(canvas))
    }

    /// Draws the extracted scene with the current device and drawable size.
    pub fn draw_scene(
        &mut self,
        clear: [f64; 4],
        meshes: &MeshRegistry,
        scene: &Scene,
    ) -> Result<DrawOutcome, RenderError> {
        self.present(
            clear,
            Some(SceneFrame {
                meshes,
                scene,
                bounds: None,
            }),
            None,
        )
    }

    /// Composites an ordered screen-space canvas over the scene in the same frame.
    pub fn draw_scene_with_canvas(
        &mut self,
        clear: [f64; 4],
        meshes: &MeshRegistry,
        scene: &Scene,
        canvas: &Canvas,
    ) -> Result<DrawOutcome, RenderError> {
        self.present(
            clear,
            Some(SceneFrame {
                meshes,
                scene,
                bounds: None,
            }),
            Some(canvas),
        )
    }

    /// Renders the scene in a logical subregion and composites the full-window canvas.
    /// The clear color fills the drawable. An empty region draws just the canvas.
    pub fn draw_scene_in_region(
        &mut self,
        clear: [f64; 4],
        meshes: &MeshRegistry,
        scene: &Scene,
        bounds: Rect,
        canvas: &Canvas,
    ) -> Result<DrawOutcome, RenderError> {
        self.present(
            clear,
            Some(SceneFrame {
                meshes,
                scene,
                bounds: Some(bounds),
            }),
            Some(canvas),
        )
    }

    fn present(
        &mut self,
        clear: [f64; 4],
        scene: Option<SceneFrame<'_>>,
        canvas: Option<&Canvas>,
    ) -> Result<DrawOutcome, RenderError> {
        if self.source.is_some() && self.device_lost() {
            self.recreate()?;
            return Ok(DrawOutcome::Retry);
        }
        let mut capture = self.capture.take();
        let result = self.present_inner(
            clear,
            scene,
            canvas,
            capture.as_mut().map(|(_, sample)| sample),
        );
        self.capture = capture;
        if self.device_lost() && self.source.is_some() {
            self.recreate()?;
            return Ok(DrawOutcome::Retry);
        }
        result
    }

    fn present_inner(
        &mut self,
        [r, g, b, a]: [f64; 4],
        scene: Option<SceneFrame<'_>>,
        canvas: Option<&Canvas>,
        mut profile: Option<&mut RenderSample>,
    ) -> Result<DrawOutcome, RenderError> {
        if self.size.contains(&0) {
            return Ok(DrawOutcome::Idle);
        }
        let pipelines_before = self.pipeline_count();
        let start = profile.as_ref().map(|_| Instant::now());
        let format = self.configure_if_needed()?;
        if scene.is_some() {
            self.scene.prepare_pipelines(&mut self.resources, format)?;
        }
        add_span(&mut profile, start, "prepare render pipelines");
        let surface = self
            .surface
            .as_ref()
            .ok_or_else(|| RenderError("graphics surface is unavailable".into()))?;

        let start = profile.as_ref().map(|_| Instant::now());
        let acquired = surface.get_current_texture();
        add_span(&mut profile, start, "surface acquire");
        if let Some(profile) = &mut profile {
            profile.acquisition = Some(match &acquired {
                CurrentSurfaceTexture::Success(_) => "success",
                CurrentSurfaceTexture::Suboptimal(_) => "suboptimal",
                CurrentSurfaceTexture::Outdated => "outdated",
                CurrentSurfaceTexture::Lost => "lost",
                CurrentSurfaceTexture::Timeout => "timeout",
                CurrentSurfaceTexture::Occluded => "occluded",
                CurrentSurfaceTexture::Validation => "validation",
            });
        }
        let (frame, suboptimal) = match acquired {
            CurrentSurfaceTexture::Success(frame) => (frame, false),
            CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            CurrentSurfaceTexture::Outdated => {
                self.surface_format = None;
                return Ok(DrawOutcome::Retry);
            }
            CurrentSurfaceTexture::Lost => {
                self.recreate()?;
                return Ok(DrawOutcome::Retry);
            }
            CurrentSurfaceTexture::Timeout => return Ok(DrawOutcome::Retry),
            CurrentSurfaceTexture::Occluded => return Ok(DrawOutcome::Idle),
            CurrentSurfaceTexture::Validation => {
                return Err(RenderError(
                    "surface texture acquisition failed validation".into(),
                ));
            }
        };

        let start = profile.as_ref().map(|_| Instant::now());
        let size = [frame.texture.width(), frame.texture.height()];
        let source = self.source.as_ref().expect("attached surface");
        let scene = scene.and_then(|scene| {
            let region = match scene.bounds {
                Some(bounds) => {
                    Some(Viewport::new(size, source.scale_factor() as f32)?.pixel_rect(bounds)?)
                }
                None => None,
            };
            Some((scene, region))
        });
        if let Some((scene, region)) = &scene {
            self.scene.prepare(
                &mut self.resources,
                scene.meshes,
                scene.scene,
                size,
                *region,
            )?;
        }
        let canvas_ready = if let Some(canvas) = canvas {
            let viewport = self.canvas_viewport()?;
            self.canvas
                .prepare(&mut self.resources, canvas, viewport, format)?
        } else {
            false
        };
        add_span(&mut profile, start, "render preparation");
        let start = profile.as_ref().map(|_| Instant::now());
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self
            .resources
            .device
            .create_command_encoder(&Default::default());
        let color = wgpu::Color { r, g, b, a };
        let frame_id = self.capture_frame_id;
        let queries = if let Some((sample, _)) = profile.as_deref_mut().zip(frame_id) {
            match &mut self.gpu_profiler {
                Some(gpu) => match gpu.begin() {
                    Some(queries) => {
                        sample.gpu = Some(GpuSample::Incomplete);
                        Some(queries)
                    }
                    None => {
                        sample.gpu = Some(GpuSample::Dropped);
                        None
                    }
                },
                None => {
                    sample.gpu = Some(GpuSample::Unavailable);
                    None
                }
            }
        } else {
            None
        };
        let mut passes = PassProfile {
            sample: profile.as_deref_mut(),
            queries,
        };
        if let Some((scene, _)) = scene {
            self.scene.encode(
                &self.resources,
                scene.scene,
                &mut encoder,
                &view,
                format,
                color,
                &mut passes,
            )?;
        } else {
            Self::encode_frame(&self.frame_graph, &mut encoder, &view, color, &mut passes)?;
        }
        let canvas_draw_calls = if canvas_ready {
            self.canvas
                .encode(&self.resources, &mut encoder, &view, format, &mut passes)?
        } else {
            0
        };
        if let Some((queries, frame_id)) = passes.queries.zip(frame_id) {
            queries.resolve(&mut encoder, frame_id);
        }
        let buffer = encoder.finish();
        add_span(&mut profile, start, "command encoding");
        let start = profile.as_ref().map(|_| Instant::now());
        self.resources.queue.submit([buffer]);
        add_span(&mut profile, start, "queue submit");
        source.pre_present_notify();
        let start = profile.as_ref().map(|_| Instant::now());
        self.resources.queue.present(frame);
        if let Some(profile) = &mut profile {
            profile.presented_at = Some(Instant::now());
        }
        add_span(&mut profile, start, "present");
        if self.immediate {
            self.last_present = Some(Instant::now());
        }
        if suboptimal {
            self.surface_format = None;
            if self.immediate {
                return Ok(DrawOutcome::Retry);
            }
        }
        tracing::debug!(
            width = self.size[0],
            height = self.size[1],
            pipeline_creations = self.pipeline_count() - pipelines_before,
            canvas_draw_calls,
            "presented frame"
        );
        Ok(DrawOutcome::Presented)
    }

    fn encode_frame(
        graph: &CompiledGraph<()>,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        color: wgpu::Color,
        profile: &mut PassProfile<'_, '_>,
    ) -> Result<(), RenderError> {
        let [backbuffer] = graph.exports() else {
            return Err(RenderError(
                "the frame graph must export one backbuffer".into(),
            ));
        };
        graph.execute(|pass| {
            if pass.writes() != [*backbuffer] {
                return Err(RenderError(format!(
                    "frame pass {:?} does not target the backbuffer",
                    pass.name()
                )));
            }
            let (timestamp_writes, _) = profile.record("clear backbuffer");
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(pass.name()),
                timestamp_writes,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            }));
            Ok(())
        })
    }
}

fn add_span(profile: &mut Option<&mut RenderSample>, start: Option<Instant>, name: &'static str) {
    if let Some((profile, start)) = profile.as_mut().zip(start) {
        profile.spans.push(Span::since(name, start));
    }
}

fn clear_graph() -> Result<CompiledGraph<()>, GraphError> {
    let mut graph = RenderGraph::new();
    let backbuffer = graph.import("backbuffer");
    graph.add_pass("clear backbuffer", &[], &[backbuffer], ());
    graph.export(backbuffer);
    graph.compile()
}

fn create_surface(
    instance: &wgpu::Instance,
    source: &SurfaceSource,
) -> Result<wgpu::Surface<'static>, RenderError> {
    instance
        .create_surface(source.clone())
        .map_err(|error| RenderError(format!("could not create a graphics surface: {error}")))
}
