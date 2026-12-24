//! The module's errors.

use std::sync::Arc;

use pragma_engine_core::pragma_runtime::prelude::RuntimeError;
use pragma_renderer::RenderError;
use pragma_renderer::pragma_rhi::{ProviderError, RhiError};

/// What can go wrong in [`RenderModule`](crate::RenderModule). It reaches the runtime as a fault
/// of the module ([`RuntimeError::Custom`] with this error's message).
///
/// ```
/// use pragma_engine_renderer::RenderModuleError;
/// use pragma_engine_core::pragma_runtime::prelude::RuntimeError;
///
/// let error = RuntimeError::from(RenderModuleError::NoWindow);
/// assert!(error.to_string().contains("main window"));
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RenderModuleError {
    /// The window backend was chosen but the world has no `MainWindow` (the platform runner
    /// inserts it before the app is built).
    #[error("the renderer needs the main window: insert `MainWindow` before building the app")]
    NoWindow,
    /// No GPU adapter can present to the window.
    #[error("no GPU adapter can present to the window")]
    NoAdapter,
    /// Vulkan is not there (no loader, no driver, a version below 1.2) or its adapters cannot be
    /// listed.
    #[error("native Vulkan is not available: {0}")]
    Provider(#[from] ProviderError),
    /// The device was lost and did not come back in the tries that recovery has (DECISIONS.md #39). The
    /// renderer draws nothing any more; every later frame reports this again.
    #[error("the GPU device was lost, recovery gave up after {attempts} tries: {source}")]
    #[non_exhaustive]
    DeviceLost {
        /// The tries since the device last worked for a while.
        attempts: u32,
        /// Why the last one failed.
        source: Arc<RenderModuleError>,
    },
    /// The renderer failed.
    #[error(transparent)]
    Render(#[from] RenderError),
    /// The RHI failed outside the renderer (creating the surface).
    #[error(transparent)]
    Rhi(#[from] RhiError),
}

impl From<RenderModuleError> for RuntimeError {
    fn from(error: RenderModuleError) -> Self {
        RuntimeError::custom(format_args!("pragma.render: {error}"))
    }
}
