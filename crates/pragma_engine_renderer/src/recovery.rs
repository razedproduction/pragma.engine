//! When to try again after the GPU device was lost, and when to give up (DECISIONS.md #39).

use std::sync::Arc;
use std::time::Duration;

use crate::RenderModuleError;

/// The waits before each try, in the frames' real time. A driver that restarts needs a moment
/// before it makes devices again; the first try is at once.
const WAITS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

/// A device that worked this long starts with every try again. Until then a new loss counts on:
/// a scene that hangs the GPU kills each new device after a few frames.
const STABLE: Duration = Duration::from_secs(10);

/// What to do about a lost device in this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Not yet.
    Wait,
    /// Make a new device now.
    Try,
}

/// The state of the device and the tries used up.
#[derive(Debug, Default)]
pub(crate) struct Recovery {
    /// Why there is no device, while there is none.
    error: Option<Arc<RenderModuleError>>,
    /// Tries since the device last worked for [`STABLE`].
    attempts: u32,
    /// The time since the last try, or since the device came back.
    since: Duration,
}

impl Recovery {
    /// A frame begins, `delta` after the one before.
    pub(crate) fn advance(&mut self, delta: Duration) {
        self.since = self.since.saturating_add(delta);
        if self.error.is_none() && self.since >= STABLE {
            self.attempts = 0;
        }
    }

    pub(crate) fn is_lost(&self) -> bool {
        self.error.is_some()
    }

    /// The device was lost, or a try to replace it failed.
    pub(crate) fn lost(&mut self, error: RenderModuleError) {
        self.error = Some(Arc::new(error));
    }

    /// The device is back.
    pub(crate) fn recovered(&mut self) {
        self.error = None;
    }

    /// What to do in this frame; counts the try it asks for.
    ///
    /// # Errors
    ///
    /// [`RenderModuleError::DeviceLost`] once every try is used up, from then on every time.
    pub(crate) fn step(&mut self) -> Result<Next, RenderModuleError> {
        self.gave_up()?;
        if self.wait().is_some_and(|wait| self.since < wait) {
            return Ok(Next::Wait);
        }
        self.attempts = self.attempts.saturating_add(1);
        self.since = Duration::ZERO;
        Ok(Next::Try)
    }

    /// The error of a device that is lost with every try used up.
    pub(crate) fn gave_up(&self) -> Result<(), RenderModuleError> {
        match &self.error {
            Some(source) if self.wait().is_none() => Err(RenderModuleError::DeviceLost {
                attempts: self.attempts,
                source: Arc::clone(source),
            }),
            _ => Ok(()),
        }
    }

    /// The wait before the next try; `None` when there is none left.
    fn wait(&self) -> Option<Duration> {
        let attempt = usize::try_from(self.attempts).ok()?;
        WAITS.get(attempt).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(50);

    /// Advances until the next try, in frames.
    fn frames_to_try(recovery: &mut Recovery) -> Result<u32, RenderModuleError> {
        for frame in 0..1000 {
            if recovery.step()? == Next::Try {
                return Ok(frame);
            }
            recovery.advance(FRAME);
        }
        Ok(u32::MAX)
    }

    #[test]
    fn tries_wait_longer_each_time_and_end() -> Result<(), RenderModuleError> {
        let mut recovery = Recovery::default();
        for frames in [0, 5, 10, 20, 40] {
            recovery.lost(RenderModuleError::NoAdapter);
            assert_eq!(frames_to_try(&mut recovery)?, frames);
        }
        // The last try is still open: it may bring the device back.
        recovery.recovered();
        assert!(recovery.gave_up().is_ok());
        recovery.lost(RenderModuleError::NoAdapter);
        for _ in 0..2 {
            let error = recovery.step();
            assert!(
                matches!(&error, Err(RenderModuleError::DeviceLost { attempts: 5, source, .. })
                    if matches!(**source, RenderModuleError::NoAdapter)),
                "{error:?}"
            );
            recovery.advance(STABLE);
        }
        Ok(())
    }

    #[test]
    fn only_a_device_that_worked_for_a_while_gives_the_tries_back() -> Result<(), RenderModuleError>
    {
        let mut recovery = Recovery::default();
        for wait in [0, 5] {
            recovery.lost(RenderModuleError::NoAdapter);
            assert_eq!(frames_to_try(&mut recovery)?, wait);
            recovery.recovered();
        }
        recovery.advance(STABLE);
        recovery.lost(RenderModuleError::NoAdapter);
        assert_eq!(frames_to_try(&mut recovery)?, 0);
        Ok(())
    }
}
