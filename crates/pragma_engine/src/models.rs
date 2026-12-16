//! Project models shared by the editor and sandbox.
use crate::{
    assets::{
        BaseColor,
        assets::{
            AssetServer, Completion, DirectorySource, Gltf, GltfScene, Handle, Image, ServerConfig,
            Vfs,
        },
    },
    pragma_core::tasks::Executor,
    pragma_ecs::{Entity, EventCursor, Events, Query, World},
    pragma_math::{Mat4, Vec2, Vec3},
    pragma_runtime::{
        prelude::*,
        scene::{self, SceneData, SceneEntity},
    },
    renderer::{
        Mesh3d, RenderAssets,
        pragma_renderer::core::{
            ImageData, ImageFormat, LinearRgba, MaterialDesc, MeshData, TextureId,
        },
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

/// Stable reference to one primitive in a project model.
#[derive(Clone, Debug, Reflect, PartialEq, Eq, PartialOrd, Ord)]
#[reflect(crate = "crate::pragma_runtime::reflect", name = "pragma.ModelPart")]
pub struct ModelPart {
    /// Absolute VFS name.
    pub source: String,
    /// Mesh index.
    pub mesh: u32,
    /// Primitive index within the mesh.
    pub primitive: u32,
}

/// Register persistent components and completion events at build time.
pub fn register(world: &mut World) -> Result<(), RuntimeError> {
    TypeRegistry::update(world, |r| {
        r.register_component::<Name>()?;
        r.register_component::<ModelPart>()
    })?;
    world.insert_resource(Events::<Completion>::new());
    Ok(())
}

/// Convert the selected roots and their descendants into an editable scene.
///
/// The node indices are local ids. Instantiate with fresh ids in the destination.
///
/// ```
/// use pragma_engine::{assets::assets::{GltfScene,Node},models::hierarchy};
/// let mut model=GltfScene::default();
/// model.nodes.push(Node{matrix:[[1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,1.,0.],[2.,0.,0.,1.]],mesh:None,children:vec![]});
/// model.roots.push(0);
/// assert_eq!(hierarchy("/model.glb",&model)?.entities.len(),1);
/// # Ok::<(),String>(())
/// ```
pub fn hierarchy(source: &str, scene: &GltfScene) -> Result<SceneData, String> {
    let limit = scene::ParseLimits::default().max_entities;
    if scene.roots.len() > limit {
        return Err("too many glTF roots".into());
    }
    let mut data = SceneData::new();
    let mut stack = scene.roots.clone();
    stack.reverse();
    let mut next = u64::try_from(scene.nodes.len()).map_err(|e| e.to_string())?;
    let mut visited = BTreeSet::new();
    while let Some(i) = stack.pop() {
        if !visited.insert(i) {
            return Err("duplicate or cyclic glTF node".into());
        }
        if data.entities.len() >= limit {
            return Err("too many glTF entities".into());
        }
        let node = scene.nodes.get(i).ok_or("missing node")?;
        if stack.len().saturating_add(node.children.len()) > limit {
            return Err("too many glTF children".into());
        }
        let [a, b, c, d] = node.matrix;
        let (scale, rotation, translation) =
            Mat4::from_cols(a.into(), b.into(), c.into(), d.into())
                .to_scale_rotation_translation()
                .ok_or("invalid node transform")?;
        let mut entity = SceneEntity::new(i as u64)
            .with_component("pragma.Name", Value::from(format!("Node {i}")))
            .with_component(
                "pragma.Transform",
                Transform {
                    scale,
                    rotation,
                    translation,
                }
                .to_value(),
            );
        stack.extend(node.children.iter().rev().copied());
        entity
            .children
            .extend(node.children.iter().map(|&n| n as u64));
        if let Some(index) = node.mesh {
            let parts = scene.meshes.get(index).ok_or("missing mesh")?;
            if parts.len() > 1 && data.entities.len().saturating_add(parts.len()) >= limit {
                return Err("too many glTF primitives".into());
            }
            for p in 0..parts.len() {
                let part = ModelPart {
                    source: source.into(),
                    mesh: u32::try_from(index).map_err(|e| e.to_string())?,
                    primitive: u32::try_from(p).map_err(|e| e.to_string())?,
                };
                if parts.len() == 1 {
                    entity = entity.with_component("pragma.ModelPart", part.to_value());
                } else {
                    entity.children.push(next);
                    data.entities.push(
                        SceneEntity::new(next)
                            .with_component("pragma.Name", Value::from(format!("Part {p}")))
                            .with_component("pragma.Transform", Transform::default().to_value())
                            .with_component("pragma.ModelPart", part.to_value()),
                    );
                    next = next.checked_add(1).ok_or("too many primitives")?;
                }
            }
        }
        data.entities.push(entity);
    }
    data.validate().map_err(|e| e.to_string())?;
    Ok(data)
}

/// Runner-owned asset server and renderer cache.
#[derive(Debug)]
pub struct Models {
    query: Option<Query<(Entity, &'static ModelPart)>>,
    server: AssetServer,
    scenes: BTreeMap<String, Handle<GltfScene>>,
    images: BTreeMap<String, Handle<Image>>,
    textures: BTreeMap<String, TextureId>,
    failed: BTreeSet<String>,
    parts: BTreeMap<ModelPart, Mesh3d>,
    cursor: EventCursor<Completion>,
    initial: Option<String>,
    bound: BTreeMap<Entity, ModelPart>,
}
impl Models {
    /// Mount a project directory.
    pub fn new(executor: Executor, root: PathBuf) -> Self {
        let mut v = Vfs::default();
        v.mount(0, DirectorySource::new(root));
        let mut server = AssetServer::new(executor, v, ServerConfig::default());
        server.register(Gltf);
        server.register(BaseColor);
        Self {
            query: None,
            server,
            scenes: BTreeMap::new(),
            images: BTreeMap::new(),
            textures: BTreeMap::new(),
            failed: BTreeSet::new(),
            parts: BTreeMap::new(),
            cursor: EventCursor::default(),
            initial: None,
            bound: BTreeMap::new(),
        }
    }
    /// Instantiate a standalone sandbox model once it becomes available.
    pub fn open(&mut self, path: String) {
        self.load(&path);
        self.initial = Some(path);
    }
    fn load(&mut self, path: &str) {
        if !self.scenes.contains_key(path) {
            match self.server.load(path) {
                Ok(h) => {
                    self.scenes.insert(path.into(), h);
                }
                Err(e) => tracing::warn!("{e}"),
            }
        }
    }
    /// Publish external completions and reconcile the previous frame before extraction.
    pub fn frame(&mut self, world: &mut World, input: &mut FrameInput) -> Result<(), RuntimeError> {
        for event in self
            .server
            .poll_completed()
            .into_iter()
            .chain(self.server.poll_reloads())
        {
            input.events.send(event)?;
        }
        let mut dirty = BTreeSet::new();
        let batch = world
            .resource::<Events<Completion>>()
            .map(|events| self.cursor.read(&events).cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for event in &batch {
            self.server.apply(event);
            let path = event.path().name();
            tracing::info!("asset {path} generation {}", event.generation());
            if event.error().is_none()
                && let Some(&id) = self.textures.get(path)
                && !self.failed.contains(path)
                && let Some(data) = self.image_data(path)
                && let Some(assets) = world.resource_mut::<RenderAssets>()
            {
                assets.commands().replace_texture(id, data);
                tracing::info!("updated texture {path}");
                continue;
            }
            dirty.insert(path.to_owned());
            if let Some(error) = event.error() {
                tracing::warn!("{error}");
                eprintln!("{error}");
                self.failed.insert(path.into());
            } else {
                self.failed.remove(path);
            }
        }
        if let Some(path) = &self.initial
            && let Some(scene) = self.scenes.get(path).and_then(|h| self.server.get(h))
        {
            let data = hierarchy(path, &scene).map_err(RuntimeError::custom)?;
            let types = TypeRegistry::from_world(world);
            scene::instantiate(world, &types, &data, scene::LoadMode::Fresh)
                .map_err(|e| RuntimeError::custom(format_args!("{e}")))?;
            self.initial = None;
        }
        // A missing image also hides every part that uses it. Reconsider those
        // parts on recovery, even when no texture was ever uploaded.
        let mut sources = BTreeSet::new();
        if !dirty.is_empty() {
            for (name, handle) in &self.scenes {
                if dirty.contains(name)
                    || self
                        .server
                        .get(handle)
                        .is_some_and(|scene| scene.images.iter().any(|p| dirty.contains(p.name())))
                {
                    sources.insert(name.clone());
                }
            }
        }
        let mut changes = Vec::new();
        let query = match &mut self.query {
            Some(q) => q,
            None => self.query.insert(Query::new()?),
        };
        for (e, part) in query.iter(world)? {
            if sources.contains(&part.source) || self.bound.get(&e) != Some(part) {
                changes.push((e, part.clone()));
            }
        }
        let mut removed = Vec::new();
        self.bound.retain(|&e, _| {
            if world.get::<ModelPart>(e).is_none() {
                removed.push(e);
                false
            } else {
                true
            }
        });
        for e in removed {
            if world.get::<Mesh3d>(e).is_some() {
                world.remove::<Mesh3d>(e)?;
            }
        }
        if !dirty.is_empty()
            && let Some(assets) = world.resource_mut::<RenderAssets>()
        {
            let render = assets.commands();
            self.parts.retain(|part, m| {
                if !sources.contains(&part.source) {
                    return true;
                }
                render.remove_mesh(m.mesh);
                render.remove_material(m.material);
                false
            });
            for path in dirty {
                if let Some(id) = self.textures.remove(&path) {
                    render.remove_texture(id);
                }
            }
        }
        for (e, part) in changes {
            self.load(&part.source);
            let mesh = world
                .resource_mut::<RenderAssets>()
                .and_then(|assets| self.resolve(&part, assets));
            self.bound.insert(e, part);
            if let Some(m) = mesh {
                world.insert(e, m)?;
            } else if world.get::<Mesh3d>(e).is_some() {
                world.remove::<Mesh3d>(e)?;
            }
        }
        Ok(())
    }
    fn image_data(&self, name: &str) -> Option<ImageData> {
        let image = self.server.get(self.images.get(name)?)?;
        let [w, h] = image.size;
        ImageData::new(ImageFormat::Rgba8UnormSrgb, w, h, image.bytes.clone()).ok()
    }
    fn resolve(&mut self, part: &ModelPart, assets: &mut RenderAssets) -> Option<Mesh3d> {
        if let Some(m) = self.parts.get(part) {
            return Some(*m);
        }
        if self.failed.contains(&part.source) {
            return None;
        }
        let scene = self.server.get(self.scenes.get(&part.source)?)?;
        let Some(m) = scene
            .meshes
            .get(part.mesh as usize)
            .and_then(|mesh| mesh.get(part.primitive as usize))
        else {
            tracing::warn!("missing model part {part:?}");
            return None;
        };
        let render = assets.commands();
        let mut desc = MaterialDesc {
            base_color: LinearRgba::rgb(1., 1., 1.),
            metallic: 1.,
            roughness: 1.,
            ..Default::default()
        };
        if let Some(mat) = m.material.and_then(|i| scene.materials.get(i)) {
            let [r, g, b, a] = mat.color;
            desc.base_color = LinearRgba::new(r, g, b, a);
            desc.metallic = mat.metallic;
            desc.roughness = mat.roughness;
            if let Some(path) = &mat.textures.base_color {
                let name = path.name();
                if self.failed.contains(name) {
                    return None;
                }
                if !self.images.contains_key(name) {
                    let handle = self
                        .server
                        .load(name)
                        .map_err(|e| tracing::warn!("{e}"))
                        .ok()?;
                    self.images.insert(name.into(), handle);
                }
                if !self.textures.contains_key(name) {
                    let data = self.image_data(name)?;
                    self.textures.insert(name.into(), render.add_texture(data));
                }
                desc.base_color_texture = self.textures.get(name).copied();
            }
        }
        let vec3 = |&[x, y, z]: &[f32; 3]| Vec3::new(x, y, z);
        let mut mesh =
            MeshData::new(m.positions.iter().map(vec3).collect(), m.indices.clone()).ok()?;
        if !m.normals.is_empty() {
            mesh = mesh
                .with_normals(m.normals.iter().map(vec3).collect())
                .ok()?;
        }
        if !m.uv.is_empty() {
            mesh = mesh
                .with_uvs(m.uv.iter().map(|&[u, v]| Vec2::new(u, v)).collect())
                .ok()?;
        }
        let result = Mesh3d::new(render.add_mesh(mesh), render.add_material(desc));
        self.parts.insert(part.clone(), result);
        Some(result)
    }
}
