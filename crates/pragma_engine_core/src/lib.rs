//! The foundation of the pragma engine assembly.
//!
//! **Status: M0, repository foundation.** This crate holds the engine's error type. The rest
//! lands stage by stage (`docs/roadmap.md` in the repository):
//!
//! - **`DebugDraw`** (stage E1): lines, boxes, spheres and arrows per layer, written by any
//!   system and drawn by the renderer's debug shapes (DECISIONS.md #5).
//! - **Shared types of the integration modules** (E1–E4): what more than one
//!   `pragma_engine_<component>` crate needs, so the modules stay siblings (DECISIONS.md #2).
//!
//! It re-exports [`pragma_core`] and [`pragma_ecs`], so every crate of the engine uses the same
//! versions.
#![forbid(unsafe_code)]

mod error;

pub use error::EngineError;
pub use pragma_core;
pub use pragma_ecs;
