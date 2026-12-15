//! Widgets over the game's picture: a transparent overlay and floating windows.

use core::panic::Location;
use std::sync::Arc;

use pragma_ui::core::length::pct;
use pragma_ui::core::tree::NodeKind;
use pragma_ui::prelude::{Behavior, Cx, HandlerResult, Im, ImWidgets, Style, StyleRules, UiEvent};
use pragma_ui::style::PointerEvents;

/// Where a [`floating`](OverlayWidgets::floating) window sits, in logical pixels from a corner
/// of the viewport.
///
/// ```
/// use pragma_engine_ui::Anchor;
///
/// assert_ne!(Anchor::TopLeft(8.0, 8.0), Anchor::TopRight(8.0, 8.0));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Anchor {
    /// `(x, y)` from the top-left corner.
    TopLeft(f32, f32),
    /// `(x, y)` from the top-right corner.
    TopRight(f32, f32),
    /// `(x, y)` from the bottom-left corner.
    BottomLeft(f32, f32),
    /// `(x, y)` from the bottom-right corner.
    BottomRight(f32, f32),
}

impl Anchor {
    /// The insets: top, right, bottom, left.
    fn insets(self) -> [Option<f32>; 4] {
        match self {
            Self::TopLeft(x, y) => [Some(y), None, None, Some(x)],
            Self::TopRight(x, y) => [Some(y), Some(x), None, None],
            Self::BottomLeft(x, y) => [None, None, Some(y), Some(x)],
            Self::BottomRight(x, y) => [None, Some(x), Some(y), None],
        }
    }
}

/// A behavior that does nothing but makes its node a pointer target: the pointer over a
/// floating window is the UI's ([`UiCapture::pointer`](crate::UiCapture::pointer)), not the
/// game's, even over the window's empty areas.
#[derive(Debug, Default)]
struct PointerTarget;

impl Behavior for PointerTarget {
    fn name(&self) -> &'static str {
        "pragma.ui.pointer_target"
    }

    fn on_event(&mut self, _cx: &mut Cx<'_>, _event: &UiEvent<'_>) -> HandlerResult {
        Ok(())
    }
}

/// The styles of the overlay and of the floating windows by anchor, created once per UI (the
/// same `Arc` every frame, so an unchanged window is not styled again).
#[derive(Debug, Default)]
struct OverlayStyles {
    overlay: Option<Arc<StyleRules>>,
    floating: Vec<(Anchor, Arc<StyleRules>)>,
}

fn overlay_style(im: &mut Im<'_>) -> Arc<StyleRules> {
    let make = || {
        Arc::new(StyleRules::new(
            Style::new()
                .stack()
                .size(pct(100.0), pct(100.0))
                .pointer_events(PointerEvents::None),
        ))
    };
    match im.resource_or_insert_with(OverlayStyles::default) {
        Some(styles) => Arc::clone(styles.overlay.get_or_insert_with(make)),
        None => make(),
    }
}

fn floating_style(im: &mut Im<'_>, anchor: Anchor) -> Arc<StyleRules> {
    let make = || {
        let [top, right, bottom, left] = anchor.insets();
        Arc::new(StyleRules::new(
            Style::new().column().absolute(top, right, bottom, left),
        ))
    };
    let Some(styles) = im.resource_or_insert_with(OverlayStyles::default) else {
        return make();
    };
    if let Some((_, rules)) = styles.floating.iter().find(|(a, _)| *a == anchor) {
        return Arc::clone(rules);
    }
    let rules = make();
    // A few anchors per UI; a game that animates its anchors makes new rules each frame.
    if styles.floating.len() < 64 {
        styles.floating.push((anchor, Arc::clone(&rules)));
    }
    rules
}

/// Widgets for UI drawn over the game's picture, on top of the themed widgets of
/// [`ImWidgets`].
///
/// ```
/// use pragma_engine_ui::{Anchor, OverlayWidgets};
/// use pragma_engine_ui::pragma_ui::prelude::*;
/// use pragma_engine_ui::pragma_ui::core::geometry::Size;
///
/// let mut ui = Ui::new(UiSettings::default())?;
/// let pool = ThreadPool::new(PoolConfig::default().with_workers(1))?;
/// let input = UiInput::new(0.0, Size::new(640.0, 360.0));
/// let mut stats = None;
/// let output = ui.frame_with(&pool, &input, |im| {
///     im.overlay(|im| {
///         im.floating("Stats", Anchor::TopLeft(8.0, 8.0), |im| {
///             stats = Some(im.label("60 fps").node);
///         });
///     });
/// })?;
/// assert!(!output.mesh.is_empty());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait OverlayWidgets {
    /// A layer the size of the viewport without a background: the game's picture shows where it
    /// has no windows, and the pointer passes through to the game there.
    fn overlay<R>(&mut self, f: impl FnOnce(&mut Im<'_>) -> R) -> R;

    /// A themed [`window`](ImWidgets::window) at `anchor`, sized to its content, that takes the
    /// pointer over its whole area.
    fn floating<R>(&mut self, title: &str, anchor: Anchor, f: impl FnOnce(&mut Im<'_>) -> R) -> R;
}

impl OverlayWidgets for Im<'_> {
    #[track_caller]
    fn overlay<R>(&mut self, f: impl FnOnce(&mut Im<'_>) -> R) -> R {
        let rules = overlay_style(self);
        let node = self.node_at(NodeKind::Element, Location::caller());
        self.style(node, &rules);
        self.children(node, f)
    }

    #[track_caller]
    fn floating<R>(&mut self, title: &str, anchor: Anchor, f: impl FnOnce(&mut Im<'_>) -> R) -> R {
        let rules = floating_style(self, anchor);
        let node = self.node_at(NodeKind::Element, Location::caller());
        self.style(node, &rules);
        self.attach_once(node, PointerTarget::default);
        self.children(node, |im| im.window(title, f))
    }
}
