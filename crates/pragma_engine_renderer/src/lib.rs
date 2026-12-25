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
//!   the frame. While the window is minimized or covered nothing is drawn, and `Extract` records
//!   nothing: the first frame drawn again sends what changed meanwhile. The [`FrameReport`](pragma_renderer::core::FrameReport) lands in
//!   [`RenderStats`]; a render error is a fault of the module in the runtime's report;
//! - a lost GPU device is replaced and the frame drawn again on the new one, with everything the
//!   scene and the UI had. A device that does not come back is tried again a few times over
//!   some seconds, then reported as [`RenderModuleError::DeviceLost`] (DECISIONS.md #40).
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
mod recovery;
mod resources;

use std::sync::{Arc, Mutex, PoisonError};

use pragma_engine_core::pragma_runtime::prelude::{
    BuildCx, Dependency, Module, Phase, RenderInput, RenderOutcome, RuntimeError, StartCx, StopCx,
    ThreadPool,
};
use pragma_engine_core::{DebugDraw, MainWindow, WindowState, register_platform_events};
use pragma_renderer::core::{RenderFeature, Renderer, RendererDescriptor, SurfaceDesc, SurfaceId};
use pragma_renderer::d2::UiRenderer;
use pragma_renderer::d3::{DebugLines, Scene3d, SelectionOutline};
use pragma_renderer::pragma_rhi::{
    Adapter, Backends, Instance, InstanceDescriptor, PresentMode, Provider, Surface,
};

pub use error::RenderModuleError;
pub use pragma_renderer;
pub use resources::{
    Camera3d, CapturedFrame, Mesh3d, PICK_TIMEOUT, PickState, PickTicket, RenderAssets,
    RenderPicks, RenderStats, ScreenCapture,
};

use extract::{ExtractState, RenderFrame};
use recovery::{Next, Recovery};

/// The module's name.
pub const NAME: &str = "pragma.render";

/// Where the renderer draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderBackend {
    /// The main window ([`MainWindow`]) on native Vulkan (1.2 or later): the first adapter that
    /// can present to it.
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
    lose_device_at: Option<u64>,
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
            lose_device_at: None,
        }
    }

    /// With or without vsync: `Fifo`, or the first of `Mailbox`, `Immediate` and `Fifo` that the
    /// window supports.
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

    /// Loses the GPU device on purpose before `frame` (the runtime's number) is drawn, as a driver
    /// reset would: tools and CI check the recovery with it (DECISIONS.md #40).
    /// [`RenderStats::recoveries`] counts the device's return.
    #[must_use]
    pub const fn with_device_loss_at(mut self, frame: Option<u64>) -> Self {
        self.lose_device_at = frame;
        self
    }

    /// The frame before which the device is lost on purpose.
    #[must_use]
    pub const fn device_loss_at(&self) -> Option<u64> {
        self.lose_device_at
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
    recovery: Recovery,
    lose_device_at: Option<u64>,
    /// How many commands the renderer was given.
    #[cfg(test)]
    applied: usize,
    // Dropped after the renderer (field order).
    instance: Instance,
}

impl Gpu {
    /// A new device for the renderer, on the first adapter that can present to its surface: the
    /// driver may list others than at the start.
    fn recover(&mut self) -> Result<(), RenderModuleError> {
        let surface = self
            .renderer
            .surface(self.surface)
            .ok_or(RenderModuleError::NoAdapter)?;
        let adapter = presenting(&self.instance, surface)?;
        Ok(self.renderer.recover(&adapter)?)
    }
}

/// The first adapter of `instance` that can present to `surface`.
fn presenting(instance: &Instance, surface: &Surface) -> Result<Adapter, RenderModuleError> {
    instance
        .try_adapters()?
        .into_iter()
        .find(|adapter| adapter.surface_capabilities(surface).is_supported())
        .ok_or(RenderModuleError::NoAdapter)
}

/// The present mode for a surface with these modes. `Mailbox` is optional in Vulkan, `Fifo` is
/// always there.
fn present_mode(vsync: bool, supported: &[PresentMode]) -> PresentMode {
    if vsync {
        return PresentMode::Fifo;
    }
    [PresentMode::Mailbox, PresentMode::Immediate]
        .into_iter()
        .find(|mode| supported.contains(mode))
        .unwrap_or(PresentMode::Fifo)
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
        let mut state =
            ExtractState::new(gpu.renderer.ids(), gpu.surface, gpu.capture, window, size);
        let world = cx.world();
        if let Some(window) = world.resource::<WindowState>() {
            state.starts_as(&window);
        }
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
        match gpu.map(|mut gpu| gpu.renderer.wait_idle()) {
            // A lost device has nothing left to wait for.
            Some(Err(error)) if !error.is_device_lost() => {
                Err(RenderModuleError::from(error).into())
            }
            _ => Ok(()),
        }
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
    let (instance, surface, window, size) = match config.backend {
        RenderBackend::Window => {
            let main = cx
                .world()
                .resource::<MainWindow>()
                .map(|main| main.clone())
                .ok_or(RenderModuleError::NoWindow)?;
            // `try_new` tells why there is no Vulkan here, `new` would only list no adapters.
            let desc = InstanceDescriptor {
                backends: Backends::VULKAN,
                ..InstanceDescriptor::default()
            };
            let instance = Instance::try_new(&desc, Provider::Native)?;
            let surface = instance.create_surface(main.handles)?;
            let size = (main.size.width, main.size.height);
            (instance, surface, Some(main.id), size)
        }
        RenderBackend::Null { width, height } => {
            let instance = Instance::try_new(&InstanceDescriptor::null(), Provider::Null)?;
            let surface = instance.create_null_surface(width, height)?;
            (instance, surface, None, (width, height))
        }
    };
    let adapter = presenting(&instance, &surface)?;
    let present_mode = present_mode(
        config.vsync,
        &adapter.surface_capabilities(&surface).present_modes,
    );
    let mut renderer = Renderer::new(&adapter, &RendererDescriptor::default(), features())?;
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
        recovery: Recovery::default(),
        lose_device_at: config.lose_device_at,
        #[cfg(test)]
        applied: 0,
        instance,
    };
    Ok((gpu, window, size))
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
    Ok(render_frame(gpu, pool, frame)?)
}

fn render_frame(
    gpu: &mut Gpu,
    pool: &ThreadPool,
    frame: &mut RenderFrame,
) -> Result<RenderOutcome, RenderModuleError> {
    let commands = frame.take_commands();
    // Without a device for good, what the frames record would only pile up in the renderer.
    gpu.recovery.gave_up()?;
    if let Some(commands) = commands {
        #[cfg(test)]
        {
            gpu.applied = gpu.applied.saturating_add(commands.len());
        }
        gpu.renderer.apply(commands)?;
    }
    if let Some((width, height)) = frame.take_resize() {
        gpu.renderer.resize_surface(gpu.surface, width, height)?;
        if let Some(capture) = gpu.capture {
            gpu.renderer.resize_surface(capture, width, height)?;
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
        // A minimized or covered window: `Extract` records nothing either (DECISIONS.md #41).
        return Ok(RenderOutcome::Skipped);
    }
    gpu.recovery.advance(frame.real_delta());
    if gpu.lose_device_at == Some(frame_input.frame()) {
        gpu.renderer.simulate_device_loss();
    }
    // A device lost in this frame is replaced and the frame drawn again, once: a second loss
    // waits for the next frame.
    let mut redrawn = false;
    let report = loop {
        if gpu.recovery.is_lost() {
            match gpu.recovery.step()? {
                Next::Wait => return Ok(RenderOutcome::Skipped),
                Next::Try => match gpu.recover() {
                    Ok(()) => {
                        gpu.recovery.recovered();
                        frame.set_recovered();
                    }
                    Err(error) => {
                        gpu.recovery.lost(error);
                        return Ok(RenderOutcome::Skipped);
                    }
                },
            }
        }
        match gpu.renderer.render(pool, &frame_input) {
            Ok(report) => break report,
            Err(error) if error.is_device_lost() => {
                gpu.recovery.lost(error.into());
                if redrawn {
                    return Ok(RenderOutcome::Skipped);
                }
                redrawn = true;
            }
            Err(error) => return Err(error.into()),
        }
    };
    let outcome = if report.presented() {
        RenderOutcome::Presented
    } else {
        RenderOutcome::Skipped
    };
    frame.set_report(report);
    if let (Some(number), Some(capture)) = (frame.capture_requested(), gpu.capture) {
        let (width, height) = frame.size();
        match gpu.renderer.read_surface(capture) {
            Ok(rgba) => frame.set_captured(CapturedFrame::new(number, width, height, rgba)),
            // Lost after the frame was drawn: the capture is gone, the next frame recovers.
            Err(error) if error.is_device_lost() => gpu.recovery.lost(error.into()),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(outcome)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests;
