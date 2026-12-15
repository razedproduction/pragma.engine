//! The frame's platform events as UI input events.

use pragma_engine_core::pragma_platform::{
    ButtonState, LogicalKey, Modifiers as PlatformModifiers, MouseButton, NamedKey,
    PhysicalPosition, PlatformEvent, ScrollDelta, WindowId,
};
use pragma_ui::core::geometry::Vec2;
use pragma_ui::core::input::{
    InputEvent, Key, KeyEvent, Modifiers, PointerButton, PointerEvent, PointerPhase, UserId,
    WheelDelta, WheelEvent,
};

/// The pointer, keyboard and window state the translation keeps between frames.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Translator {
    /// The main window; events of other windows are ignored. `None`: every window.
    window: Option<WindowId>,
    /// The pointer in physical pixels, once it moved over the window.
    pointer: Option<PhysicalPosition>,
    modifiers: Modifiers,
    /// Physical pixels per logical pixel.
    pub(crate) scale_factor: f64,
    /// The window's inner size in physical pixels.
    pub(crate) size: (u32, u32),
}

impl Translator {
    pub(crate) fn new(window: Option<WindowId>, size: (u32, u32), scale_factor: f64) -> Self {
        Self {
            window,
            pointer: None,
            modifiers: Modifiers::NONE,
            scale_factor: sane_scale(scale_factor),
            size,
        }
    }

    /// The pointer in logical pixels.
    fn logical(&self, position: PhysicalPosition) -> Vec2 {
        let scale = self.scale_factor;
        Vec2::new((position.x / scale) as f32, (position.y / scale) as f32)
    }

    fn pointer_at(&self) -> Vec2 {
        self.pointer.map_or(Vec2::ZERO, |p| self.logical(p))
    }

    /// Translates one event, appending what the UI sees to `out`.
    pub(crate) fn translate(&mut self, event: &PlatformEvent, out: &mut Vec<InputEvent>) {
        if let (Some(window), Some(of)) = (self.window, event.window())
            && window != of
        {
            return;
        }
        let mut push = |event: InputEvent| {
            if out.try_reserve(1).is_ok() {
                out.push(event);
            }
        };
        match event {
            PlatformEvent::Resized { size, .. } => self.size = (size.width, size.height),
            PlatformEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor = sane_scale(*scale_factor);
                // The pointer did not move on the screen, but its logical position did.
                if self.pointer.is_some() {
                    push(PointerEvent::moved(self.pointer_at()).into());
                }
            }
            PlatformEvent::Focused { focused, .. } => push(InputEvent::WindowFocus(*focused)),
            PlatformEvent::CursorMoved { position, .. } => {
                self.pointer = Some(*position);
                let event = PointerEvent::moved(self.logical(*position));
                push(event.with_modifiers(self.modifiers).into());
            }
            PlatformEvent::CursorLeft { .. } => {
                if self.pointer.take().is_some() {
                    push(PointerEvent::new(PointerPhase::Left, Vec2::ZERO).into());
                }
            }
            PlatformEvent::MouseButton { button, state, .. } => {
                let button = pointer_button(*button);
                let at = self.pointer_at();
                let event = match state {
                    ButtonState::Pressed => PointerEvent::pressed(at, button),
                    ButtonState::Released => PointerEvent::released(at, button),
                };
                push(event.with_modifiers(self.modifiers).into());
            }
            PlatformEvent::MouseWheel { delta, .. } => {
                let delta = match *delta {
                    ScrollDelta::Lines { x, y } => WheelDelta::Lines(Vec2::new(x, y)),
                    ScrollDelta::Pixels { x, y } => {
                        let scale = self.scale_factor;
                        WheelDelta::Pixels(Vec2::new((x / scale) as f32, (y / scale) as f32))
                    }
                    _ => return,
                };
                let event = WheelEvent::new(self.pointer_at(), delta);
                push(event.with_modifiers(self.modifiers).into());
            }
            PlatformEvent::ModifiersChanged { modifiers, .. } => {
                self.modifiers = ui_modifiers(*modifiers);
            }
            PlatformEvent::Key { event, .. } => {
                let key = ui_key(&event.logical_key);
                let ui = match event.state {
                    ButtonState::Pressed => KeyEvent::pressed(key),
                    ButtonState::Released => KeyEvent::released(key),
                };
                let ui = ui.with_modifiers(self.modifiers);
                push(if event.repeat { ui.as_repeat() } else { ui }.into());
            }
            // Control characters arrive as keys.
            PlatformEvent::TextInput { text, .. }
                if !text.is_empty() && !text.chars().any(char::is_control) =>
            {
                push(InputEvent::Text {
                    user: UserId::PRIMARY,
                    text: text.clone(),
                });
            }
            _ => {}
        }
    }
}

/// A scale factor the UI can use: positive and finite, else 1.
fn sane_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn pointer_button(button: MouseButton) -> PointerButton {
    match button {
        MouseButton::Left => PointerButton::Primary,
        MouseButton::Right => PointerButton::Secondary,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Back => PointerButton::Back,
        MouseButton::Forward => PointerButton::Forward,
        MouseButton::Other(n) => PointerButton::Other(n),
        _ => PointerButton::Other(u16::MAX),
    }
}

fn ui_modifiers(modifiers: PlatformModifiers) -> Modifiers {
    let mut out = Modifiers::NONE;
    if modifiers.shift() {
        out |= Modifiers::SHIFT;
    }
    if modifiers.control() {
        out |= Modifiers::CTRL;
    }
    if modifiers.alt() {
        out |= Modifiers::ALT;
    }
    if modifiers.super_key() {
        out |= Modifiers::META;
    }
    out
}

/// The UI's key for a logical key: named keys the UI knows, the first character of a character
/// key, else `Unidentified`.
fn ui_key(key: &LogicalKey) -> Key {
    match key {
        LogicalKey::Named(named) => named_key(*named),
        LogicalKey::Character(text) => text
            .chars()
            .next()
            .map_or(Key::Unidentified, Key::Character),
        _ => Key::Unidentified,
    }
}

fn named_key(key: NamedKey) -> Key {
    match key {
        NamedKey::Enter => Key::Enter,
        NamedKey::Tab => Key::Tab,
        NamedKey::Escape => Key::Escape,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Delete => Key::Delete,
        NamedKey::Insert => Key::Insert,
        NamedKey::Space => Key::Space,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::ArrowUp => Key::ArrowUp,
        NamedKey::ArrowDown => Key::ArrowDown,
        NamedKey::ArrowLeft => Key::ArrowLeft,
        NamedKey::ArrowRight => Key::ArrowRight,
        NamedKey::Shift => Key::Shift,
        NamedKey::Control => Key::Control,
        NamedKey::Alt => Key::Alt,
        NamedKey::Meta | NamedKey::Super => Key::Meta,
        NamedKey::ContextMenu => Key::ContextMenu,
        other => other
            .name()
            .strip_prefix('F')
            .and_then(|n| n.parse::<u8>().ok())
            .map_or(Key::Unidentified, Key::F),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pragma_engine_core::pragma_platform::{KeyCode, KeyEvent as PKey, PhysicalKey};

    const W: WindowId = WindowId::from_raw(1);

    fn run(t: &mut Translator, events: &[PlatformEvent]) -> Vec<InputEvent> {
        let mut out = Vec::new();
        for e in events {
            t.translate(e, &mut out);
        }
        out
    }

    #[test]
    fn pointer_positions_are_logical_and_follow_the_scale_factor() {
        let mut t = Translator::new(Some(W), (800, 600), 2.0);
        let out = run(
            &mut t,
            &[
                PlatformEvent::CursorMoved {
                    window: W,
                    position: PhysicalPosition { x: 200.0, y: 100.0 },
                },
                PlatformEvent::MouseButton {
                    window: W,
                    button: MouseButton::Left,
                    state: ButtonState::Pressed,
                },
                PlatformEvent::ScaleFactorChanged {
                    window: W,
                    scale_factor: 1.0,
                },
            ],
        );
        let positions: Vec<_> = out
            .iter()
            .filter_map(|e| match e {
                InputEvent::Pointer(p) => Some((p.phase, p.position)),
                _ => None,
            })
            .collect();
        assert_eq!(
            positions,
            [
                (PointerPhase::Moved, Vec2::new(100.0, 50.0)),
                (
                    PointerPhase::Pressed(PointerButton::Primary),
                    Vec2::new(100.0, 50.0)
                ),
                (PointerPhase::Moved, Vec2::new(200.0, 100.0)),
            ]
        );
    }

    #[test]
    fn keys_text_and_other_windows() {
        let mut t = Translator::new(Some(W), (800, 600), 1.0);
        let key = PKey::new(
            PhysicalKey::Code(KeyCode::Tab),
            LogicalKey::Named(NamedKey::Tab),
            ButtonState::Pressed,
        );
        let out = run(
            &mut t,
            &[
                PlatformEvent::Key {
                    window: W,
                    event: key.clone(),
                },
                PlatformEvent::Key {
                    window: WindowId::from_raw(2),
                    event: key,
                },
                PlatformEvent::TextInput {
                    window: W,
                    text: "ж".to_owned(),
                },
                PlatformEvent::TextInput {
                    window: W,
                    text: "\u{8}".to_owned(),
                },
            ],
        );
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(matches!(&out.first(), Some(InputEvent::Key(k)) if k.key == Key::Tab));
        assert!(matches!(&out.get(1), Some(InputEvent::Text { text, .. }) if text == "ж"));
        assert_eq!(named_key(NamedKey::F5), Key::F(5));
    }
}
