//! The sandbox module: the scene, the camera and the keyboard toggles.

// Vector math of the camera and the scene layout (`f32` / `f64` vectors and small loop counts);
// the library crates follow the lint.
#![allow(clippy::arithmetic_side_effects)]

use std::f32::consts::FRAC_PI_2;

use pragma_engine::pragma_ecs::{Commands, EcsError, Entity, Res, ResMut, View, With, World};
use pragma_engine::pragma_math::{DVec3, Quat, Vec3};
use pragma_engine::pragma_platform::CursorGrab;
use pragma_engine::pragma_runtime::transform::Transform;
use pragma_engine::prelude::*;
use pragma_engine::renderer::pragma_renderer::core::{
    LinearRgba, MaterialDesc, MaterialId, MeshId,
};
use pragma_engine::renderer::pragma_renderer::d3::{DirectionalLight, Light, Scene3dCommands};

use crate::panels::{self, DemoTargets};
use crate::shapes;

/// The module's name.
pub const NAME: &str = "sandbox";

/// The camera entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxCamera;

/// An entity of the physics scene, despawned and spawned again by `R`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resettable;

/// How the camera moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CameraMode {
    /// WASD / QE while the right button is held, mouse to look.
    Fly,
    /// The right button drags around a target, the wheel zooms.
    Orbit,
}

/// The ids of the primitives and their materials.
#[derive(Debug, Clone, Copy)]
struct Palette {
    cube: MeshId,
    sphere: MeshId,
    capsule: MeshId,
    ground: MeshId,
    box_material: MaterialId,
    ball_material: MaterialId,
    capsule_material: MaterialId,
    ground_material: MaterialId,
}

/// The sandbox's state: a world resource.
#[derive(Debug)]
pub(crate) struct Sandbox {
    palette: Palette,
    pub(crate) mode: CameraMode,
    position: Vec3,
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    pub(crate) looking: bool,
    pub(crate) paused: bool,
    pub(crate) scale: f64,
    /// The frame at which the simulation pauses by itself.
    pause_at: Option<u64>,
    /// Entities in the world, counted every frame.
    pub(crate) entities: usize,
    /// The scene starts again in this frame's `Update` (the panel's button).
    reset: bool,
}

/// What the keys and the panels do to the sandbox.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Action {
    /// Pause or resume the simulation.
    Pause(bool),
    /// One fixed step (pauses first when running).
    Step,
    /// The physics scene starts again.
    Reset,
    /// The simulation's time scale.
    Scale(f64),
    /// Shows or hides a debug layer.
    Layer(DebugLayer, bool),
    /// Fly / orbit camera.
    Camera,
}

/// The time scale's range.
pub(crate) const SCALE_RANGE: (f64, f64) = (1.0 / 64.0, 8.0);

impl Sandbox {
    /// Applies `action`, sending the runtime's control events through `requests`.
    pub(crate) fn act(
        &mut self,
        action: Action,
        requests: &mut WindowRequests,
        draw: &mut DebugDraw,
    ) {
        match action {
            Action::Pause(paused) => {
                if paused != self.paused {
                    self.paused = paused;
                    requests.control(ControlEvent::SetPaused(paused));
                    println!("sandbox: {}", if paused { "paused" } else { "running" });
                }
            }
            Action::Step => {
                if self.paused {
                    // Exactly one fixed step of simulated time, still paused.
                    requests.control(ControlEvent::Step(1));
                    println!("sandbox: single step");
                } else {
                    self.act(Action::Pause(true), requests, draw);
                }
            }
            Action::Reset => self.reset = true,
            Action::Scale(scale) => {
                let scale = scale.clamp(SCALE_RANGE.0, SCALE_RANGE.1);
                if (scale - self.scale).abs() > f64::EPSILON {
                    self.scale = scale;
                    requests.control(ControlEvent::SetTimeScale(scale));
                    println!("sandbox: time scale {scale:.3}");
                }
            }
            Action::Layer(layer, shown) => {
                draw.layers_mut().set(layer, shown);
                let state = if shown { "shown" } else { "hidden" };
                println!("sandbox: debug layer '{}' {state}", layer.name());
            }
            Action::Camera => {
                self.mode = match self.mode {
                    CameraMode::Fly => CameraMode::Orbit,
                    CameraMode::Orbit => CameraMode::Fly,
                };
                if self.mode == CameraMode::Orbit {
                    let forward = rotation(self.yaw, self.pitch) * Vec3::NEG_Z;
                    self.target = self.position + forward * self.distance;
                }
                println!("sandbox: {:?} camera", self.mode);
            }
        }
    }
}

/// Applies the actions of a panel to the world's sandbox.
pub(crate) fn act(world: &mut World, actions: &[Action]) {
    if actions.is_empty() {
        return;
    }
    let Some(mut sandbox) = world.remove_resource::<Sandbox>() else {
        return;
    };
    let mut requests = world
        .remove_resource::<WindowRequests>()
        .unwrap_or_default();
    let mut draw = world.remove_resource::<DebugDraw>().unwrap_or_default();
    for &action in actions {
        sandbox.act(action, &mut requests, &mut draw);
    }
    world.insert_resource(draw);
    world.insert_resource(requests);
    world.insert_resource(sandbox);
}

/// The scene's numbers.
const STACK_HEIGHT: u32 = 8;
const BLOCK: u32 = 3;
const BOX: f32 = 0.5;

/// The sandbox's module: it needs the renderer's assets at `start`.
#[derive(Debug, Default)]
pub struct SandboxModule {
    pause_at: Option<u64>,
    targets: Option<DemoTargets>,
}

impl SandboxModule {
    /// The module; the simulation pauses by itself at frame `pause_at`. The panels record the
    /// places of their widgets in `targets` (for a scripted pointer).
    pub fn new(pause_at: Option<u64>, targets: Option<DemoTargets>) -> Self {
        Self { pause_at, targets }
    }
}

impl Module for SandboxModule {
    fn name(&self) -> &'static str {
        NAME
    }

    fn dependencies(&self) -> &[Dependency] {
        const DEPENDENCIES: &[Dependency] = &[
            Dependency::required(pragma_engine::renderer::NAME),
            Dependency::required(pragma_engine::physics::NAME),
            Dependency::required(pragma_engine::input::NAME),
            Dependency::required(pragma_engine::platform::NAME),
            Dependency::required(pragma_engine::ui::NAME),
        ];
        DEPENDENCIES
    }

    fn build(&mut self, cx: &mut BuildCx<'_>) -> Result<(), RuntimeError> {
        cx.world()
            .resource_mut::<UiPanels>()
            .ok_or_else(|| RuntimeError::custom("sandbox: the UI module is not built"))?
            .add("sandbox", panels::Panels::new(self.targets.take()));
        cx.world()
            .insert_resource(pragma_engine::pragma_ecs::Events::<
                pragma_engine::assets::Ready,
            >::new());
        cx.world()
            .insert_resource(pragma_engine::pragma_ecs::Events::<
                pragma_engine::assets::assets::Completion,
            >::new());
        cx.world().insert_resource(ProjectTexture::default());
        cx.add_system(Phase::Update, "project", project)?;
        cx.add_system(Phase::Update, "controls", controls)?;
        cx.add_system_with(Phase::Update, "camera", camera, |order| {
            order.after("controls")
        })?;
        cx.add_system_with(Phase::Update, "reset", reset, |order| order.after("camera"))?;
        cx.add_system_with(Phase::Update, "count", count, |order| order.after("reset"))?;
        cx.add_system_with(Phase::Update, "gizmos", gizmos, |order| {
            order.after("controls")
        })?;
        // The frame-time samples of a `--frames` run (no-op without `FrameSamples`).
        cx.add_exclusive_step(
            Phase::First,
            "frame_samples",
            |world: &mut World, _: &pragma_engine::pragma_runtime::prelude::ThreadPool| {
                crate::stats::sample(world);
                Ok(())
            },
        )?;
        Ok(())
    }

    fn start(&mut self, cx: &mut StartCx<'_>) -> Result<(), RuntimeError> {
        let world = cx.world();
        let palette = {
            let assets = world
                .resource_mut::<RenderAssets>()
                .ok_or_else(|| RuntimeError::custom("sandbox: the renderer has not started"))?;
            palette(assets)?
        };
        let position = Vec3::new(9.0, 6.0, 12.0);
        let target = Vec3::new(0.0, 1.5, 0.0);
        let (yaw, pitch) = look(target - position);
        let sandbox = Sandbox {
            palette,
            mode: CameraMode::Fly,
            position,
            target,
            distance: (target - position).length(),
            yaw,
            pitch,
            looking: false,
            paused: false,
            scale: 1.0,
            pause_at: self.pause_at,
            entities: 0,
            reset: false,
        };
        world.spawn_bundle((
            SandboxCamera,
            Camera3d::default(),
            pose(position, rotation(yaw, pitch)),
        ))?;
        spawn_static(world, &palette)?;
        let mut spawned = Vec::new();
        scene(&palette, |bundle| spawned.push(bundle));
        for bundle in spawned {
            world.spawn_bundle(bundle)?;
        }
        world.insert_resource(sandbox);
        Ok(())
    }
}

fn palette(assets: &mut RenderAssets) -> Result<Palette, RuntimeError> {
    let mesh = |error: pragma_engine::renderer::pragma_renderer::core::AssetError| {
        RuntimeError::custom(format_args!("sandbox: a primitive is invalid: {error}"))
    };
    let commands = assets.commands();
    let palette = Palette {
        cube: commands.add_mesh(shapes::cube(BOX * 2.0).map_err(mesh)?),
        sphere: commands.add_mesh(shapes::sphere(0.5).map_err(mesh)?),
        capsule: commands.add_mesh(shapes::capsule(0.4, 0.3).map_err(mesh)?),
        ground: commands.add_mesh(shapes::plane(40.0).map_err(mesh)?),
        box_material: commands.add_material(MaterialDesc::lit(LinearRgba::rgb(0.85, 0.45, 0.15))),
        ball_material: commands.add_material(MaterialDesc::lit(LinearRgba::rgb(0.2, 0.5, 0.9))),
        capsule_material: commands.add_material(MaterialDesc::lit(LinearRgba::rgb(0.3, 0.8, 0.4))),
        ground_material: commands.add_material(MaterialDesc {
            roughness: 0.9,
            ..MaterialDesc::lit(LinearRgba::rgb(0.32, 0.33, 0.36))
        }),
    };
    let _sun = commands.spawn_light(Light::Directional(DirectionalLight::default()));
    Ok(palette)
}

fn pose(translation: Vec3, rotation: Quat) -> Transform {
    Transform {
        translation,
        rotation,
        scale: Vec3::ONE,
    }
}

/// The ground: a fixed body under a plane.
fn spawn_static(world: &mut World, palette: &Palette) -> Result<(), EcsError> {
    world.spawn_bundle((
        Mesh3d::new(palette.ground, palette.ground_material),
        pose(Vec3::ZERO, Quat::IDENTITY),
    ))?;
    // The collider's top face is the plane.
    world.spawn_bundle((
        RigidBody::fixed(),
        Collider::cuboid(Vec3::new(20.0, 0.5, 20.0)).with_friction(0.8),
        pose(Vec3::new(0.0, -0.5, 0.0), Quat::IDENTITY),
    ))?;
    Ok(())
}

/// One entity of the physics scene.
type Body = (Resettable, Mesh3d, RigidBody, Collider, Transform);

/// The physics scene: a tower of boxes, a block of boxes, balls and capsules, all falling.
fn scene(palette: &Palette, mut spawn: impl FnMut(Body)) {
    let body = |mesh: MeshId, material, collider: Collider, at: Vec3, rotation: Quat| {
        (
            Resettable,
            Mesh3d::new(mesh, material),
            RigidBody::dynamic(),
            collider,
            pose(at, rotation),
        )
    };
    let half = Vec3::splat(BOX);
    // A tower, dropped from a little above the ground with gaps between the boxes.
    for level in 0..STACK_HEIGHT {
        let y = 1.0 + level as f32 * (BOX * 2.0 + 0.15);
        let twist = Quat::from_rotation_y(level as f32 * 0.12);
        let collider = Collider::cuboid(half).with_friction(0.7);
        spawn(body(
            palette.cube,
            palette.box_material,
            collider,
            Vec3::new(0.0, y, 0.0),
            twist,
        ));
    }
    // A block of boxes falling from higher up, beside the tower.
    for x in 0..BLOCK {
        for z in 0..BLOCK {
            for y in 0..BLOCK {
                let at = Vec3::new(
                    3.5 + x as f32 * 1.05,
                    4.0 + y as f32 * 1.1,
                    -1.0 + z as f32 * 1.05,
                );
                let collider = Collider::cuboid(half).with_friction(0.7);
                spawn(body(
                    palette.cube,
                    palette.box_material,
                    collider,
                    at,
                    Quat::IDENTITY,
                ));
            }
        }
    }
    // Balls and capsules on the other side.
    for i in 0..3 {
        let at = Vec3::new(-3.5, 2.0 + i as f32 * 1.5, 0.3 * i as f32);
        let collider = Collider::ball(0.5).with_restitution(0.4);
        spawn(body(
            palette.sphere,
            palette.ball_material,
            collider,
            at,
            Quat::IDENTITY,
        ));
        let at = Vec3::new(-5.0, 2.5 + i as f32 * 1.5, -1.5);
        let tilt = Quat::from_rotation_z(0.6 + i as f32 * 0.4);
        let collider = Collider::capsule(0.4, 0.3);
        spawn(body(
            palette.capsule,
            palette.capsule_material,
            collider,
            at,
            tilt,
        ));
    }
}

/// Yaw and pitch (YXZ, the engine's Euler order) of a camera looking along `direction`.
fn look(direction: Vec3) -> (f32, f32) {
    let direction = direction.normalize_or_zero();
    let yaw = (-direction.x).atan2(-direction.z);
    let pitch = direction.y.clamp(-1.0, 1.0).asin();
    (yaw, pitch)
}

fn rotation(yaw: f32, pitch: f32) -> Quat {
    Quat::from_euler(yaw, pitch, 0.0)
}

fn key(input: &Input, key: KeyCode) -> bool {
    input.keyboard().just_pressed(key)
}

/// The debug layers on the number keys.
const LAYER_KEYS: [(KeyCode, DebugLayer); 5] = [
    (KeyCode::Digit1, DebugLayer::GRID),
    (KeyCode::Digit2, DebugLayer::PHYSICS_COLLIDERS),
    (KeyCode::Digit3, DebugLayer::PHYSICS_CONTACTS),
    (KeyCode::Digit4, DebugLayer::GIZMOS),
    (KeyCode::Digit5, DebugLayer::DEFAULT),
];

/// The input the UI did not take (`UiCapture`, written at the end of `PreUpdate`).
type Inputs<'w> = (Res<'w, Input>, Res<'w, FrameTime>, Res<'w, UiCapture>);

/// Pause, single step, time scale, debug layers, camera mode, exit: the keys the UI did not
/// take.
fn controls(
    (input, time, capture): Inputs<'_>,
    mut sandbox: ResMut<Sandbox>,
    mut requests: ResMut<WindowRequests>,
    mut draw: ResMut<DebugDraw>,
) -> Result<(), EcsError> {
    let s = &mut *sandbox;
    if s.pause_at == Some(time.frame.get()) && !s.paused {
        println!("sandbox: pausing at frame {}", time.frame.get());
        s.act(Action::Pause(true), &mut requests, &mut draw);
    }
    // A key typed into a text field is the UI's.
    let key = |code| !capture.keyboard && key(&input, code);
    let mut actions = Vec::new();
    if key(KeyCode::Escape) {
        requests.control(ControlEvent::Exit);
    }
    if key(KeyCode::Space) || key(KeyCode::KeyP) {
        actions.push(Action::Pause(!s.paused));
    }
    if key(KeyCode::KeyN) || key(KeyCode::Period) {
        actions.push(Action::Step);
    }
    if key(KeyCode::BracketLeft) {
        actions.push(Action::Scale(s.scale * 0.5));
    } else if key(KeyCode::BracketRight) {
        actions.push(Action::Scale(s.scale * 2.0));
    } else if key(KeyCode::Backslash) {
        actions.push(Action::Scale(1.0));
    }
    for (code, layer) in LAYER_KEYS {
        if key(code) {
            actions.push(Action::Layer(layer, !draw.is_shown(layer)));
        }
    }
    if key(KeyCode::Tab) {
        actions.push(Action::Camera);
    }
    if key(KeyCode::KeyR) {
        actions.push(Action::Reset);
    }
    for action in actions {
        s.act(action, &mut requests, &mut draw);
    }
    // The right button looks around only when it was pressed over the scene, not over a panel.
    let looking = input.mouse().pressed(MouseButton::Right) && (s.looking || !capture.pointer);
    if looking != s.looking {
        s.looking = looking;
        requests.grab_cursor(if looking {
            CursorGrab::Locked
        } else {
            CursorGrab::None
        });
    }
    Ok(())
}

/// The fly and orbit camera, on real time: it moves while the simulation is paused.
fn camera(
    (input, time, capture): Inputs<'_>,
    mut sandbox: ResMut<Sandbox>,
    mut cameras: View<&mut Transform, With<SandboxCamera>>,
) -> Result<(), EcsError> {
    let dt = time.real_delta.as_secs_f32().min(0.1);
    let motion = input.mouse().motion();
    let s = &mut *sandbox;
    if s.looking {
        s.yaw -= motion.x as f32 * 0.003;
        s.pitch = (s.pitch - motion.y as f32 * 0.003).clamp(-FRAC_PI_2 + 0.01, FRAC_PI_2 - 0.01);
    }
    let rotation = rotation(s.yaw, s.pitch);
    match s.mode {
        CameraMode::Fly => {
            let keys = input.keyboard();
            let axis = |plus: KeyCode, minus: KeyCode| {
                f32::from(u8::from(keys.pressed(plus))) - f32::from(u8::from(keys.pressed(minus)))
            };
            let local = Vec3::new(
                axis(KeyCode::KeyD, KeyCode::KeyA),
                axis(KeyCode::KeyE, KeyCode::KeyQ),
                axis(KeyCode::KeyS, KeyCode::KeyW),
            );
            let speed = if keys.pressed(KeyCode::ShiftLeft) {
                15.0
            } else {
                5.0
            };
            s.position += rotation * local * speed * dt;
        }
        CameraMode::Orbit => {
            // The wheel over a panel is the panel's.
            let wheel = if capture.pointer {
                0.0
            } else {
                input.mouse().wheel().lines.y as f32
            };
            s.distance = (s.distance * (1.0 - wheel * 0.1)).clamp(1.0, 200.0);
            s.position = s.target + rotation * Vec3::new(0.0, 0.0, s.distance);
        }
    }
    for mut transform in cameras.iter_mut()? {
        transform.translation = s.position;
        transform.rotation = rotation;
    }
    Ok(())
}

/// `R` or the panel's button: the physics scene starts again.
fn reset(
    mut sandbox: ResMut<Sandbox>,
    mut bodies: View<Entity, With<Resettable>>,
    mut commands: Commands,
) -> Result<(), EcsError> {
    if !std::mem::take(&mut sandbox.reset) {
        return Ok(());
    }
    for entity in bodies.iter()? {
        commands.despawn(entity)?;
    }
    let mut result = Ok(());
    scene(&sandbox.palette, |bundle| {
        if result.is_ok() {
            result = commands.spawn_bundle(bundle).map(|_| ());
        }
    });
    println!("sandbox: scene reset");
    result
}

/// Counts the world's entities for the panels.
fn count(mut sandbox: ResMut<Sandbox>, mut entities: View<Entity>) -> Result<(), EcsError> {
    sandbox.entities = entities.iter()?.count();
    Ok(())
}

/// The world axes and the grid, drawn by a system every frame: they appear in the same frame.
fn gizmos(mut draw: ResMut<DebugDraw>) -> Result<(), EcsError> {
    draw.grid(DebugGrid::default());
    let layer = DebugLayer::GIZMOS;
    let origin = DVec3::new(0.0, 0.01, 0.0);
    draw.arrow(
        layer,
        origin,
        origin + DVec3::new(1.0, 0.0, 0.0),
        DebugColor::RED,
    );
    draw.arrow(
        layer,
        origin,
        origin + DVec3::new(0.0, 1.0, 0.0),
        DebugColor::GREEN,
    );
    draw.arrow(
        layer,
        origin,
        origin + DVec3::new(0.0, 0.0, 1.0),
        DebugColor::BLUE,
    );
    Ok(())
}

#[derive(Default)]
struct ProjectTexture(Option<pragma_engine::renderer::pragma_renderer::core::TextureId>);

fn project(
    mut events: pragma_engine::pragma_ecs::EventReader<pragma_engine::assets::Ready>,
    mut state: ResMut<ProjectTexture>,
    mut assets: ResMut<RenderAssets>,
    mut commands: Commands,
    time: Res<FrameTime>,
) -> Result<(), EcsError> {
    use pragma_engine::pragma_math::Vec2;
    use pragma_engine::renderer::pragma_renderer::core::{ImageData, ImageFormat, MeshData};
    for pragma_engine::assets::Ready(scene, image, event) in events.read() {
        let start = std::time::Instant::now();
        let Some(m) = scene.meshes.first().and_then(|x| x.first()) else {
            continue;
        };
        let [w, h] = image.size;
        let Ok(data) = ImageData::new(ImageFormat::Rgba8UnormSrgb, w, h, image.bytes.clone())
        else {
            continue;
        };
        let render = assets.commands();
        if let Some(id) = state.0 {
            render.replace_texture(id, data)
        } else {
            let vec3 = |&[x, y, z]: &[f32; 3]| Vec3::new(x, y, z);
            let Ok(mesh) = MeshData::new(m.positions.iter().map(vec3).collect(), m.indices.clone())
                .and_then(|a| a.with_normals(m.normals.iter().map(vec3).collect()))
                .and_then(|a| a.with_uvs(m.uv.iter().map(|&[u, v]| Vec2::new(u, v)).collect()))
            else {
                continue;
            };
            let id = render.add_texture(data);
            state.0 = Some(id);
            let mesh = render.add_mesh(mesh);
            let material = render.add_material(MaterialDesc {
                base_color_texture: Some(id),
                ..Default::default()
            });
            commands.spawn_bundle((
                Mesh3d::new(mesh, material),
                pose(Vec3::new(-2.0, 4.0, 0.0), Quat::IDENTITY),
            ))?;
        }
        println!(
            "project frame={} version={} upload_command={:?} at={:?}",
            time.frame.get(),
            event.generation(),
            start.elapsed(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );
    }
    Ok(())
}
