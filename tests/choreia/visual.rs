//! Read back the same opaque pass that a window uses. No image is drawn on the CPU.
use super::*;
use choreia_integration::{Palette, mesh};
use pragma_animation::network::{Event, NetworkDef, Value};
use pragma_renderer::{
    core::{
        FrameInput, LargeTransform, LinearRgba, MaterialDesc, MeshData, RenderTarget, Renderer,
        RendererDescriptor, SurfaceDesc, SurfaceId,
    },
    d3::{
        Background, Camera, DebugView, DirectionalLight, Light, MeshInstance, MeshInstanceId,
        Projection, Scene3d, Scene3dCommands,
    },
    pragma_rhi::{Backends, Instance, InstanceDescriptor},
};
use std::fs;

type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;
const WIDTH: u32 = 720;
const HEIGHT: u32 = 600;

fn fixture() -> ResultOf<(std::sync::Arc<assets::GltfScene>, Skeleton)> {
    let scene = decode(
        include_bytes!("courier.gltf"),
        include_bytes!("actor.bin").to_vec(),
    )?;
    let node = scene
        .nodes
        .iter()
        .find(|n| n.skin.is_some())
        .ok_or("missing skin")?;
    let skeleton = bind(&scene, &scene.skins[node.skin.unwrap()])?;
    assert_eq!(skeleton.joint(4)?, Some(9));
    assert_eq!(skeleton.palette()[0].joint, 9);
    Ok((scene, skeleton))
}

#[test]
fn courier_bind_pose_and_spaces() -> ResultOf<()> {
    let (scene, skeleton) = fixture()?;
    let mut palette = Palette::new(&skeleton)?;
    let pose = Pose::new(&skeleton, 0)?;
    assert!(
        palette
            .evaluate(&pose)?
            .iter()
            .all(|m| m.abs_diff_eq(Affine3::IDENTITY, 1e-6))
    );
    let (_, other) = fixture()?;
    assert!(palette.evaluate(&Pose::new(&other, 0)?).is_err());
    for part in &scene.meshes[0] {
        mesh(part)?;
    }
    Ok(())
}

struct Stage {
    renderer: Renderer,
    surface: SurfaceId,
    pool: ThreadPool,
    parts: Vec<MeshInstanceId>,
    frame: FrameInput,
    _instance: Instance,
}

fn at(x: f64, y: f64, z: f64) -> LargeTransform {
    LargeTransform::from_translation(DVec3::new(x, y, z))
}

impl Stage {
    fn new() -> ResultOf<Self> {
        let instance = Instance::new(&InstanceDescriptor {
            backends: Backends::VULKAN | Backends::DX12,
            ..InstanceDescriptor::default()
        });
        let adapter = instance
            .adapters()
            .into_iter()
            .next()
            .ok_or("no Vulkan or D3D12 adapter")?;
        println!("Adapter {:?}", adapter.info());
        let mut renderer = Renderer::new(
            &adapter,
            &RendererDescriptor::default(),
            vec![Box::new(Scene3d::new())],
        )?;
        let surface = renderer.add_offscreen_surface(&SurfaceDesc {
            width: WIDTH,
            height: HEIGHT,
            ..SurfaceDesc::default()
        })?;
        let pool = ThreadPool::new(PoolConfig::default().with_workers(2))?;
        Ok(Self {
            renderer,
            surface,
            pool,
            parts: vec![],
            frame: FrameInput::fixed(0, 0.125),
            _instance: instance,
        })
    }

    fn camera(&self) -> Camera {
        let rotation = Quat::from_rotation_y(0.35) * Quat::from_rotation_x(-0.15);
        let eye = rotation * Vec3::new(0., 0., 9.) + Vec3::new(0.95, 1.98, 0.);
        Camera {
            position: DVec3::from_array(eye.to_array().map(f64::from)),
            rotation,
            projection: Projection::Orthographic {
                height: 5.25,
                near: 0.1,
                far: 25.,
            },
            background: Background::Color(LinearRgba::rgb(0.024, 0.046, 0.083)),
            object_ids: true,
            ..Camera::new(RenderTarget::Surface(self.surface))
        }
    }

    fn setup(&mut self, scene: &assets::GltfScene) -> ResultOf<()> {
        let mut c = self.renderer.commands();
        let _ = c.spawn_camera(self.camera());
        let _ = c.spawn_light(Light::Directional(DirectionalLight {
            direction: Vec3::new(-0.55, -0.75, -0.55),
            ..DirectionalLight::default()
        }));
        let colors = [
            (0.96, 0.26, 0.022),
            (0.025, 0.049, 0.082),
            (0.78, 0.87, 0.9),
            (0.008, 0.025, 0.045),
            (0.02, 0.95, 0.88),
        ];
        let actor = scene
            .nodes
            .iter()
            .find(|node| node.skin.is_some())
            .ok_or("actor")?;
        let parts = &scene.meshes[actor.mesh.ok_or("primitive")?];
        assert_eq!(parts.len(), colors.len());
        for (part, (r, g, b)) in parts.iter().zip(colors) {
            let material = c.add_material(MaterialDesc {
                base_color: LinearRgba::rgb(r, g, b),
                roughness: 0.62,
                ..MaterialDesc::default()
            });
            let id = c.add_mesh(mesh(part)?);
            self.parts.push(c.spawn_mesh(
                MeshInstance::new(id, material, LargeTransform::IDENTITY).with_object(7),
            ));
        }
        let deck = c.add_mesh(MeshData::cuboid(Vec3::new(10., 1., 3.))?);
        let slate = c.add_material(MaterialDesc {
            base_color: LinearRgba::rgb(0.1, 0.155, 0.23),
            ..MaterialDesc::default()
        });
        let _ = c.spawn_mesh(MeshInstance::new(deck, slate, at(0., -0.5, 0.)));
        let tick = c.add_mesh(MeshData::cuboid(Vec3::new(0.035, 0.008, 0.49))?);
        let white = c.add_material(MaterialDesc::default());
        let mark = c.add_material(MaterialDesc {
            base_color: LinearRgba::rgb(0.02, 0.95, 0.88),
            ..MaterialDesc::default()
        });
        for i in -9..=16 {
            let _ = c.spawn_mesh(MeshInstance::new(
                tick,
                if i == 1 { mark } else { white },
                at(
                    f64::from(i) * 0.25,
                    0.,
                    if i % 4 == 0 || i == 1 { 0.91 } else { 1.19 },
                ),
            ));
        }
        self.renderer.apply(c)?;
        Ok(())
    }

    fn pixels(&mut self) -> ResultOf<Vec<u8>> {
        let report = self.renderer.render(&self.pool, &self.frame)?;
        assert!(report.presented(), "{report:?}");
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        self.frame = self.frame.next(0.125);
        Ok(self.renderer.read_surface(self.surface)?)
    }

    fn shot(&mut self, name: &str, actor: &EntityTransform, matrices: &[Affine3]) -> ResultOf<()> {
        let mut c = self.renderer.commands();
        for &id in &self.parts {
            c.set_mesh_transform(
                id,
                LargeTransform::new(
                    DVec3::from_array(actor.translation.to_array().map(f64::from)),
                    actor.rotation,
                    actor.scale,
                ),
            );
            c.set_joint_palette(id, matrices)?;
        }
        self.renderer.apply(c)?;
        let pixels = self.pixels()?;
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > 130 && p[0] > p[2])
                .count()
                > 1000
        );
        fs::create_dir_all("target/shots")?;
        let mut encoder = png::Encoder::new(
            fs::File::create(format!("target/shots/{name}.png"))?,
            WIDTH,
            HEIGHT,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
        println!("{name} root {:.3}", actor.translation.x);
        Ok(())
    }
}

fn advance(actor: &mut EntityTransform, pose: &Pose) {
    actor.translation += actor.rotation * pose.motion().translation;
    actor.rotation *= pose.motion().rotation;
}

#[test]
#[ignore = "requires a Vulkan or D3D12 adapter"]
fn courier_frames() -> ResultOf<()> {
    let (scene, s) = fixture()?;
    let mut stage = Stage::new()?;
    stage.setup(&scene)?;
    let mut palette = Palette::new(&s)?;
    let mut world = World::new();
    let id = world.spawn_bundle((EntityTransform::IDENTITY,))?;
    let actor = world.get_mut::<EntityTransform>(id).ok_or("actor")?;
    let mut events = Events::new(16)?;
    let mut pool = PosePool::new(&s, 0, 3)?;
    let [a, b, out] = pool.batch()?;
    let clips = |i| clip(&s, &scene.animations[i], true);
    let walk = clips(0)?;
    let run = clips(1)?;
    for tick in 1..=4 {
        let t = tick as f32 * 0.25;
        walk.sample(t - 0.25, t, a, &mut events)?;
        run.sample(t - 0.25, t, b, &mut events)?;
        if tick == 1 {
            for (name, pose) in [("m1-walk", &*a), ("m1-run", &*b)] {
                let mut reference = EntityTransform::IDENTITY;
                advance(&mut reference, pose);
                stage.shot(name, &reference, palette.evaluate(pose)?)?;
            }
        }
        out.blend(a, b, 0.5, None)?;
        advance(actor, out);
        assert_eq!(actor.translation.x, 2. * t);
        stage.shot(&format!("m1-blend-{tick}"), actor, palette.evaluate(out)?)?;
    }
    *actor = EntityTransform::IDENTITY;
    let def = NetworkDef::compile(include_str!("locomotion.json"), &s, vec![walk, run])?;
    let mut net = def.instance()?;
    net.set(0, Value::Float(0.5))?;
    let mut scratch = def.scratch()?;
    for (tick, x) in [0.25, 0.625, 1.125, 1.625, 2.125].into_iter().enumerate() {
        net.update(0.25)?;
        assert_eq!(net.events().contains(&Event::Started(3, 0, 1)), tick == 1);
        assert_eq!(net.events().contains(&Event::Ended(3, 0, 1)), tick == 2);
        let pose = net.pose(&mut scratch)?;
        advance(actor, pose);
        assert_eq!(actor.translation.x, x);
        let matrices = palette.evaluate(pose)?;
        if tick == 3 {
            assert!(matrices[1].abs_diff_eq(Affine3::IDENTITY, 1e-5));
        }
        stage.shot(&format!("m2-{tick}"), actor, matrices)?;
    }
    *actor = EntityTransform::IDENTITY;
    actor.translation.y = 0.08;
    let def = NetworkDef::compile(include_str!("contact.json"), &s, vec![clips(2)?])?;
    let mut net = def.instance()?;
    let mut scratch = def.scratch()?;
    let mut terrain = Terrain(PhysicsWorld::new());
    terrain.0.insert_collider(
        ColliderBuilder::cuboid(5., 0.5, 1.5).translation(Vector::new(0., -0.5, 0.)),
        None,
    );
    terrain.0.step();
    for tick in 1..=7 {
        net.update(0.125)?;
        let end = actor.translation + Vec3::X * 0.125;
        net.set_world(Isometry3::from_rotation_translation(actor.rotation, end))?;
        let pose = net.pose_on(&mut scratch, &terrain)?;
        assert!(!net.events().iter().any(|e| matches!(e, Event::Fault(_))));
        advance(actor, pose);
        assert_eq!(actor.translation, end);
        let matrices = palette.evaluate(pose)?;
        let foot = actor.transform_point3(matrices[0].transform_point3(Vec3::new(0., 0., 0.28)));
        let x = if (2..6).contains(&tick) { 0.25 } else { end.x };
        println!("sole {foot:?}");
        let y = match tick {
            1 => 0.08,
            6 => 0.324835,
            7 => 0.175333,
            _ => 0.,
        };
        assert!(foot.abs_diff_eq(Vec3::new(x, y, 0.28), 0.0001));
        stage.shot(&format!("m3-{tick}"), actor, matrices)?;
    }
    Ok(())
}

// A CPU mesh only for the oracle. The courier always uses its uploaded bind vertices.
fn reference(source: &MeshData, matrices: &[Affine3; 4]) -> ResultOf<MeshData> {
    let weights = [0.125, 0.25, 0.125, 0.5];
    let linear = matrices
        .iter()
        .zip(weights)
        .fold(Mat3::ZERO, |sum, (m, w)| sum + m.matrix3 * w);
    let normal = linear
        .try_inverse()
        .ok_or("singular reference")?
        .transpose();
    let positions = source
        .positions()
        .iter()
        .map(|&p| {
            matrices
                .iter()
                .zip(weights)
                .fold(Vec3::ZERO, |sum, (m, w)| sum + m.transform_point3(p) * w)
        })
        .collect();
    let normals = source.normals().iter().map(|&n| normal * n).collect();
    Ok(MeshData::new(positions, source.indices().to_vec())?.with_normals(normals)?)
}

#[test]
#[ignore = "requires a Vulkan or D3D12 adapter"]
fn gpu_matches_reference() -> ResultOf<()> {
    let mut stage = Stage::new()?;
    let mut camera = stage.camera();
    let mut c = stage.renderer.commands();
    let view = c.spawn_camera(camera);
    let _ = c.spawn_light(Light::Directional(DirectionalLight::default()));
    let material = c.add_material(MaterialDesc::default());
    let source = MeshData::cube(1.45)?;
    let len = source.positions().len();
    let mesh = c.add_mesh(source.clone().with_skin(
        vec![[3, 0, 2, 1]; len],
        vec![[0.5, 0.125, 0.125, 0.25]; len],
    )?);
    let transforms = [at(-0.45, 2., 0.), at(2.2, 2., 0.)];
    let ids = [0, 1].map(|i| {
        c.spawn_mesh(MeshInstance::new(mesh, material, transforms[i]).with_object(i as u64 + 1))
    });
    let rest = [Affine3::IDENTITY; 4];
    let bent = [
        Affine3::from_rotation_x(0.9),
        Affine3::from_translation(Vec3::new(0.4, 1.0, 0.)),
        Affine3::from_scale(Vec3::new(0.5, 2., 1.)),
        Affine3::from_rotation_z(1.1),
    ];
    for id in ids {
        c.set_joint_palette(id, &rest)?;
    }
    stage.renderer.apply(c)?;
    let before = stage.pixels()?;
    for mode in [
        DebugView::None,
        DebugView::Normals,
        DebugView::Wireframe,
        DebugView::Overdraw,
        DebugView::ObjectIds,
    ] {
        let mut c = stage.renderer.commands();
        camera.debug_view = mode;
        c.update_camera(view, camera);
        for (i, id) in ids.into_iter().enumerate() {
            c.update_mesh(
                id,
                MeshInstance::new(mesh, material, transforms[i]).with_object(i as u64 + 1),
            );
        }
        c.set_joint_palette(ids[0], &bent)?;
        stage.renderer.apply(c)?;
        let gpu = stage.pixels()?;
        if mode == DebugView::None {
            let changed = gpu
                .as_chunks::<4>()
                .0
                .iter()
                .zip(before.as_chunks::<4>().0.iter())
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, _)| i % WIDTH as usize)
                .collect::<Vec<_>>();
            assert!(changed.len() > 5000);
            assert!(changed.iter().all(|&x| x < WIDTH as usize / 2));
        }
        let mut c = stage.renderer.commands();
        for (i, palette) in [&bent, &rest].into_iter().enumerate() {
            let baked = c.add_mesh(reference(&source, palette)?);
            c.update_mesh(
                ids[i],
                MeshInstance::new(baked, material, transforms[i]).with_object(i as u64 + 1),
            );
        }
        stage.renderer.apply(c)?;
        let cpu = stage.pixels()?;
        let errors = gpu
            .as_chunks::<4>()
            .0
            .iter()
            .zip(cpu.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(&x, &y)| x.abs_diff(y) > 2))
            .count();
        println!("{mode:?}: {errors} pixels outside tolerance");
        assert!(errors <= 32);
    }
    Ok(())
}

fn courier_rig(s: &Skeleton) -> ResultOf<Rig> {
    use Role::*;
    use Side::*;
    let roles = [
        Root,
        Pelvis,
        Thigh(Left),
        Shin(Left),
        Foot(Left),
        Thigh(Right),
        Shin(Right),
        Foot(Right),
        Spine(0),
        UpperArm(Left),
        UpperArm(Right),
    ];
    let partners = [0, 1, 5, 6, 7, 2, 3, 4, 8, 10, 9];
    let mut rows = vec![];
    for (node, role) in roles.into_iter().enumerate() {
        let other = partners[node];
        rows.push(Mapping {
            role,
            joint: s.joint(node)?.ok_or("courier joint")?,
            limit: std::f32::consts::PI,
            mirror: (node != other).then_some(roles[other]),
        });
    }
    Ok(Rig::new(s, &rows, Lateral::Z)?)
}

fn transfer_frames(mut gpu: Option<&mut Stage>) -> ResultOf<()> {
    use Role::*;
    use Side::*;
    use pragma_animation::{
        network::{Budget, Lod, LodPlayer, LodScratch, Request},
        retarget::*,
    };
    let (scene, s) = fixture()?;
    if let Some(stage) = gpu.as_mut() {
        stage.setup(&scene)?;
    }
    let target = courier_rig(&s)?;
    let mut palette = Palette::new(&s)?;
    let mut actor = EntityTransform::IDENTITY;
    let mut capture = |name: &str, actor: &EntityTransform, pose: &Pose| -> ResultOf<Vec3> {
        let matrices = palette.evaluate(pose)?;
        if let Some(stage) = gpu.as_mut() {
            stage.shot(name, actor, matrices)?;
        }
        Ok(actor.transform_point3(matrices[0].transform_point3(Vec3::new(0., 0., 0.28))))
    };
    let tips = [
        Endpoint {
            joint: 9,
            offset: Vec3::X * 0.4,
        },
        Endpoint {
            joint: 10,
            offset: Vec3::X * 0.4,
        },
    ];
    let (walk, stats) = clip(&s, &scene.animations[0], true)?.compress(&tips, 0.001)?;
    println!("walk {stats:?}");
    assert!(stats.after < stats.before && stats.measured <= stats.bound && stats.bound <= 0.001);
    let mut out = Pose::new(&s, 0)?;
    walk.sample_pose(0., 0.25, &mut out)?;
    advance(&mut actor, &out);
    let a = capture("m4-walk", &actor, &out)?;
    target.mirror(&mut out)?;
    let b = capture("m4-mirror", &actor, &out)?;
    assert!(a.x > actor.translation.x + 0.5 && b.x < actor.translation.x - 0.5);
    assert!((a.z - b.z).abs() < 1e-5);

    // The source has a 0.85 m thigh and a 0.65 m shin. Only the destination
    // has a mesh. Its two one-metre links still use the original inverse binds.
    let mut nodes = Vec::new();
    for (i, node) in scene.nodes.iter().take(11).enumerate() {
        let mut v = Vec3::from_array(node.trs.as_ref().ok_or("TRS")?.translation);
        match i {
            1 => v.y = 1.5,
            3 | 6 => v.y = -0.85,
            4 | 7 => v.y = -0.65,
            _ => (),
        }
        nodes.push(Node {
            local: Local::Trs(Transform::from_translation(v)),
            children: &node.children,
        });
    }
    let short = Skeleton::import(&nodes, &[4, 7, 9, 10], &[Affine3::IDENTITY; 4])?;
    let leg = [Thigh(Left), Shin(Left), Foot(Left)];
    let transfer = Retarget::new(&courier_rig(&short)?, &target, &leg)?;
    assert!((transfer.stride() - 4. / 3.).abs() < 1e-6);
    let (plant, stats) = clip(&short, &scene.animations[2], true)?.compress(&tips, 0.001)?;
    println!("plant {stats:?}");
    assert!(stats.after < stats.before && stats.bound <= 0.001);
    let stance = Stance::new(&plant, 1, 10, 11)?;
    let main = NetworkDef::compile(include_str!("contact.json"), &short, vec![plant.clone()])?;
    let cheap = NetworkDef::compile(
        r#"{"version":1,"expressions":[{"Const":{"Float":1}}],
        "nodes":[{"Clip":{"clip":0,"rate":0}}],"root":0}"#,
        &short,
        vec![plant],
    )?;
    let mut player = LodPlayer::new(&main, &cheap)?;
    let mut scratch = LodScratch::new(&main, &cheap)?;
    let mut budget = Budget::new(2, [8, 5, 3, 1, 0])?;
    let request = |id| Request {
        id,
        distance: id as u32,
        importance: 0,
        requested: Lod::Full,
        granted: Lod::Full,
    };
    let mut rows = [request(1), request(2)];
    let terrain = Terrain(PhysicsWorld::new());
    let mut source = Pose::new(&short, 0)?;
    actor = EntityTransform::IDENTITY;
    let anchor = Vec3::new(7. / 12., 0., 0.28);
    let hold = [Contact {
        chain: leg,
        point: anchor,
        pole: Vec3::X,
        rotation: Some(Quat::IDENTITY),
    }];
    for tick in 1..=6 {
        let report = budget.plan(&mut rows, 11)?;
        assert_eq!(
            (report.spent, report.degraded, rows[1].granted),
            (11, 1, Lod::Plain)
        );
        source.copy_from(player.step(rows[1].granted, 0.125, &mut scratch, &terrain)?)?;
        let active = stance.active(tick as f32 * 0.125)?;
        if active {
            // Leave room for the planted leg to flex as the hip passes the anchor.
            let mut hip = source.get(1)?;
            hip.translation.y -= 0.02;
            source.set(1, hip)?;
        }
        let end = actor.translation + source.motion().translation * transfer.stride();
        let world = Isometry3::from_rotation_translation(actor.rotation, end);
        let residual =
            transfer.apply(&source, &mut out, world, if active { &hold } else { &[] })?;
        advance(&mut actor, &out);
        assert!(residual < 1e-5 && (actor.translation.x - tick as f32 / 6.).abs() < 1e-5);
        let foot = capture(&format!("m4-transfer-{tick}"), &actor, &out)?;
        println!("tick {tick} sole {foot:?} residual {residual}");
        if active {
            assert!(foot.abs_diff_eq(anchor, 1e-5));
        }
        if tick == 6 {
            assert!(foot.y > 0.24 && (foot.x - 1.).abs() < 0.0001);
        }
    }
    Ok(())
}

#[test]
fn short_stride_and_world_contact() -> ResultOf<()> {
    transfer_frames(None)
}

#[test]
#[ignore = "requires a Vulkan or D3D12 adapter"]
fn retargeted_courier() -> ResultOf<()> {
    transfer_frames(Some(&mut Stage::new()?))
}
