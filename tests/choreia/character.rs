//! Choreia M1 through M3 through the engine's Assets adapter and the runtime transform.
#![forbid(unsafe_code)]

use pragma_animation::{
    AnimationError,
    clip::*,
    core::{math::*, *},
};
use pragma_engine_assets::assets;
use pragma_engine_core::{
    pragma_core::{
        jobs::{PoolConfig, ThreadPool},
        tasks::{AsyncConfig, Executor},
    },
    pragma_ecs::World,
    pragma_runtime::transform::Transform as EntityTransform,
};
use std::time::{Duration, Instant};

fn actor_bytes() -> Vec<u8> {
    // A triangle bound to palette slot zero. Both clips last a second.
    let mut bytes: Vec<_> = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    bytes.extend([0; 12]);
    bytes.extend([255, 0, 0, 0].repeat(3));
    bytes.extend([0f32, 1.].into_iter().flat_map(f32::to_le_bytes));
    for speed in [1f32, 3.] {
        for target in [[speed, 0., 0.], [0., speed * 2., 0.]] {
            bytes.extend([0; 12]);
            bytes.extend(target.into_iter().flat_map(f32::to_le_bytes));
        }
    }
    bytes
}

use choreia_integration::bind;

mod visual;

fn clip(
    skeleton: &Skeleton,
    animation: &assets::Animation,
    cyclic: bool,
) -> Result<Clip, AnimationError> {
    let tracks = animation
        .tracks
        .iter()
        .map(|t| Track {
            node: t.node,
            times: t.times.clone(),
            interpolation: match t.interpolation {
                assets::Interpolation::Step => Interpolation::Step,
                assets::Interpolation::Linear => Interpolation::Linear,
                assets::Interpolation::CubicSpline => Interpolation::CubicSpline,
            },
            values: match &t.values {
                assets::Values::Translation(v) => Values::Translation(v.clone()),
                assets::Values::Scale(v) => Values::Scale(v.clone()),
                assets::Values::Rotation(v) => Values::Rotation(v.clone()),
            },
        })
        .collect();
    Clip::import(
        skeleton,
        Source {
            tracks,
            looping: cyclic,
            markers: if cyclic {
                vec![
                    AnimEvent {
                        time: 0.25,
                        track: 1,
                        id: 10,
                    },
                    AnimEvent {
                        time: 0.75,
                        track: 1,
                        id: 11,
                    },
                ]
            } else {
                vec![]
            },
            extraction: Extraction::TranslationYaw(0),
            ..Source::default()
        },
    )
}

fn load(
    cyclic: bool,
    file: &[u8],
) -> Result<(Skeleton, Binding, Clip, Clip), Box<dyn std::error::Error>> {
    let scene = decode(file, actor_bytes())?;
    let mesh = &scene.nodes[3];
    let skin = &scene.skins[mesh.skin.ok_or("missing skin")?];
    let skeleton = bind(&scene, skin)?;
    let vertex = &scene.meshes[mesh.mesh.ok_or("missing mesh")?][0];
    assert_eq!(vertex.weights[0], [1., 0., 0., 0.]);
    let binding = skeleton.palette()[usize::from(vertex.joints[0][0])];
    assert_eq!(skeleton.palette()[1].joint, 0);
    let walk = clip(&skeleton, &scene.animations[0], cyclic)?;
    let run = clip(&skeleton, &scene.animations[1], cyclic)?;
    Ok((skeleton, binding, walk, run))
}

fn decode(
    file: &[u8],
    data: Vec<u8>,
) -> Result<std::sync::Arc<assets::GltfScene>, Box<dyn std::error::Error>> {
    let pool = ThreadPool::new(PoolConfig::default().with_workers(2))?;
    let executor = Executor::new(&pool, AsyncConfig::default())?;
    let mut vfs = assets::Vfs::default();
    vfs.mount(
        0,
        assets::MemorySource::from_iter([
            (assets::Path::new("/actor.gltf")?, file.to_vec()),
            (assets::Path::new("/actor.bin")?, data),
        ]),
    );
    let mut server = assets::AssetServer::new(executor, vfs, assets::ServerConfig::default());
    assets::builtins(&mut server);
    let handle = server.load::<assets::GltfScene>("/actor.gltf")?;
    let start = Instant::now();
    while server.get(&handle).is_none() {
        for event in server.poll_completed() {
            assert_eq!(event.error(), None);
            server.apply(&event);
        }
        assert!(start.elapsed() < Duration::from_secs(10), "asset timeout");
        std::thread::yield_now();
    }
    let scene = server.get(&handle).ok_or("lost actor")?;
    Ok(scene)
}

#[test]
fn actor_moves_once_and_the_palette_follows_the_blend() -> Result<(), Box<dyn std::error::Error>> {
    let (skeleton, binding, walk, run) = load(false, include_bytes!("actor.gltf"))?;
    assert_eq!(binding.joint, 2);
    let mut world = World::new();
    let actor = world.spawn_bundle((EntityTransform::IDENTITY,))?;
    let mut poses = PosePool::new(&skeleton, 0, 3)?;
    let [a, b, out] = poses.batch()?;
    let mut events = Events::new(0)?;
    let mut model = [Affine3::IDENTITY; 3];
    for frame in 1..=4 {
        let t = frame as f32 * 0.25;
        walk.sample(t - 0.25, t, a, &mut events)?;
        run.sample(t - 0.25, t, b, &mut events)?;
        assert_eq!(a.motion().translation.x, 0.25);
        assert_eq!(b.motion().translation.x, 0.75);
        out.blend(a, b, 0.25, None)?;
        let entity = world
            .get_mut::<EntityTransform>(actor)
            .ok_or("missing character")?;
        entity.translation += entity.rotation * out.motion().translation;
        entity.rotation *= out.motion().rotation;
        assert_eq!(entity.translation, Vec3::X * (1.5 * t));
        out.local_to_model(&mut model)?;
        assert_eq!(model[0], Affine3::IDENTITY);
        let skin_matrix = model[binding.joint] * binding.inverse_bind;
        assert_eq!(skin_matrix.translation, Vec3::Y * (1. + 3. * t));
        assert_eq!(skin_matrix.transform_vector3(Vec3::X), -Vec3::X);
    }
    assert_eq!(
        world
            .get::<EntityTransform>(actor)
            .ok_or("missing actor")?
            .translation
            .x,
        1.5
    );
    Ok(())
}

#[test]
fn marker_timed_network_advances_the_entity_and_wraps_the_pose()
-> Result<(), Box<dyn std::error::Error>> {
    use pragma_animation::network::{Event, NetworkDef, Value};
    let (skeleton, binding, walk, run) = load(true, include_bytes!("actor.gltf"))?;
    assert_eq!(binding.joint, 2);
    let def = NetworkDef::compile(include_str!("locomotion.json"), &skeleton, vec![walk, run])?;
    let mut instance = def.instance()?;
    let mut scratch = def.scratch()?;
    let mut world = World::new();
    let actor = world.spawn_bundle((EntityTransform::IDENTITY,))?;
    instance.set(0, Value::Float(0.5))?;
    let mut model = [Affine3::IDENTITY; 3];
    for (frame, (distance, height)) in [(0.25, 1.5), (0.625, 2.5), (1.125, 4.), (1.625, 1.)]
        .into_iter()
        .enumerate()
    {
        instance.update(0.25)?;
        assert_eq!(
            instance.events().contains(&Event::Started(3, 0, 1)),
            frame == 1
        );
        assert_eq!(
            instance.events().contains(&Event::Ended(3, 0, 1)),
            frame == 2
        );
        assert_eq!(instance.dropped(), 0);
        let pose = instance.pose(&mut scratch)?;
        let entity = world
            .get_mut::<EntityTransform>(actor)
            .ok_or("lost actor")?;
        entity.translation += entity.rotation * pose.motion().translation;
        entity.rotation *= pose.motion().rotation;
        assert_eq!(entity.translation, Vec3::X * distance);
        pose.local_to_model(&mut model)?;
        assert_eq!(model[0], Affine3::IDENTITY);
        let skin = model[binding.joint] * binding.inverse_bind;
        assert_eq!(skin.translation, Vec3::Y * height);
        assert_eq!(skin.transform_vector3(Vec3::X), -Vec3::X);
    }
    Ok(())
}

use pragma_animation::ik::{GroundProbe, Hit};
use pragma_engine_physics::rapier3d::{
    math::Vector,
    prelude::{ColliderBuilder, PhysicsWorld, QueryFilter, Ray},
};

struct Terrain(PhysicsWorld);

impl GroundProbe for Terrain {
    fn cast(&self, origin: Vec3, distance: f32) -> Option<Hit> {
        let ray = Ray::new(
            Vector::new(origin.x, origin.y, origin.z),
            Vector::new(0., -1., 0.),
        );
        let (_, hit) =
            self.0
                .cast_ray_and_get_normal(&ray, distance, true, QueryFilter::default())?;
        Some(Hit {
            point: origin - Vec3::Y * hit.time_of_impact,
            normal: Vec3::new(hit.normal.x, hit.normal.y, hit.normal.z),
        })
    }
}

#[test]
fn planted_palette_slot_stays_on_the_collider_until_lift_off()
-> Result<(), Box<dyn std::error::Error>> {
    use pragma_animation::network::{Event, NetworkDef};
    let (s, binding, walk, _) = load(true, include_bytes!("leg.gltf"))?;
    assert_eq!(binding.joint, 5);
    let def = NetworkDef::compile(include_str!("placement.json"), &s, vec![walk])?;
    let mut instance = def.instance()?;
    let mut scratch = def.scratch()?;
    let mut terrain = Terrain(PhysicsWorld::new());
    terrain.0.insert_collider(
        ColliderBuilder::cuboid(5., 0.5, 5.).translation(Vector::new(0., -0.65, 0.)),
        None,
    );
    terrain.0.step();
    let mut world = World::new();
    let actor = world.spawn_bundle((EntityTransform::IDENTITY,))?;
    let mut model = [Affine3::IDENTITY; 6];
    for (tick, x) in [0.25, 0.25, 0.75, 1.0, 1.25].into_iter().enumerate() {
        let entity = world
            .get_mut::<EntityTransform>(actor)
            .ok_or("lost actor")?;
        instance.update(0.25)?;
        // The engine applies the known walk displacement once. Pass the end
        // transform to the probe and check it against the extracted motion.
        let end = entity.translation + Vec3::X * 0.25;
        instance.set_world(Isometry3::from_rotation_translation(entity.rotation, end))?;
        let pose = instance.pose_on(&mut scratch, &terrain)?;
        entity.translation += pose.motion().translation;
        assert_eq!(entity.translation, end);
        assert!(
            !instance
                .events()
                .iter()
                .any(|e| matches!(e, Event::Fault(_)))
        );
        pose.local_to_model(&mut model)?;
        let foot = model[binding.joint] * binding.inverse_bind;
        let y = if matches!(tick, 2 | 3) { -0.1 } else { -0.15 };
        assert!((entity.translation + foot.translation).abs_diff_eq(Vec3::new(x, y, 0.), 2e-5));
        assert!(foot.transform_vector3(Vec3::Y).abs_diff_eq(Vec3::Y, 2e-5));
        if tick == 1 {
            assert!(model[2].translation.y < 1.85)
        }
    }
    Ok(())
}
