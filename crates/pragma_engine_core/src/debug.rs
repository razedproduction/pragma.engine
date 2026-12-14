//! `DebugDraw`: immediate debug shapes per layer, written by any system (DECISIONS.md #5).

use pragma_math::{DVec3, Quat, Vec3};

/// A linear RGBA color of a debug shape, shown as given (display-referred), whatever the
/// exposure. Alpha is the opacity.
///
/// ```
/// use pragma_engine_core::DebugColor;
///
/// let half = DebugColor::rgb(1.0, 0.5, 0.0).with_alpha(0.5);
/// assert_eq!(half.a, 0.5);
/// assert_eq!(DebugColor::RED, DebugColor::rgb(1.0, 0.0, 0.0));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DebugColor {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
    /// Opacity.
    pub a: f32,
}

impl DebugColor {
    /// Opaque white.
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);
    /// Opaque red.
    pub const RED: Self = Self::rgb(1.0, 0.0, 0.0);
    /// Opaque green.
    pub const GREEN: Self = Self::rgb(0.0, 1.0, 0.0);
    /// Opaque blue.
    pub const BLUE: Self = Self::rgb(0.0, 0.0, 1.0);
    /// Opaque yellow.
    pub const YELLOW: Self = Self::rgb(1.0, 1.0, 0.0);
    /// Opaque cyan.
    pub const CYAN: Self = Self::rgb(0.0, 1.0, 1.0);
    /// Opaque magenta.
    pub const MAGENTA: Self = Self::rgb(1.0, 0.0, 1.0);
    /// Opaque orange.
    pub const ORANGE: Self = Self::rgb(1.0, 0.5, 0.0);

    /// A color with opacity `a`.
    #[must_use]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// An opaque color.
    #[must_use]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::new(r, g, b, 1.0)
    }

    /// The same color with opacity `a`.
    #[must_use]
    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

/// A debug layer: shapes are drawn on a layer, and a layer is shown or hidden as a whole (the
/// sandbox's keyboard toggles). There are [`DebugLayer::COUNT`] layers; the first few are named
/// by the engine, the rest are free for games.
///
/// ```
/// use pragma_engine_core::DebugLayer;
///
/// let mine = DebugLayer::new(12).ok_or("no such layer")?;
/// assert_eq!(mine.index(), 12);
/// assert!(DebugLayer::new(DebugLayer::COUNT).is_none());
/// assert_eq!(DebugLayer::PHYSICS_COLLIDERS.name(), "physics colliders");
/// # Ok::<(), &str>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DebugLayer(u8);

impl DebugLayer {
    /// The number of layers.
    pub const COUNT: u8 = 32;
    /// Shapes of games and tools that name no layer.
    pub const DEFAULT: Self = Self(0);
    /// The infinite grid.
    pub const GRID: Self = Self(1);
    /// Physics colliders (pragma_engine_physics).
    pub const PHYSICS_COLLIDERS: Self = Self(2);
    /// Physics contact points and normals (pragma_engine_physics).
    pub const PHYSICS_CONTACTS: Self = Self(3);
    /// World axes, cameras and other helpers of the tools.
    pub const GIZMOS: Self = Self(4);
    /// The first layer the engine does not use.
    pub const FIRST_FREE: Self = Self(8);

    /// Layer `index`, or `None` from [`COUNT`](Self::COUNT) on.
    #[must_use]
    pub const fn new(index: u8) -> Option<Self> {
        if index < Self::COUNT {
            Some(Self(index))
        } else {
            None
        }
    }

    /// The layer's index.
    #[must_use]
    pub const fn index(self) -> u8 {
        self.0
    }

    /// A short name: the engine's layers by what they show, the others `"user"`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self.0 {
            0 => "default",
            1 => "grid",
            2 => "physics colliders",
            3 => "physics contacts",
            4 => "gizmos",
            _ => "user",
        }
    }

    const fn bit(self) -> u32 {
        1_u32 << (self.0 % Self::COUNT)
    }
}

/// A set of [`DebugLayer`]s.
///
/// ```
/// use pragma_engine_core::{DebugLayer, DebugLayers};
///
/// let mut layers = DebugLayers::ALL;
/// layers.set(DebugLayer::PHYSICS_CONTACTS, false);
/// assert!(!layers.contains(DebugLayer::PHYSICS_CONTACTS));
/// assert!(layers.toggle(DebugLayer::PHYSICS_CONTACTS));
/// assert_eq!(layers, DebugLayers::ALL);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DebugLayers(u32);

impl DebugLayers {
    /// Every layer.
    pub const ALL: Self = Self(u32::MAX);
    /// No layer.
    pub const NONE: Self = Self(0);

    /// Whether `layer` is in the set.
    #[must_use]
    pub const fn contains(self, layer: DebugLayer) -> bool {
        self.0 & layer.bit() != 0
    }

    /// Adds or removes `layer`.
    pub fn set(&mut self, layer: DebugLayer, on: bool) {
        if on {
            self.0 |= layer.bit();
        } else {
            self.0 &= !layer.bit();
        }
    }

    /// Flips `layer`; returns whether it is in the set now.
    pub fn toggle(&mut self, layer: DebugLayer) -> bool {
        self.0 ^= layer.bit();
        self.contains(layer)
    }
}

impl Default for DebugLayers {
    fn default() -> Self {
        Self::ALL
    }
}

/// The infinite grid on a horizontal plane, drawn per pixel with a distance fade.
///
/// ```
/// let grid = pragma_engine_core::DebugGrid::default();
/// assert_eq!(grid.cell, 1.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugGrid {
    /// The plane's height (world `y`), in metres.
    pub height: f64,
    /// The size of a cell in metres.
    pub cell: f32,
    /// Every how many cells a major line is drawn.
    pub major_every: u32,
    /// The minor lines' color.
    pub color: DebugColor,
    /// The major lines' color.
    pub major_color: DebugColor,
    /// The distance from the camera at which the grid has faded out.
    pub fade_distance: f32,
}

impl Default for DebugGrid {
    fn default() -> Self {
        Self {
            height: 0.0,
            cell: 1.0,
            major_every: 10,
            color: DebugColor::new(0.5, 0.5, 0.5, 0.35),
            major_color: DebugColor::new(0.8, 0.8, 0.8, 0.6),
            fade_distance: 150.0,
        }
    }
}

/// A debug shape in large-world (`f64`) positions.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum DebugShape {
    /// A segment.
    Line {
        /// Start.
        from: DVec3,
        /// End.
        to: DVec3,
    },
    /// A segment with an arrow head at `to`.
    Arrow {
        /// Tail.
        from: DVec3,
        /// Head.
        to: DVec3,
    },
    /// An oriented box.
    Box {
        /// Center.
        center: DVec3,
        /// Half the size along each local axis.
        half_extents: Vec3,
        /// Orientation.
        rotation: Quat,
    },
    /// A sphere.
    Sphere {
        /// Center.
        center: DVec3,
        /// Radius.
        radius: f32,
    },
    /// A circle.
    Circle {
        /// Center.
        center: DVec3,
        /// The circle's plane normal.
        normal: Vec3,
        /// Radius.
        radius: f32,
    },
    /// A capsule along local `y`.
    Capsule {
        /// Center.
        center: DVec3,
        /// Orientation.
        rotation: Quat,
        /// Half the distance between the hemispheres' centers.
        half_height: f32,
        /// Radius.
        radius: f32,
    },
    /// The infinite grid; one per frame (the last one wins).
    Grid(DebugGrid),
}

/// One recorded shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugItem {
    /// The layer it was drawn on.
    pub layer: DebugLayer,
    /// The shape.
    pub shape: DebugShape,
    /// Its color.
    pub color: DebugColor,
    /// Hidden behind scene geometry (`true`) or drawn over it.
    pub depth_test: bool,
}

/// Immediate debug drawing for the frame, per layer (DECISIONS.md #5): a world resource that any
/// system writes with `ResMut<DebugDraw>`, drawn by the renderer's debug shapes
/// (pragma_engine_renderer) in the same frame and then cleared. A shape that should stay is drawn
/// every frame. Shapes on a hidden layer are not recorded at all.
///
/// Systems draw in any phase up to `PostUpdate`; the renderer module takes the shapes in
/// `Extract`. A full list never panics or aborts: a shape that does not fit (out of memory, or
/// over [`capacity_limit`](Self::capacity_limit)) is counted in [`dropped`](Self::dropped).
///
/// ```
/// use pragma_engine_core::{DebugColor, DebugDraw, DebugLayer};
/// use pragma_engine_core::pragma_math::{DVec3, Quat, Vec3};
///
/// let mut draw = DebugDraw::default();
/// draw.line(DebugLayer::DEFAULT, DVec3::ZERO, DVec3::new(0.0, 1.0, 0.0), DebugColor::GREEN);
/// draw.cuboid(DebugLayer::PHYSICS_COLLIDERS, DVec3::ZERO, Vec3::splat(0.5), Quat::IDENTITY, DebugColor::YELLOW);
/// assert_eq!(draw.len(), 2);
///
/// draw.layers_mut().set(DebugLayer::PHYSICS_COLLIDERS, false);
/// draw.sphere(DebugLayer::PHYSICS_COLLIDERS, DVec3::ZERO, 1.0, DebugColor::RED); // hidden: not recorded
/// assert_eq!(draw.len(), 2);
///
/// draw.clear();
/// assert!(draw.is_empty());
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct DebugDraw {
    items: Vec<DebugItem>,
    layers: DebugLayers,
    limit: usize,
    dropped: u64,
}

impl Default for DebugDraw {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            layers: DebugLayers::ALL,
            limit: Self::DEFAULT_LIMIT,
            dropped: 0,
        }
    }
}

impl DebugDraw {
    /// The default most shapes a frame records.
    pub const DEFAULT_LIMIT: usize = 1 << 16;

    /// An empty list showing every layer, recording at most `limit` shapes a frame.
    ///
    /// ```
    /// let draw = pragma_engine_core::DebugDraw::with_capacity_limit(8);
    /// assert_eq!(draw.capacity_limit(), 8);
    /// ```
    #[must_use]
    pub fn with_capacity_limit(limit: usize) -> Self {
        Self {
            limit,
            ..Self::default()
        }
    }

    /// The most shapes a frame records.
    #[must_use]
    pub const fn capacity_limit(&self) -> usize {
        self.limit
    }

    /// The layers shown.
    #[must_use]
    pub const fn layers(&self) -> DebugLayers {
        self.layers
    }

    /// The layers shown, to change.
    pub fn layers_mut(&mut self) -> &mut DebugLayers {
        &mut self.layers
    }

    /// Whether shapes on `layer` are recorded.
    #[must_use]
    pub const fn is_shown(&self, layer: DebugLayer) -> bool {
        self.layers.contains(layer)
    }

    /// Records `item` if its layer is shown and there is room.
    pub fn push(&mut self, item: DebugItem) {
        if !self.layers.contains(item.layer) {
            return;
        }
        if self.items.len() >= self.limit || self.items.try_reserve(1).is_err() {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        self.items.push(item);
    }

    /// Records a depth-tested `shape` on `layer`.
    pub fn shape(&mut self, layer: DebugLayer, shape: DebugShape, color: DebugColor) {
        self.push(DebugItem {
            layer,
            shape,
            color,
            depth_test: true,
        });
    }

    /// A segment.
    pub fn line(&mut self, layer: DebugLayer, from: DVec3, to: DVec3, color: DebugColor) {
        self.shape(layer, DebugShape::Line { from, to }, color);
    }

    /// An arrow from `from` to `to`.
    pub fn arrow(&mut self, layer: DebugLayer, from: DVec3, to: DVec3, color: DebugColor) {
        self.shape(layer, DebugShape::Arrow { from, to }, color);
    }

    /// An oriented box.
    pub fn cuboid(
        &mut self,
        layer: DebugLayer,
        center: DVec3,
        half_extents: Vec3,
        rotation: Quat,
        color: DebugColor,
    ) {
        let shape = DebugShape::Box {
            center,
            half_extents,
            rotation,
        };
        self.shape(layer, shape, color);
    }

    /// A wire sphere.
    pub fn sphere(&mut self, layer: DebugLayer, center: DVec3, radius: f32, color: DebugColor) {
        self.shape(layer, DebugShape::Sphere { center, radius }, color);
    }

    /// A circle in the plane with `normal`.
    pub fn circle(
        &mut self,
        layer: DebugLayer,
        center: DVec3,
        normal: Vec3,
        radius: f32,
        color: DebugColor,
    ) {
        let shape = DebugShape::Circle {
            center,
            normal,
            radius,
        };
        self.shape(layer, shape, color);
    }

    /// A capsule along the local `y` axis of `rotation`.
    pub fn capsule(
        &mut self,
        layer: DebugLayer,
        center: DVec3,
        rotation: Quat,
        half_height: f32,
        radius: f32,
        color: DebugColor,
    ) {
        let shape = DebugShape::Capsule {
            center,
            rotation,
            half_height,
            radius,
        };
        self.shape(layer, shape, color);
    }

    /// The infinite grid, on [`DebugLayer::GRID`].
    pub fn grid(&mut self, grid: DebugGrid) {
        self.shape(DebugLayer::GRID, DebugShape::Grid(grid), grid.color);
    }

    /// The shapes recorded this frame, in recording order.
    #[must_use]
    pub fn items(&self) -> &[DebugItem] {
        &self.items
    }

    /// The number of shapes recorded this frame.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether no shape was recorded this frame.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Shapes that did not fit, since the start.
    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Forgets the frame's shapes, keeping the capacity and the shown layers.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_list_counts_instead_of_growing() {
        let mut draw = DebugDraw::with_capacity_limit(2);
        for _ in 0..5 {
            draw.line(
                DebugLayer::DEFAULT,
                DVec3::ZERO,
                DVec3::ZERO,
                DebugColor::WHITE,
            );
        }
        assert_eq!(draw.len(), 2);
        assert_eq!(draw.dropped(), 3);
        draw.clear();
        assert_eq!(draw.dropped(), 3);
        assert!(draw.is_empty());
    }

    #[test]
    fn layers_are_independent_bits() {
        let mut layers = DebugLayers::NONE;
        for index in 0..DebugLayer::COUNT {
            let layer = DebugLayer::new(index).expect("in range");
            assert!(!layers.contains(layer));
            layers.set(layer, true);
            assert!(layers.contains(layer));
        }
        assert_eq!(layers, DebugLayers::ALL);
    }

    #[test]
    fn the_grid_is_on_its_layer() {
        let mut draw = DebugDraw::default();
        draw.layers_mut().set(DebugLayer::GRID, false);
        draw.grid(DebugGrid::default());
        assert!(draw.is_empty());
        draw.layers_mut().set(DebugLayer::GRID, true);
        draw.grid(DebugGrid::default());
        assert_eq!(
            draw.items().first().map(|i| i.layer),
            Some(DebugLayer::GRID)
        );
    }
}
