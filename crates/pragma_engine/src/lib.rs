//! The pragma engine: the runtime, the components and the editor assembled into one application.
//!
//! **Status: E3, the editor shell.** This crate is the assembly the binaries build on: the runtime
//! with the integration modules of stages E1 and E2 (`docs/roadmap.md` in the repository); the
//! editor's side of E3 is `pragma_engine_editor`, beside this crate:
//!
//! | Stage | Joins | Binary |
//! |---|---|---|
//! | E0 | the platform and `pragma_rhi`: a window cleared every frame | example `clear` |
//! | E1 | the runtime, `pragma_engine_platform`, `_input`, `_renderer`, `_physics`, `DebugDraw` | `sandbox` |
//! | E2 | `pragma_engine_ui`: immediate debug panels | `sandbox` |
//! | E3 | the editor library; `pragma_engine_editor`, the viewport contract (beside this crate) | `pragma-editor` |
//! | E4 | `pragma_engine_assets`, scenes, replay | `pragma-player` |
//!
//! [`modules`] adds the engine's modules for a platform window to an app; a binary adds its own
//! modules and runs the app with a [`PlatformRunner`](platform::PlatformRunner):
//!
//! ```
//! use pragma_engine::prelude::*;
//! use pragma_engine::pragma_platform::{PlatformBackend, ScriptedPlatform, WindowConfig};
//! use pragma_engine::renderer::{RenderBackend, RenderConfig};
//!
//! let mut platform = ScriptedPlatform::new();
//! let window = platform.create_window(&WindowConfig::new("pragma"))?;
//! // The null backend: no GPU needed here.
//! let render = RenderConfig::new(RenderBackend::Null { width: 64, height: 64 });
//! let builder = App::builder(AppConfig::default().with_workers(1))?;
//! let mut app = pragma_engine::modules(builder, &platform, window, render)?.build()?;
//! let summary = app.run(PlatformRunner::new(&mut platform, window).with_frame_limit(3))?;
//! assert_eq!(summary.frames, 3);
//! # Ok::<(), EngineError>(())
//! ```
#![forbid(unsafe_code)]

pub mod models;
pub use pragma_engine_assets as assets;
pub use pragma_engine_core::{
    self as core, DebugColor, DebugDraw, DebugGrid, DebugLayer, DebugLayers, EngineError,
    MainWindow, WindowRequests, WindowState, pragma_core, pragma_ecs, pragma_math, pragma_platform,
    pragma_runtime, register_platform_events,
};
pub use pragma_engine_input as input;
pub use pragma_engine_physics as physics;
pub use pragma_engine_platform as platform;
pub use pragma_engine_renderer as renderer;
pub use pragma_engine_ui as ui;

use pragma_engine_core::pragma_ecs::World;
use pragma_engine_core::pragma_platform::{PlatformBackend, WindowId};
use pragma_engine_core::pragma_runtime::prelude::AppBuilder;
use pragma_engine_renderer::RenderAssets;
use pragma_engine_renderer::pragma_renderer::core::RenderTarget;
use pragma_engine_ui::UiSink;

/// The items a binary or a game module uses, in one import: the runtime's prelude, the engine's
/// shared types and the modules.
pub mod prelude {
    pub use pragma_engine_core::pragma_runtime::prelude::*;
    pub use pragma_engine_core::{
        DebugColor, DebugDraw, DebugGrid, DebugLayer, DebugLayers, EngineError, WindowRequests,
        WindowState,
    };
    pub use pragma_engine_input::{Input, InputModule, KeyCode, MouseButton};
    pub use pragma_engine_physics::{Collider, PhysicsModule, PhysicsStats, RigidBody};
    pub use pragma_engine_platform::{PlatformModule, PlatformRunner};
    pub use pragma_engine_renderer::{
        Camera3d, Mesh3d, RenderAssets, RenderModule, RenderStats, ScreenCapture,
    };
    pub use pragma_engine_ui::pragma_ui::prelude::{Im, ImWidgets};
    pub use pragma_engine_ui::{Anchor, OverlayWidgets, UiCapture, UiModule, UiPanels, UiStats};
}

/// Adds the engine's modules for `window` of `platform` to `builder`: the runtime's transform
/// hierarchy and the platform, input, physics, renderer (E1) and UI (E2) modules, the UI drawn
/// on the renderer's main surface (and its capture mirror) through [`ui_sink`].
///
/// # Errors
///
/// The platform's error for an unknown window; the runtime's for a module that is already there.
pub fn modules(
    builder: AppBuilder,
    platform: &impl PlatformBackend,
    window: WindowId,
    render: renderer::RenderConfig,
) -> Result<AppBuilder, EngineError> {
    Ok(builder
        .module(pragma_runtime::transform::TransformModule::default())?
        .module(platform::PlatformModule::for_window(platform, window)?)?
        .module(input::InputModule::new())?
        .module(physics::PhysicsModule::default())?
        .module(renderer::RenderModule::new(render))?
        .module(ui::UiModule::new().with_sink(ui_sink))?)
}

/// Where the UI module draws: the renderer's commands of this frame, on the main window's
/// surface and, when captures are on, on its offscreen mirror. The glue between two sibling
/// integration modules, so it lives in the assembly (DECISIONS.md #2, #20).
#[must_use]
pub fn ui_sink(world: &mut World) -> Option<UiSink<'_>> {
    let assets = world.resource_mut::<RenderAssets>()?;
    let target = RenderTarget::Surface(assets.surface());
    let mirror = assets.capture_surface().map(RenderTarget::Surface);
    Some(UiSink::new(assets.commands(), target).with_mirror(mirror))
}
