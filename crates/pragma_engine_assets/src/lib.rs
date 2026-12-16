//! Frame adapter for a static scene and its base color image.
#![forbid(unsafe_code)]
use assets::*;
pub use pragma_assets as assets;
use pragma_engine_core::{
    pragma_core::tasks::Executor,
    pragma_runtime::prelude::{FrameInput, RuntimeError},
};
use std::{path::PathBuf, sync::Arc};
/// Immutable render inputs delivered through the runtime.
#[derive(Debug)]
pub struct Ready(pub Arc<GltfScene>, pub Arc<Image>, pub Completion);
/// Pending sandbox project.
#[derive(Debug)]
pub struct Project {
    server: AssetServer,
    scene: Handle<GltfScene>,
    image: Option<Handle<Image>>,
    batch: Vec<Completion>,
}
impl Project {
    /// Queue the scene on the shared executor.
    pub fn open(e: Executor, root: PathBuf, name: &str) -> Result<Self, RuntimeError> {
        let mut v = Vfs::default();
        v.mount(0, DirectorySource::new(root));
        let mut server = AssetServer::new(e, v, ServerConfig::default());
        server.register(Gltf);
        server.register(BaseColor);
        let scene = server
            .load(name)
            .map_err(|e| RuntimeError::custom(format_args!("{e}")))?;
        Ok(Self {
            server,
            scene,
            image: None,
            batch: vec![],
        })
    }
    /// Publish last frame's candidates, then collect the next batch.
    pub fn frame(&mut self, input: &mut FrameInput, frame: u64) -> Result<(), RuntimeError> {
        for event in self.batch.drain(..) {
            input.events.send(event.clone())?;
            self.server.apply(&event);
            if let Some(error) = event.error() {
                eprintln!("frame {frame}: {error}");
                continue;
            }
            let Some(scene) = self.server.get(&self.scene) else {
                continue;
            };
            if event.id() == self.scene.id() {
                let path = base_color(&scene)
                    .ok_or_else(|| RuntimeError::custom("expected a base color map"))?;
                self.image = Some(
                    self.server
                        .load(path.name())
                        .map_err(|e| RuntimeError::custom(format_args!("{e}")))?,
                );
            } else if let Some(h) = &self.image
                && base_color(&scene) == Some(event.path())
                && let Some(image) = self.server.get(h)
            {
                input.events.send(Ready(scene, image, event))?;
            }
        }
        self.batch = self.server.poll_completed();
        self.batch.extend(self.server.poll_reloads());
        self.batch.sort_by_key(Completion::id);
        Ok(())
    }
}

// Expand color channels on the executor before publishing to the render system.
struct BaseColor;
impl Loader for BaseColor {
    type Output = Image;
    fn extensions(&self) -> &[&str] {
        Png.extensions()
    }
    fn sniff(&self, header: &[u8]) -> bool {
        Png.sniff(header)
    }
    fn decode(&self, b: &[u8], cx: &LoadCx<'_>) -> Result<Image, Stage> {
        let mut image = Png.decode(b, cx)?;
        match (image.depth, image.color) {
            (BitDepth::Eight, ColorType::Rgba) => (),
            (BitDepth::Eight, ColorType::Rgb) => {
                let n = image
                    .bytes
                    .as_chunks::<3>()
                    .0
                    .len()
                    .checked_mul(4)
                    .ok_or(Stage::Validate)?;
                if n > cx
                    .config()
                    .max_decoded_bytes
                    .saturating_sub(image.bytes.len())
                {
                    return Err(Stage::Validate);
                }
                let mut rgba = Vec::with_capacity(n);
                for pixel in image.bytes.as_chunks::<3>().0 {
                    rgba.extend_from_slice(pixel);
                    rgba.push(255)
                }
                image.bytes = rgba;
                image.color = ColorType::Rgba;
            }
            _ => return Err(Stage::Validate),
        }
        Ok(image)
    }
}

fn base_color(scene: &GltfScene) -> Option<&Path> {
    let index = scene.meshes.first()?.first()?.material?;
    scene.materials.get(index)?.textures.base_color.as_ref()
}
