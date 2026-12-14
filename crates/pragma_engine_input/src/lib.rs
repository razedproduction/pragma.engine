//! The input integration module of the pragma engine (DECISIONS.md #2).
//!
//! [`InputModule`] (`"pragma.input"`) keeps pragma_input's [`Input`] as a world resource: at the
//! start of every frame (`PreUpdate`) it starts the input frame and applies the frame's platform
//! events (sent by pragma_engine_platform's runner through the runtime's `FrameInput::events`,
//! read as `EventReader<PlatformEvent>`), so every system of `FixedUpdate`, `Update` and later
//! reads the keyboard and mouse state of this frame:
//!
//! ```
//! use pragma_engine_input::{Input, InputModule, KeyCode};
//! use pragma_engine_core::pragma_platform::{
//!     ButtonState, KeyCode as Key, KeyEvent, LogicalKey, PhysicalKey, PlatformEvent, WindowId,
//! };
//! use pragma_engine_core::pragma_runtime::prelude::*;
//!
//! let mut app = App::builder(AppConfig::default().with_workers(1))?
//!     .module(InputModule::default())?
//!     .build()?;
//! app.start()?;
//!
//! // What the platform runner does: the frame's events into the frame's input.
//! let mut input = FrameInput::new();
//! input.events.send(PlatformEvent::Key {
//!     window: WindowId::from_raw(1),
//!     event: KeyEvent::new(PhysicalKey::Code(Key::Space), LogicalKey::Unidentified, ButtonState::Pressed),
//! })?;
//! app.frame(&mut input)?;
//! let input = app.world().resource::<Input>().ok_or("no input")?;
//! assert!(input.keyboard().just_pressed(KeyCode::Space));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! When the window loses the focus, every key and button is released, so a key held while
//! switching windows does not stay down.
#![forbid(unsafe_code)]

use pragma_engine_core::pragma_ecs::{EcsError, EventReader, ResMut};
use pragma_engine_core::pragma_platform::PlatformEvent;
use pragma_engine_core::pragma_runtime::prelude::{
    BuildCx, Dependency, Module, Phase, RuntimeError,
};
use pragma_engine_core::register_platform_events;
use pragma_input_platform::PlatformInput;

pub use pragma_input::*;

/// The module's name.
pub const NAME: &str = "pragma.input";

/// The input integration module: [`Input`] as a world resource, updated in `PreUpdate`.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct InputModule;

impl InputModule {
    /// The module.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Module for InputModule {
    fn name(&self) -> &'static str {
        NAME
    }

    fn dependencies(&self) -> &[Dependency] {
        // The platform runner sends the events; without it (tests, tools) whoever owns the loop
        // does.
        const DEPENDENCIES: &[Dependency] = &[Dependency::optional("pragma.platform")];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        register_platform_events(world);
        world.insert_resource(Input::new());
        cx.add_system(Phase::PreUpdate, "update", update)?;
        Ok(())
    }
}

/// Starts the input frame and applies the frame's window events.
fn update(
    mut input: ResMut<Input>,
    mut events: EventReader<PlatformEvent>,
) -> Result<(), EcsError> {
    input.begin_frame();
    for event in events.read() {
        if let PlatformEvent::Focused { focused: false, .. } = event {
            input.release_all();
        } else {
            input.apply_platform_event(event);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pragma_engine_core::pragma_platform::{
        ButtonState, KeyCode as Key, KeyEvent, LogicalKey, PhysicalKey, WindowId,
    };
    use pragma_engine_core::pragma_runtime::prelude::{App, AppConfig, FrameInput};

    fn key(state: ButtonState) -> PlatformEvent {
        PlatformEvent::Key {
            window: WindowId::from_raw(1),
            event: KeyEvent::new(
                PhysicalKey::Code(Key::KeyW),
                LogicalKey::Unidentified,
                state,
            ),
        }
    }

    fn frame(app: &mut App, events: &[PlatformEvent]) -> Result<(), Box<dyn std::error::Error>> {
        let mut input = FrameInput::new();
        for event in events {
            input.events.send(event.clone())?;
        }
        app.frame(&mut input)?;
        Ok(())
    }

    #[test]
    fn keys_are_held_across_frames_and_released_on_focus_loss()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::builder(AppConfig::default().with_workers(1))?
            .module(InputModule::new())?
            .build()?;
        app.start()?;
        frame(&mut app, &[key(ButtonState::Pressed)])?;
        frame(&mut app, &[])?;
        let held = |app: &App| {
            app.world()
                .resource::<Input>()
                .is_some_and(|i| i.keyboard().pressed(KeyCode::KeyW))
        };
        assert!(held(&app));
        frame(
            &mut app,
            &[PlatformEvent::Focused {
                window: WindowId::from_raw(1),
                focused: false,
            }],
        )?;
        assert!(!held(&app));
        Ok(())
    }
}
