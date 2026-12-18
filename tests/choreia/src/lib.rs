//! Local assembly of Assets, Choreia and Renderer. See the visual integration test.
#![forbid(unsafe_code)]

use pragma_animation::{
    AnimationError,
    core::{math::*, *},
};
use pragma_engine_assets::assets;
use pragma_renderer::core::{AssetError, MeshData};

fn affine(columns: [[f32; 4]; 4]) -> Affine3 {
    let [x, y, z, w] = columns.map(Vec4::from_array);
    Affine3::from_mat4(Mat4::from_cols(x, y, z, w))
}

/// Import document nodes and preserve the skin's vertex order.
///
/// # Errors
///
/// Reject invalid skeletons and skins larger than a renderer palette.
pub fn bind(scene: &assets::GltfScene, skin: &assets::Skin) -> Result<Skeleton, AnimationError> {
    if skin.joints.len() > MeshData::MAX_JOINTS {
        return Err(AnimationError::Invalid("renderer joint limit"));
    }
    let nodes: Vec<_> = scene
        .nodes
        .iter()
        .map(|n| Node {
            children: &n.children,
            local: match &n.trs {
                Some(t) => Local::Trs(Transform {
                    translation: Vec3::from_array(t.translation),
                    rotation: Quat::from_array(t.rotation),
                    scale: Vec3::from_array(t.scale),
                }),
                None => Local::Fixed(affine(n.matrix)),
            },
        })
        .collect();
    let inverse: Vec<_> = skin
        .inverse_bind_matrices
        .iter()
        .copied()
        .map(affine)
        .collect();
    Skeleton::import(&nodes, &skin.joints, &inverse)
}

/// Convert a decoded primitive once, preserving its bind positions and vertex order.
///
/// # Errors
///
/// Return the renderer's validation error for malformed geometry or skin data.
pub fn mesh(source: &assets::MeshData) -> Result<MeshData, AssetError> {
    let mut data = MeshData::new(
        source
            .positions
            .iter()
            .copied()
            .map(Vec3::from_array)
            .collect(),
        source.indices.clone(),
    )?;
    if !source.normals.is_empty() {
        data = data.with_normals(
            source
                .normals
                .iter()
                .copied()
                .map(Vec3::from_array)
                .collect(),
        )?;
    }
    if !source.uv.is_empty() {
        data = data.with_uvs(source.uv.iter().copied().map(Vec2::from_array).collect())?;
    }
    if source.joints.is_empty() && source.weights.is_empty() {
        return Ok(data);
    }
    data.with_skin(source.joints.clone(), source.weights.clone())
}

/// Reusable model and draw matrices for one skeleton.
///
/// ```
/// use choreia_integration::Palette;
/// use pragma_animation::core::{Pose, AnimationError};
/// fn evaluate(pose: &Pose) -> Result<(), AnimationError> {
///     let mut scratch = Palette::new(pose.skeleton())?;
///     let matrices = scratch.evaluate(pose)?;
///     assert_eq!(matrices.len(), pose.skeleton().palette().len());
///     Ok(())
/// }
/// ```
pub struct Palette {
    skeleton: Skeleton,
    model: Vec<Affine3>,
    matrices: Vec<Affine3>,
}

impl Palette {
    /// Allocate once per independent pose.
    ///
    /// # Errors
    ///
    /// The skeleton needs between one and 256 palette slots.
    pub fn new(skeleton: &Skeleton) -> Result<Self, AnimationError> {
        if !(1..=MeshData::MAX_JOINTS).contains(&skeleton.palette().len()) {
            return Err(AnimationError::Invalid("renderer palette length"));
        }
        Ok(Self {
            skeleton: skeleton.clone(),
            model: vec![Affine3::IDENTITY; skeleton.rest().len()],
            matrices: vec![Affine3::IDENTITY; skeleton.palette().len()],
        })
    }

    /// Map bind vertices into actor space. Pass the actor world transform separately.
    /// A glTF skin replaces the mesh node transform. The pose already includes joint ancestors.
    ///
    /// # Errors
    ///
    /// Reject a pose from another skeleton or a non-finite product.
    pub fn evaluate(&mut self, pose: &Pose) -> Result<&[Affine3], AnimationError> {
        if !self.skeleton.same(pose.skeleton()) {
            return Err(AnimationError::Layout);
        }
        pose.local_to_model(&mut self.model)?;
        for (binding, slot) in self.skeleton.palette().iter().zip(&mut self.matrices) {
            *slot = *self
                .model
                .get(binding.joint)
                .ok_or(AnimationError::Layout)?
                * binding.inverse_bind;
            if !slot.is_finite() {
                return Err(AnimationError::Invalid("joint matrix"));
            }
        }
        Ok(&self.matrices)
    }
}
