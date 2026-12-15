//! The components and resources games use.

use std::sync::{Mutex, PoisonError};

use pragma_engine_core::pragma_math::Rect;
use pragma_renderer::core::{FrameReport, MaterialId, MeshId, SceneCommands, SurfaceId};
use pragma_renderer::d3::{Background, Exposure, Projection};

/// A mesh drawn at the entity's `GlobalTransform` with a material: the entity becomes a mesh
/// instance of the renderer, created, moved and removed with the entity.
///
/// The ids come from [`RenderAssets`] (`commands().add_mesh(...)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mesh3d {
    /// The mesh.
    pub mesh: MeshId,
    /// The material.
    pub material: MaterialId,
    /// Whether it is drawn.
    pub visible: bool,
}

impl Mesh3d {
    /// A visible mesh with `material`.
    #[must_use]
    pub const fn new(mesh: MeshId, material: MaterialId) -> Self {
        Self {
            mesh,
            material,
            visible: true,
        }
    }
}

/// A camera of the main window at the entity's `GlobalTransform` (position and rotation; scale
/// is ignored). It looks along its local −Z with +Y up.
///
/// ```
/// use pragma_engine_renderer::Camera3d;
///
/// let camera = Camera3d::default();
/// assert!(camera.active);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera3d {
    /// The projection.
    pub projection: Projection,
    /// The part of the window it draws to, in normalized coordinates; `None` for all of it.
    pub viewport: Option<Rect>,
    /// The exposure.
    pub exposure: Exposure,
    /// What is drawn where there is no geometry.
    pub background: Background,
    /// Cameras of one window draw in increasing order.
    pub order: i32,
    /// Whether it draws.
    pub active: bool,
}

impl Default for Camera3d {
    fn default() -> Self {
        Self {
            projection: Projection::default(),
            viewport: None,
            exposure: Exposure::default(),
            background: Background::Sky,
            order: 0,
            active: true,
        }
    }
}

/// The renderer's scene commands for what is not an entity: meshes, textures, materials, lights
/// and the environment. A world resource, inserted at the module's start; whatever a system or
/// a module's `start` records here is applied by the renderer at the end of the frame.
///
/// ```
/// use pragma_engine_renderer::{Mesh3d, RenderAssets, RenderBackend, RenderConfig, RenderModule};
/// use pragma_engine_renderer::pragma_renderer::core::{LinearRgba, MaterialDesc, MeshData};
/// use pragma_engine_renderer::pragma_renderer::pragma_math::Vec3;
/// use pragma_engine_core::pragma_runtime::prelude::*;
///
/// let mut app = App::builder(AppConfig::default().with_workers(1))?
///     .module(RenderModule::new(RenderConfig::new(RenderBackend::Null { width: 8, height: 8 })))?
///     .build()?;
/// app.start()?;
/// let assets = app.world_mut().resource_mut::<RenderAssets>().ok_or("not started")?;
/// let triangle = MeshData::new(vec![Vec3::ZERO, Vec3::X, Vec3::Y], vec![0, 1, 2])?;
/// let mesh = assets.commands().add_mesh(triangle);
/// let material = assets.commands().add_material(MaterialDesc::lit(LinearRgba::rgb(1.0, 0.0, 0.0)));
/// let _ = Mesh3d::new(mesh, material);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct RenderAssets {
    // A `Mutex` makes the batch `Sync` (a world resource); it is only reached through `&mut`,
    // so it is never locked.
    commands: Mutex<SceneCommands>,
    surface: SurfaceId,
    capture: Option<SurfaceId>,
}

impl RenderAssets {
    pub(crate) fn new(
        commands: SceneCommands,
        surface: SurfaceId,
        capture: Option<SurfaceId>,
    ) -> Self {
        Self {
            commands: Mutex::new(commands),
            surface,
            capture,
        }
    }

    /// The commands of this frame.
    pub fn commands(&mut self) -> &mut SceneCommands {
        self.commands
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The main window's surface: the target of cameras recorded by hand.
    #[must_use]
    pub const fn surface(&self) -> SurfaceId {
        self.surface
    }

    /// The offscreen mirror of the main window that [`ScreenCapture`] reads back, when captures
    /// are on ([`RenderConfig::with_capture`](crate::RenderConfig::with_capture)): cameras are
    /// drawn to it as to the window, and an overlay (the UI) records its layers for it too.
    #[must_use]
    pub const fn capture_surface(&self) -> Option<SurfaceId> {
        self.capture
    }

    /// Takes the frame's commands, leaving an empty batch.
    pub(crate) fn take(&mut self) -> SceneCommands {
        let commands = self.commands();
        let empty = SceneCommands::new(commands.ids());
        std::mem::replace(commands, empty)
    }
}

/// What the renderer reported: a world resource, updated in `Extract`. The report is that of
/// the frame rendered two frames earlier (the render stage runs after `Extract`, and its buffer
/// comes back one frame later).
///
/// ```
/// let stats = pragma_engine_renderer::RenderStats::default();
/// assert_eq!(stats.presented, 0);
/// assert!(stats.last.is_none());
/// ```
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct RenderStats {
    /// Frames presented since the start.
    pub presented: u64,
    /// Frames the renderer skipped since the start (minimized, resized, lost surface).
    pub skipped: u64,
    /// Warnings since the start.
    pub warnings: u64,
    /// The latest report.
    pub last: Option<FrameReport>,
}

impl RenderStats {
    pub(crate) fn record(&mut self, report: FrameReport) {
        if report.presented() {
            self.presented = self.presented.saturating_add(1);
        } else {
            self.skipped = self.skipped.saturating_add(1);
        }
        let warnings = u64::try_from(report.warnings.len())
            .unwrap_or(u64::MAX)
            .saturating_add(u64::from(report.dropped_warnings));
        self.warnings = self.warnings.saturating_add(warnings);
        self.last = Some(report);
    }
}

/// A frame read back from the capture surface: RGBA, 8 bits per channel, sRGB-encoded, opaque,
/// rows top first, tightly packed.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CapturedFrame {
    /// The runtime's frame number of the captured frame.
    pub frame: u64,
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// `width × height × 4` bytes.
    pub rgba: Vec<u8>,
}

impl CapturedFrame {
    pub(crate) fn new(frame: u64, width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            frame,
            width,
            height,
            rgba,
        }
    }
}

impl std::fmt::Debug for CapturedFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CapturedFrame")
            .field("frame", &self.frame)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.rgba.len())
            .finish()
    }
}

/// Screenshots of the main window, read back from its offscreen mirror: a world resource.
///
/// Only with [`RenderConfig::with_capture`](crate::RenderConfig::with_capture); otherwise a
/// request is dropped. A request made up to `PostUpdate` captures the frame being built; the
/// texels arrive a frame or two later (the render stage runs after `Extract` and returns its
/// buffer the next frame), with that frame's number.
///
/// ```
/// let mut capture = pragma_engine_renderer::ScreenCapture::default();
/// capture.request();
/// assert!(capture.take().is_none()); // nothing rendered yet
/// ```
#[derive(Debug, Default)]
pub struct ScreenCapture {
    requested: bool,
    ready: Vec<CapturedFrame>,
    /// Frames captured since the start.
    pub captured: u64,
}

impl ScreenCapture {
    /// Captures the frame being built.
    pub fn request(&mut self) {
        self.requested = true;
    }

    /// The oldest frame read back and not taken yet.
    pub fn take(&mut self) -> Option<CapturedFrame> {
        if self.ready.is_empty() {
            None
        } else {
            Some(self.ready.remove(0))
        }
    }

    pub(crate) fn take_request(&mut self) -> bool {
        std::mem::take(&mut self.requested)
    }

    pub(crate) fn deliver(&mut self, frame: CapturedFrame) {
        self.captured = self.captured.saturating_add(1);
        // A reader that stops taking frames keeps only the latest few.
        if self.ready.len() >= 8 {
            self.ready.remove(0);
        }
        self.ready.push(frame);
    }
}
