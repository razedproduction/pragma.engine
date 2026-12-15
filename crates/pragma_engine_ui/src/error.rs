//! The module's errors.

use pragma_ui::UiError;
use pragma_ui_renderer::BridgeError;

/// What can go wrong in the UI module: a fault of the module in the runtime's report; the next
/// frame tries again.
///
/// ```
/// use pragma_engine_ui::UiModuleError;
///
/// let error = UiModuleError::NotStarted;
/// assert!(error.to_string().contains("not started"));
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum UiModuleError {
    /// The UI failed to start or to run a frame.
    #[error("pragma.ui: {0}")]
    Ui(#[from] UiError),
    /// The UI's output is not a valid renderer frame.
    #[error("pragma.ui: the renderer bridge: {0}")]
    Bridge(#[from] BridgeError),
    /// A frame ran before the module started.
    #[error("pragma.ui: the module has not started")]
    NotStarted,
}

impl From<UiModuleError> for pragma_engine_core::pragma_runtime::prelude::RuntimeError {
    fn from(error: UiModuleError) -> Self {
        Self::custom(error)
    }
}
