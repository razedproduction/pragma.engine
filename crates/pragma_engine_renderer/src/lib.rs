//! The renderer integration module of the pragma engine (DECISIONS.md #2).
//!
//! [`RenderModule`] (`"pragma.render"`) puts pragma_renderer into the runtime's frame:
//!
//! - at `start` it creates the [`Renderer`] on the main window ([`MainWindow`], inserted by the
//!   platform runner) or, for tests and CI without a GPU, on the null backend
//!   ([`RenderBackend::Null`]); it inserts [`RenderAssets`] (scene commands for meshes,
//!   materials, textures, lights) and [`RenderStats`];
//! - in `Extract` it turns every entity with [`Mesh3d`] and a `GlobalTransform` into a mesh
//!   instance and every [`Camera3d`] into a camera of the main window, sending only what changed,
//!   and moves the frame's [`DebugDraw`] into the renderer's debug shapes, so a line drawn by
//!   any system up to `PostUpdate` appears in the same frame;
//! - in the render stage its task applies the commands, follows the window's size and renders
//!   the frame; a minimized window skips rendering (the runtime does not run the render stage
//!   while the app is suspended). The [`FrameReport`](pragma_renderer::core::FrameReport) lands in
//!   [`RenderStats`]; a render error is a fault of the module in the runtime's report.
//!
//! ```
//! use pragma_engine_renderer::{RenderBackend, RenderConfig, RenderModule, RenderStats};
//! use pragma_engine_core::pragma_runtime::prelude::*;
//!
//! // Headless: the null backend renders and validates everything without a GPU.
//! let config = RenderConfig::new(RenderBackend::Null { width: 64, height: 32 });
//! let mut app = App::builder(AppConfig::default().with_workers(1))?
//!     .module(RenderModule::new(config))?
//!     .build()?;
//! app.run(HeadlessRunner::frames(4))?;
//! # Ok::<(), RuntimeError>(())
//! ```
#![forbid(unsafe_code)]

mod error;
mod extract;
mod resources;

use std::sync::{Arc, Mutex, PoisonError};

use pragma_engine_core::pragma_runtime::prelude::{
    BuildCx, Dependency, Module, Phase, RenderInput, RenderOutcome, RuntimeError, StartCx, StopCx,
    ThreadPool,
};
use pragma_engine_core::{DebugDraw, MainWindow, register_platform_events};
use pragma_renderer::core::{RenderFeature, Renderer, RendererDescriptor, SurfaceDesc, SurfaceId};
use pragma_renderer::d2::UiRenderer;
use pragma_renderer::d3::{DebugLines, Scene3d, SelectionOutline};
use pragma_renderer::pragma_rhi::{Backends, Instance, InstanceDescriptor, PresentMode};

pub use error::RenderModuleError;
pub use pragma_renderer;
pub use resources::{
    Camera3d, CapturedFrame, Mesh3d, PICK_TIMEOUT, PickState, PickTicket, RenderAssets,
    RenderPicks, RenderStats, ScreenCapture,
};

use extract::{ExtractState, RenderFrame};

/// The module's name.
pub const NAME: &str = "pragma.render";

/// Where the renderer draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderBackend {
    /// The main window ([`MainWindow`]) on Vulkan or Direct3D 12: the first adapter that can
    /// present to it.
    Window,
    /// pragma_rhi's null backend with a surface of this size: everything is validated and
    /// executed on the CPU, nothing is shown. For tests and CI.
    Null {
        /// The surface's width in pixels.
        width: u32,
        /// The surface's height in pixels.
        height: u32,
    },
}

/// The settings of [`RenderModule`].
///
/// ```
/// use pragma_engine_renderer::{RenderBackend, RenderConfig};
///
/// let config = RenderConfig::default().with_vsync(false);
/// assert_eq!(config.backend(), RenderBackend::Window);
/// assert!(!config.vsync());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderConfig {
    backend: RenderBackend,
    vsync: bool,
    capture: bool,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self::new(RenderBackend::Window)
    }
}

impl RenderConfig {
    /// Rendering to `backend` with vsync.
    #[must_use]
    pub const fn new(backend: RenderBackend) -> Self {
        Self {
            backend,
            vsync: true,
            capture: false,
        }
    }

    /// With or without vsync (`Fifo` or `Mailbox`/`Immediate` where supported).
    #[must_use]
    pub const fn with_vsync(mut self, vsync: bool) -> Self {
        self.vsync = vsync;
        self
    }

    /// With or without an offscreen mirror of the window that [`ScreenCapture`] reads back
    /// (screenshots and video frames of tools and CI). The mirror follows the window's size and
    /// draws the same cameras and UI layers, so a capture costs a second view of the scene.
    #[must_use]
    pub const fn with_capture(mut self, capture: bool) -> Self {
        self.capture = capture;
        self
    }

    /// Whether the window is mirrored for [`ScreenCapture`].
    #[must_use]
    pub const fn capture(&self) -> bool {
        self.capture
    }

    /// The backend.
    #[must_use]
    pub const fn backend(&self) -> RenderBackend {
        self.backend
    }

    /// Whether presentation waits for the display.
    #[must_use]
    pub const fn vsync(&self) -> bool {
        self.vsync
    }
}

/// The renderer and the instance it was created from, owned by the render task.
struct Gpu {
    renderer: Renderer,
    surface: SurfaceId,
    /// The offscreen mirror for captures.
    capture: Option<SurfaceId>,
    // Dropped after the renderer (field order).
    _instance: Instance,
}

type Slot = Arc<Mutex<Option<Gpu>>>;

/// The renderer integration module. See the [crate docs](crate).
#[derive(Debug)]
pub struct RenderModule {
    config: RenderConfig,
    gpu: Slot,
}

impl std::fmt::Debug for Gpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gpu")
            .field("renderer", &self.renderer)
            .field("surface", &self.surface)
            .field("capture", &self.capture)
            .finish_non_exhaustive()
    }
}

impl Default for RenderModule {
    fn default() -> Self {
        Self::new(RenderConfig::default())
    }
}

impl RenderModule {
    /// The module with `config`.
    #[must_use]
    pub fn new(config: RenderConfig) -> Self {
        Self {
            config,
            gpu: Arc::new(Mutex::new(None)),
        }
    }
}

impl Module for RenderModule {
    fn name(&self) -> &'static str {
        NAME
    }

    fn dependencies(&self) -> &[Dependency] {
        // The platform module inserts the main window and the frame's events; the transform
        // module computes the `GlobalTransform`s this module reads.
        const DEPENDENCIES: &[Dependency] = &[
            Dependency::optional("pragma.platform"),
            Dependency::optional("pragma.transform"),
        ];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        if !world.contains_resource::<DebugDraw>() {
            world.insert_resource(DebugDraw::default());
        }
        register_platform_events(world);
        world.insert_resource(RenderStats::default());
        world.insert_resource(ScreenCapture::default());
        world.insert_resource(RenderPicks::default());
        cx.add_render_buffer::<RenderFrame>()?;
        cx.add_system(Phase::Extract, "extract", extract::extract)?;
        let gpu = Arc::clone(&self.gpu);
        cx.add_render_task(
            "render",
            move |pool: &ThreadPool, input: &mut RenderInput| render(&gpu, pool, input),
        )?;
        Ok(())
    }

    fn start(&mut self, cx: &mut StartCx<'_>) -> Result<(), RuntimeError> {
        let (gpu, window, size) = create(self.config, cx)?;
        let assets = RenderAssets::new(gpu.renderer.commands(), gpu.surface, gpu.capture);
        let state = ExtractState::new(gpu.renderer.ids(), gpu.surface, gpu.capture, window, size);
        let world = cx.world();
        world.insert_resource(assets);
        world.insert_resource(state);
        *self.gpu.lock().unwrap_or_else(PoisonError::into_inner) = Some(gpu);
        Ok(())
    }

    fn stop(&mut self, cx: &mut StopCx<'_>) -> Result<(), RuntimeError> {
        // The surface goes before the window: the platform outlives the app.
        let gpu = self
            .gpu
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(cx.world().remove_resource::<RenderAssets>());
        drop(cx.world().remove_resource::<ExtractState>());
        if let Some(mut gpu) = gpu {
            gpu.renderer.wait_idle().map_err(RenderModuleError::from)?;
        }
        Ok(())
    }
}

/// The main window's id (none on the null backend) and the surface's size.
type Created = (
    Gpu,
    Option<pragma_engine_core::pragma_platform::WindowId>,
    (u32, u32),
);

fn create(config: RenderConfig, cx: &mut StartCx<'_>) -> Result<Created, RenderModuleError> {
    let features = || -> Vec<Box<dyn RenderFeature>> {
        vec![
            Box::new(Scene3d::new()),
            // Outlines of selected objects, from the views' object ids (the editor's selection).
            Box::new(SelectionOutline::new()),
            Box::new(DebugLines::new()),
            // The UI path: layers drawn after post-processing at the native resolution.
            Box::new(UiRenderer::new()),
        ]
    };
    let present_mode = if config.vsync {
        PresentMode::Fifo
    } else {
        PresentMode::Mailbox
    };
    match config.backend {
        RenderBackend::Window => {
            let main = cx
                .world()
                .resource::<MainWindow>()
                .map(|main| main.clone())
                .ok_or(RenderModuleError::NoWindow)?;
            let instance = Instance::new(&InstanceDescriptor {
                backends: Backends::VULKAN | Backends::DX12,
                ..InstanceDescriptor::default()
            });
            let surface = instance.create_surface(main.handles)?;
            let adapter = instance
                .adapters()
                .into_iter()
                .find(|adapter| adapter.surface_capabilities(&surface).is_supported())
                .ok_or(RenderModuleError::NoAdapter)?;
            let mut renderer = Renderer::new(&adapter, &RendererDescriptor::default(), features())?;
            let size = (main.size.width, main.size.height);
            let surface = renderer.add_surface(
                surface,
                &SurfaceDesc {
                    width: size.0,
                    height: size.1,
                    present_mode,
                },
            )?;
            let capture = mirror(&mut renderer, config, size)?;
            let gpu = Gpu {
                renderer,
                surface,
                capture,
                _instance: instance,
            };
            Ok((gpu, Some(main.id), size))
        }
        RenderBackend::Null { width, height } => {
            let instance = Instance::new(&InstanceDescriptor::null());
            let adapter = instance
                .adapters()
                .into_iter()
                .next()
                .ok_or(RenderModuleError::NoAdapter)?;
            let mut renderer = Renderer::new(&adapter, &RendererDescriptor::default(), features())?;
            let surface = renderer.add_surface(
                instance.create_null_surface(width, height)?,
                &SurfaceDesc {
                    width,
                    height,
                    present_mode,
                },
            )?;
            let capture = mirror(&mut renderer, config, (width, height))?;
            let gpu = Gpu {
                renderer,
                surface,
                capture,
                _instance: instance,
            };
            Ok((gpu, None, (width, height)))
        }
    }
}

/// The capture mirror of the window, when captures are on.
fn mirror(
    renderer: &mut Renderer,
    config: RenderConfig,
    (width, height): (u32, u32),
) -> Result<Option<SurfaceId>, RenderModuleError> {
    if !config.capture {
        return Ok(None);
    }
    let surface = renderer.add_offscreen_surface(&SurfaceDesc {
        width,
        height,
        ..SurfaceDesc::default()
    })?;
    Ok(Some(surface))
}

/// The render task: applies the frame's commands, follows the window and renders.
fn render(
    gpu: &Slot,
    pool: &ThreadPool,
    input: &mut RenderInput,
) -> Result<RenderOutcome, RuntimeError> {
    let Some(frame) = input.get_mut::<RenderFrame>() else {
        return Ok(RenderOutcome::Skipped);
    };
    let mut slot = gpu.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(gpu) = slot.as_mut() else {
        return Ok(RenderOutcome::Skipped);
    };
    if let Some(commands) = frame.take_commands() {
        gpu.renderer
            .apply(commands)
            .map_err(RenderModuleError::from)?;
    }
    if let Some((width, height)) = frame.take_resize() {
        gpu.renderer
            .resize_surface(gpu.surface, width, height)
            .map_err(RenderModuleError::from)?;
        if let Some(capture) = gpu.capture {
            gpu.renderer
                .resize_surface(capture, width, height)
                .map_err(RenderModuleError::from)?;
        }
    }
    let Some(frame_input) = frame.input() else {
        return Ok(RenderOutcome::Skipped);
    };
    // The frame's picks, answered in a later report.
    let issued = frame
        .take_picks()
        .into_iter()
        .map(|p| (p.ticket, gpu.renderer.pick(p.target, p.x, p.y)))
        .collect();
    frame.set_issued(issued);
    if !frame.visible() {
        // Suspended: a minimized window renders nothing (the commands are still applied).
        return Ok(RenderOutcome::Skipped);
    }
    let report = gpu
        .renderer
        .render(pool, &frame_input)
        .map_err(RenderModuleError::from)?;
    let outcome = if report.presented() {
        RenderOutcome::Presented
    } else {
        RenderOutcome::Skipped
    };
    frame.set_report(report);
    if let (Some(number), Some(capture)) = (frame.capture_requested(), gpu.capture) {
        let (width, height) = frame.size();
        let rgba = gpu
            .renderer
            .read_surface(capture)
            .map_err(RenderModuleError::from)?;
        frame.set_captured(CapturedFrame::new(number, width, height, rgba));
    }
    Ok(outcome)
}
