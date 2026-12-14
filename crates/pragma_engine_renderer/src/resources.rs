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
}

impl RenderAssets {
    pub(crate) fn new(commands: SceneCommands, surface: SurfaceId) -> Self {
        Self {
            commands: Mutex::new(commands),
            surface,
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
