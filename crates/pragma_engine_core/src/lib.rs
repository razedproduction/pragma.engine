//! The foundation of the pragma engine assembly.
//!
//! **Status: E1, the sandbox.** This crate holds what more than one integration module
//! (`pragma_engine_<component>`) needs, so the modules stay siblings (DECISIONS.md #2, #9):
//!
//! - [`EngineError`], the error of the assembly and the binaries;
//! - [`DebugDraw`]: lines, arrows, boxes, spheres, capsules and the grid per [`DebugLayer`],
//!   written by any system and drawn by the renderer's debug shapes in the same frame
//!   (DECISIONS.md #5);
//! - the main window as the modules see it: [`MainWindow`] (handles for surfaces),
//!   [`WindowState`] and the frame's [`WindowRequests`] (cursor, control events for the next
//!   frame); the frame's platform events are runtime events (`EventReader<PlatformEvent>`,
//!   [`register_platform_events`]).
//!
//! It re-exports [`pragma_core`], [`pragma_ecs`], [`pragma_math`], [`pragma_platform`] and
//! [`pragma_runtime`], so every crate of the engine uses the same versions.
#![forbid(unsafe_code)]

mod debug;
mod error;
mod window;

pub use debug::{DebugColor, DebugDraw, DebugGrid, DebugItem, DebugLayer, DebugLayers, DebugShape};
pub use error::EngineError;
pub use window::{MainWindow, WindowRequests, WindowState, register_platform_events};

pub use pragma_core;
pub use pragma_ecs;
pub use pragma_math;
pub use pragma_platform;
pub use pragma_runtime;
