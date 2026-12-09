//! The pragma engine: the runtime, the components and the editor assembled into one application.
//!
//! **Status: M0, repository foundation.** This crate is the assembly the binaries build on. It
//! re-exports [`pragma_engine_core`] today; the app with its integration modules joins in stage
//! E1 (`docs/roadmap.md` in the repository):
//!
//! | Stage | Joins | Binary |
//! |---|---|---|
//! | E0 | the platform and `pragma_rhi`: a window cleared every frame | example `clear` |
//! | E1 | the runtime, `pragma_engine_platform`, `_input`, `_renderer`, `_physics`, `DebugDraw` | `sandbox` |
//! | E2 | `pragma_engine_ui`: immediate debug panels | `sandbox` |
//! | E3 | the editor library and the viewport contract | `pragma-editor` |
//! | E4 | `pragma_engine_assets`, scenes, replay | `pragma-player` |
//!
//! ```
//! use pragma_engine::EngineError;
//! use pragma_engine::pragma_core::base::BaseError;
//!
//! let error = EngineError::from(BaseError::CapacityExhausted);
//! assert!(!error.is_out_of_memory());
//! ```
#![forbid(unsafe_code)]

pub use pragma_engine_core::{self as core, EngineError, pragma_core, pragma_ecs};
