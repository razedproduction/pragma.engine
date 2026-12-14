//! The sandbox's primitives, generated in code: a cube, a plane, a sphere and a capsule.
//!
//! Each is centered on the origin with outward normals and texture coordinates. Mesh generation
//! is an algorithm and belongs in a component; until pragma.component-renderer or
//! pragma.component-assets has primitives, the sandbox makes its own.

// Index arithmetic on small, fixed segment counts: the totals fit in `u32` by construction.
#![allow(clippy::arithmetic_side_effects)]

use std::f32::consts::{PI, TAU};

use pragma_engine::renderer::pragma_renderer::core::{AssetError, MeshData};
use pragma_engine::renderer::pragma_renderer::pragma_math::{Vec2, Vec3};

/// Segments around a sphere or a capsule.
const SEGMENTS: u32 = 32;
/// Rings from pole to pole of a sphere (a capsule's hemispheres take half each).
const RINGS: u32 = 16;

/// A cube with edges of `size`, flat-shaded.
pub fn cube(size: f32) -> Result<MeshData, AssetError> {
    let half = size * 0.5;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    for (normal, up) in [
        (Vec3::X, Vec3::Y),
        (Vec3::NEG_X, Vec3::Y),
        (Vec3::Y, Vec3::Z),
        (Vec3::NEG_Y, Vec3::Z),
        (Vec3::Z, Vec3::Y),
        (Vec3::NEG_Z, Vec3::Y),
    ] {
        let right = up.cross(normal);
        let base = positions.len() as u32;
        for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            positions.push((normal + right * u + up * v) * half);
            normals.push(normal);
            uvs.push(Vec2::new((u + 1.0) * 0.5, (1.0 - v) * 0.5));
        }
        indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    MeshData::new(positions, indices)?
        .with_normals(normals)?
        .with_uvs(uvs)
}

/// A square of `size` in the XZ plane, facing +Y.
pub fn plane(size: f32) -> Result<MeshData, AssetError> {
    let h = size * 0.5;
    let positions = vec![
        Vec3::new(-h, 0.0, h),
        Vec3::new(h, 0.0, h),
        Vec3::new(h, 0.0, -h),
        Vec3::new(-h, 0.0, -h),
    ];
    let uvs = vec![
        Vec2::new(0.0, 1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(0.0, 0.0),
    ];
    MeshData::new(positions, vec![0, 1, 2, 0, 2, 3])?
        .with_normals(vec![Vec3::Y; 4])?
        .with_uvs(uvs)
}

/// A UV sphere of `radius`.
pub fn sphere(radius: f32) -> Result<MeshData, AssetError> {
    capsule(0.0, radius)
}

/// A capsule along Y: two hemispheres of `radius` whose centers are `2 * half_height` apart
/// (a sphere when `half_height` is zero).
pub fn capsule(half_height: f32, radius: f32) -> Result<MeshData, AssetError> {
    let half_rings = RINGS / 2;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    // Rings from the north pole down; the equator is duplicated so each hemisphere has its own
    // center (a cylinder between them when `half_height > 0`).
    let mut rows = 0_u32;
    for (from, to, offset) in [
        (0, half_rings, half_height),
        (half_rings, RINGS, -half_height),
    ] {
        for ring in from..=to {
            let polar = PI * ring as f32 / RINGS as f32;
            let (sin_p, cos_p) = polar.sin_cos();
            for segment in 0..=SEGMENTS {
                let azimuth = TAU * segment as f32 / SEGMENTS as f32;
                let (sin_a, cos_a) = azimuth.sin_cos();
                let normal = Vec3::new(sin_p * cos_a, cos_p, -sin_p * sin_a);
                positions.push(normal * radius + Vec3::new(0.0, offset, 0.0));
                normals.push(normal);
                uvs.push(Vec2::new(
                    segment as f32 / SEGMENTS as f32,
                    ring as f32 / RINGS as f32,
                ));
            }
            rows += 1;
        }
    }
    let stride = SEGMENTS + 1;
    let mut indices = Vec::new();
    for row in 0..rows - 1 {
        for segment in 0..SEGMENTS {
            let a = row * stride + segment;
            let b = a + stride;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    MeshData::new(positions, indices)?
        .with_normals(normals)?
        .with_uvs(uvs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_primitive_is_valid_mesh_data() {
        assert!(cube(1.0).is_ok());
        assert!(plane(10.0).is_ok());
        assert!(sphere(0.5).is_ok());
        assert!(capsule(0.5, 0.25).is_ok());
    }
}
