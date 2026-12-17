//! The default scene: named primitives with physics (the sandbox's, DECISIONS.md #5, #26), a
//! small transform hierarchy, every component registered in the runtime's `TypeRegistry`.

// Vector math of the scene layout on small loop counts.
#![allow(clippy::arithmetic_side_effects)]

use pragma_engine::physics::ColliderShape;
use pragma_engine::pragma_ecs::{Entity, Query, World};
use pragma_engine::pragma_math::{Aabb, Quat, Vec3};
use pragma_engine::pragma_runtime::prelude::{Name, Transform, set_parent};
use pragma_engine::pragma_runtime::reflect::{Reflect, TypeRegistry};
use pragma_engine::pragma_runtime::scene::{SceneData, SceneEntity};
use pragma_engine::prelude::*;
use pragma_engine::renderer::pragma_renderer::core::{LinearRgba, MaterialDesc};
use pragma_engine::renderer::pragma_renderer::d3::{DirectionalLight, Light, Scene3dCommands};
use pragma_engine_editor::pragma_editor::core::{SceneId, pragma_runtime::scene::assign_scene_ids};
use pragma_engine_editor::pragma_editor::world_transform;
use std::collections::BTreeMap;

use crate::shapes;

/// The module's name.
pub const NAME: &str = "pragma-editor.scene";

/// The entities the demo's script aims at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneEntities {
    /// A box on the ground in front of the camera.
    pub crate_box: SceneId,
    /// A ball in the air.
    pub ball: SceneId,
    /// The top box of the tower.
    pub tower_top: SceneId,
}

/// The module that spawns the default scene at start.
#[derive(Debug, Default)]
pub struct SceneModule;

impl Module for SceneModule {
    fn name(&self) -> &'static str {
        NAME
    }

    fn dependencies(&self) -> &[Dependency] {
        const DEPENDENCIES: &[Dependency] = &[
            Dependency::required(pragma_engine::renderer::NAME),
            Dependency::required(pragma_engine::physics::NAME),
        ];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        // The transform module registers the hierarchy's types, physics its components; the
        // scene's names are the editor's labels and an inspector field.
        pragma_engine::models::register(cx.world())?;
        TypeRegistry::update(cx.world(), |r| {
            r.register::<Shape>()?;
            r.register_component::<Primitive>()
        })?;
        cx.world()
            .insert_resource(pragma_engine::pragma_ecs::Events::<crate::project::Imported>::new());
        Ok(())
    }

    fn start(&mut self, cx: &mut StartCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        if let Some(assets) = world.resource_mut::<RenderAssets>() {
            let _sun = assets
                .commands()
                .spawn_light(Light::Directional(DirectionalLight::default()));
        }
        let entities = spawn(world)?;
        // The editor draws its own grid; the colliders would hide the outlines.
        if let Some(draw) = world.resource_mut::<DebugDraw>() {
            let layers = draw.layers_mut();
            layers.set(DebugLayer::GRID, false);
            layers.set(DebugLayer::PHYSICS_COLLIDERS, false);
        }
        world.insert_resource(entities);
        tracing::info!(target: NAME, "the default scene: {} entities", count(world));
        Ok(())
    }
}

fn count(world: &World) -> usize {
    pragma_engine::pragma_ecs::Query::<Entity>::new()
        .ok()
        .and_then(|mut q| q.iter(world).ok().map(Iterator::count))
        .unwrap_or(0)
}

fn pose(translation: Vec3, rotation: Quat) -> Transform {
    Transform {
        translation,
        rotation,
        scale: Vec3::ONE,
    }
}

/// Spawns the scene.
fn spawn(world: &mut World) -> Result<SceneEntities, RuntimeError> {
    // The ground: a plane on a fixed body whose top face is the plane.
    world.spawn_bundle((
        Name::new("Ground"),
        Primitive::new(Shape::Plane, 40., Vec3::new(0.32, 0.33, 0.36)),
        RigidBody::fixed(),
        Collider::cuboid(Vec3::new(20.0, 0.02, 20.0)).with_friction(0.8),
        pose(Vec3::ZERO, Quat::IDENTITY),
    ))?;
    let half = Vec3::splat(0.5);
    let body = |name: String, primitive, collider: Collider, at: Vec3, rotation: Quat| {
        (
            Name::new(name.as_str()),
            primitive,
            RigidBody::dynamic(),
            collider,
            pose(at, rotation),
        )
    };
    let crate_box = world.spawn_bundle(body(
        "Crate".to_owned(),
        Primitive::new(Shape::Cube, 1., Vec3::new(0.75, 0.52, 0.28)),
        Collider::cuboid(half).with_friction(0.7),
        Vec3::new(0.0, 0.52, 1.5),
        Quat::from_rotation_y(0.3),
    ))?;
    // A tower of four boxes.
    let mut tower_top = crate_box;
    for level in 0..4_u8 {
        let y = 0.52 + f32::from(level) * 1.02;
        tower_top = world.spawn_bundle(body(
            format!("Tower {}", level + 1),
            Primitive::new(Shape::Cube, 1., Vec3::new(0.85, 0.45, 0.15)),
            Collider::cuboid(half).with_friction(0.7),
            Vec3::new(-2.5, y, -1.0),
            Quat::from_rotation_y(f32::from(level) * 0.15),
        ))?;
    }
    // Balls and capsules in the air: they fall when the simulation plays.
    let mut ball = crate_box;
    for i in 0..3_u8 {
        let i_f = f32::from(i);
        let e = world.spawn_bundle(body(
            format!("Ball {}", i + 1),
            Primitive::new(Shape::Sphere, 0.5, Vec3::new(0.2, 0.5, 0.9)),
            Collider::ball(0.5).with_restitution(0.5),
            Vec3::new(2.0 + i_f * 0.4, 2.5 + i_f * 1.4, -0.5 + i_f * 0.3),
            Quat::IDENTITY,
        ))?;
        if i == 0 {
            ball = e;
        }
    }
    for i in 0..2_u8 {
        let i_f = f32::from(i);
        world.spawn_bundle(body(
            format!("Capsule {}", i + 1),
            Primitive::new(Shape::Capsule, 0.3, Vec3::new(0.3, 0.8, 0.4)),
            Collider::capsule(0.4, 0.3),
            Vec3::new(3.8, 1.5 + i_f * 1.5, 1.2),
            Quat::from_rotation_z(0.6 + i_f * 0.5),
        ))?;
    }
    // A small hierarchy without physics: a lamp of a post and a head.
    let lamp = world.spawn_bundle((
        Name::new("Lamp"),
        pose(Vec3::new(-4.5, 0.0, 2.0), Quat::IDENTITY),
    ))?;
    let post = world.spawn_bundle((
        Name::new("Post"),
        Primitive::new(Shape::Capsule, 0.3, Vec3::new(0.8, 0.8, 0.82)),
        Transform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(0.35, 1.4, 0.35),
        },
    ))?;
    let head = world.spawn_bundle((
        Name::new("Head"),
        Primitive::new(Shape::Sphere, 0.5, Vec3::new(0.2, 0.5, 0.9)),
        Transform {
            translation: Vec3::new(0.0, 2.3, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(0.6),
        },
    ))?;
    set_parent(world, post, lamp)?;
    set_parent(world, head, lamp)?;
    assign_scene_ids(world).map_err(RuntimeError::custom)?;
    let id = |e| {
        world
            .get::<SceneId>(e)
            .copied()
            .ok_or_else(|| RuntimeError::custom("scene: missing id"))
    };
    Ok(SceneEntities {
        crate_box: id(crate_box)?,
        ball: id(ball)?,
        tower_top: id(tower_top)?,
    })
}

/// An entity's world bounds from its collider (or a unit box at its origin): what the
/// editor's focus frames.
#[must_use]
pub fn bounds(world: &World, entity: Entity) -> Option<Aabb> {
    let t = world_transform(world, entity)?;
    let half = match world.get::<Collider>(entity).map(|c| c.shape) {
        Some(ColliderShape::Cuboid { half_extents }) => half_extents.length(),
        Some(ColliderShape::Ball { radius }) => radius,
        Some(ColliderShape::Capsule {
            half_height,
            radius,
        }) => half_height + radius,
        _ => 0.5 * t.scale.abs().max_element(),
    };
    Some(Aabb::from_center_half_extents(
        t.translation,
        Vec3::splat(half),
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(
    crate = "pragma_engine::pragma_runtime::reflect",
    name = "pragma.Shape"
)]
enum Shape {
    Cube,
    Sphere,
    Plane,
    Capsule,
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(
    crate = "pragma_engine::pragma_runtime::reflect",
    name = "pragma.Primitive"
)]
struct Primitive {
    shape: Shape,
    #[reflect(min = 0.001, max = 10000.0, step = 0.01)]
    size: f32,
    #[reflect(min = 0.001, max = 10000.0, step = 0.01)]
    half_height: f32,
    color: Vec3,
}
impl Primitive {
    fn new(shape: Shape, size: f32, color: Vec3) -> Self {
        Self {
            shape,
            size,
            half_height: 0.4,
            color,
        }
    }
}

pub fn templates(editor: &mut pragma_engine_editor::pragma_editor::Editor) {
    for shape in [Shape::Cube, Shape::Sphere, Shape::Plane, Shape::Capsule] {
        let name = format!("{shape:?}");
        let data = template(shape, &name);
        editor.panels.register_template(name, data);
    }
}

#[derive(Default)]
pub struct Primitives {
    cache: BTreeMap<Entity, (Primitive, Mesh3d)>,
    query: Option<Query<(Entity, &'static Primitive)>>,
}
impl Primitives {
    pub fn frame(&mut self, world: &mut World) -> Result<(), RuntimeError> {
        let mut changes = Vec::new();
        let mut removed = Vec::new();
        let query = match &mut self.query {
            Some(q) => q,
            None => self.query.insert(Query::new()?),
        };
        for (e, p) in query.iter(world)? {
            if self.cache.get(&e).map(|v| &v.0) != Some(p) || world.get::<Mesh3d>(e).is_none() {
                changes.push((e, *p));
            }
        }
        for &e in self.cache.keys() {
            if world.get::<Primitive>(e).is_none() {
                removed.push(e);
            }
        }
        for e in removed {
            if let Some((_, m)) = self.cache.remove(&e)
                && let Some(a) = world.resource_mut::<RenderAssets>()
            {
                a.commands().remove_mesh(m.mesh);
                a.commands().remove_material(m.material);
            }
            if world.get::<Mesh3d>(e).is_some() {
                world.remove::<Mesh3d>(e)?;
            }
        }
        for (e, p) in changes {
            let data = match p.shape {
                Shape::Cube => shapes::cube(p.size),
                Shape::Plane => shapes::plane(p.size),
                Shape::Sphere => shapes::sphere(p.size),
                Shape::Capsule => shapes::capsule(p.half_height, p.size),
            };
            let Ok(data) = data else {
                tracing::warn!("invalid primitive");
                continue;
            };
            let c = p.color;
            let desc = MaterialDesc::lit(LinearRgba::rgb(c.x, c.y, c.z));
            let Some(assets) = world.resource_mut::<RenderAssets>() else {
                continue;
            };
            let render = assets.commands();
            let mesh = if let Some((_, m)) = self.cache.get(&e) {
                render.replace_mesh(m.mesh, data);
                render.replace_material(m.material, desc);
                *m
            } else {
                Mesh3d::new(render.add_mesh(data), render.add_material(desc))
            };
            self.cache.insert(e, (p, mesh));
            world.insert(e, mesh)?;
        }
        Ok(())
    }
}

fn template(shape: Shape, name: &str) -> SceneData {
    let mut data = SceneData::new();
    data.entities.push(
        SceneEntity::new(0)
            .with_component("pragma.Name", Value::from(name))
            .with_component("pragma.Transform", Transform::IDENTITY.to_value())
            .with_component(
                "pragma.Primitive",
                Primitive::new(shape, 1., Vec3::splat(0.7)).to_value(),
            ),
    );

    data
}
#[cfg(test)]
pub fn cube_template() -> SceneData {
    template(Shape::Cube, "Cube")
}
