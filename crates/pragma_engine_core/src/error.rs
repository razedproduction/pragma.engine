//! The error type of the engine assembly.

use pragma_core::base::BaseError;
use pragma_ecs::EcsError;
use pragma_platform::PlatformError;
use pragma_runtime::RuntimeError;

/// Every failure of the engine assembly.
///
/// Nothing in the engine's library crates panics: a failure is a value of this type, returned
/// from the call that observed it. The binaries show it and exit with a non-zero status
/// (DECISIONS.md #8). The enum is `#[non_exhaustive]`: it gains variants as the runtime, the
/// components and the integration modules join (stages E0–E4), so match it with a wildcard arm.
///
/// ```
/// use pragma_engine_core::EngineError;
/// use pragma_engine_core::pragma_core::base::HandlePool;
///
/// // Errors of pragma_core's primitives convert with `?`; a stale handle is one of them.
/// fn stale() -> Result<(), EngineError> {
///     let mut pool = HandlePool::new();
///     let id = pool.insert("window")?;
///     pool.remove(id)?;
///     pool.remove(id)?; // the second removal names a stale handle
///     Ok(())
/// }
/// let error = stale().unwrap_err();
/// assert!(error.is_stale_id());
/// assert!(!error.is_out_of_memory());
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EngineError {
    /// A primitive of pragma_core failed: a stale handle, an exhausted pool, out of memory.
    #[error(transparent)]
    Base(#[from] BaseError),
    /// The ECS failed: a schedule that does not build, a system that failed or panicked, a
    /// command that could not be applied.
    #[error(transparent)]
    Ecs(#[from] EcsError),
    /// The runtime failed: a module graph that does not build, a module that failed to start, a
    /// frame of an app that is not running.
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
    /// The platform failed: a window that cannot be created, a lost event loop.
    #[error(transparent)]
    Platform(#[from] PlatformError),
    /// A GPU or another device the engine needs is missing (no adapter can present to the
    /// window).
    #[error("{what} is not available")]
    Unavailable {
        /// What is missing.
        what: &'static str,
    },
}

impl EngineError {
    /// Whether an allocation failed. The operation that needed the memory was not applied.
    ///
    /// ```
    /// use pragma_engine_core::EngineError;
    /// use pragma_engine_core::pragma_core::base::BaseError;
    ///
    /// assert!(!EngineError::from(BaseError::CapacityExhausted).is_out_of_memory());
    /// ```
    #[must_use]
    pub fn is_out_of_memory(&self) -> bool {
        matches!(
            self,
            Self::Base(BaseError::OutOfMemory { .. })
                | Self::Ecs(EcsError::OutOfMemory { .. })
                | Self::Runtime(RuntimeError::OutOfMemory { .. })
        )
    }

    /// Whether an id named something that no longer exists (a closed window, a removed entity).
    #[must_use]
    pub fn is_stale_id(&self) -> bool {
        matches!(self, Self::Base(BaseError::StaleHandle { .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_of_the_foundation_convert_and_keep_their_message() {
        let base = BaseError::CapacityExhausted;
        let error = EngineError::from(base.clone());
        assert_eq!(error.to_string(), base.to_string());
        assert!(!error.is_out_of_memory());
        assert!(!error.is_stale_id());
    }
}
