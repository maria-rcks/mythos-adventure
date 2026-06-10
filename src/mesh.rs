//! Triangle meshes and procedural primitive builders.

use crate::math::{v3, Vec3};

#[derive(Clone, Default)]
pub struct Mesh {
    pub verts: Vec<Vec3>,
    /// Triangles as vertex indices, counter-clockwise when viewed from outside.
    pub tris: Vec<[u32; 3]>,
    /// Flat color per triangle (lit at render time).
    pub colors: Vec<[u8; 3]>,
    /// Per-triangle emissive factor 0..1 (1 = full-bright, ignores lighting).
    pub glow: Vec<f32>,
}

impl Mesh {
    pub fn new() -> Mesh {
        Mesh::default()
    }

    pub fn push_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [u8; 3], glow: f32) {
        let base = self.verts.len() as u32;
        self.verts.extend_from_slice(&[a, b, c]);
        self.tris.push([base, base + 1, base + 2]);
        self.colors.push(color);
        self.glow.push(glow);
    }

    pub fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [u8; 3], glow: f32) {
        self.push_tri(a, b, c, color, glow);
        self.push_tri(a, c, d, color, glow);
    }

    /// Append another mesh, offset by `at`.
    pub fn merge(&mut self, other: &Mesh, at: Vec3) {
        let base = self.verts.len() as u32;
        self.verts.extend(other.verts.iter().map(|v| v.add(at)));
        self.tris.extend(
            other
                .tris
                .iter()
                .map(|t| [t[0] + base, t[1] + base, t[2] + base]),
        );
        self.colors.extend_from_slice(&other.colors);
        self.glow.extend_from_slice(&other.glow);
    }

    /// Axis-aligned box centered at `c` with half-extents `h`.
    pub fn cuboid(c: Vec3, h: Vec3, color: [u8; 3]) -> Mesh {
        Mesh::cuboid_glow(c, h, color, 0.0)
    }

    pub fn cuboid_glow(c: Vec3, h: Vec3, color: [u8; 3], glow: f32) -> Mesh {
        let mut m = Mesh::new();
        let (x0, x1) = (c.x - h.x, c.x + h.x);
        let (y0, y1) = (c.y - h.y, c.y + h.y);
        let (z0, z1) = (c.z - h.z, c.z + h.z);
        let p = |x: f32, y: f32, z: f32| v3(x, y, z);
        // +Z front
        m.push_quad(
            p(x0, y0, z1),
            p(x1, y0, z1),
            p(x1, y1, z1),
            p(x0, y1, z1),
            color,
            glow,
        );
        // -Z back
        m.push_quad(
            p(x1, y0, z0),
            p(x0, y0, z0),
            p(x0, y1, z0),
            p(x1, y1, z0),
            color,
            glow,
        );
        // +X right
        m.push_quad(
            p(x1, y0, z1),
            p(x1, y0, z0),
            p(x1, y1, z0),
            p(x1, y1, z1),
            color,
            glow,
        );
        // -X left
        m.push_quad(
            p(x0, y0, z0),
            p(x0, y0, z1),
            p(x0, y1, z1),
            p(x0, y1, z0),
            color,
            glow,
        );
        // +Y top
        m.push_quad(
            p(x0, y1, z1),
            p(x1, y1, z1),
            p(x1, y1, z0),
            p(x0, y1, z0),
            color,
            glow,
        );
        // -Y bottom
        m.push_quad(
            p(x0, y0, z0),
            p(x1, y0, z0),
            p(x1, y0, z1),
            p(x0, y0, z1),
            color,
            glow,
        );
        m
    }

    /// Cylinder along Y from y0 to y1, radius r.
    pub fn cylinder(y0: f32, y1: f32, r: f32, segs: u32, color: [u8; 3]) -> Mesh {
        let mut m = Mesh::new();
        for i in 0..segs {
            let a0 = i as f32 / segs as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / segs as f32 * std::f32::consts::TAU;
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let b0 = v3(c0 * r, y0, s0 * r);
            let b1 = v3(c1 * r, y0, s1 * r);
            let t0 = v3(c0 * r, y1, s0 * r);
            let t1 = v3(c1 * r, y1, s1 * r);
            m.push_quad(b1, b0, t0, t1, color, 0.0);
            // caps
            m.push_tri(v3(0.0, y1, 0.0), t0, t1, color, 0.0);
            m.push_tri(v3(0.0, y0, 0.0), b1, b0, color, 0.0);
        }
        m
    }

    /// Cone along Y: base at y0 radius r, apex at y1.
    pub fn cone(y0: f32, y1: f32, r: f32, segs: u32, color: [u8; 3]) -> Mesh {
        let mut m = Mesh::new();
        let apex = v3(0.0, y1, 0.0);
        for i in 0..segs {
            let a0 = i as f32 / segs as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / segs as f32 * std::f32::consts::TAU;
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let b0 = v3(c0 * r, y0, s0 * r);
            let b1 = v3(c1 * r, y0, s1 * r);
            m.push_tri(b0, apex, b1, color, 0.0);
            m.push_tri(v3(0.0, y0, 0.0), b1, b0, color, 0.0);
        }
        m
    }

    /// Low-poly UV sphere.
    pub fn sphere(r: f32, lat: u32, lon: u32, color: [u8; 3], glow: f32) -> Mesh {
        let mut m = Mesh::new();
        let pt = |i: u32, j: u32| {
            let phi = i as f32 / lat as f32 * std::f32::consts::PI;
            let theta = j as f32 / lon as f32 * std::f32::consts::TAU;
            v3(
                r * phi.sin() * theta.cos(),
                r * phi.cos(),
                r * phi.sin() * theta.sin(),
            )
        };
        for i in 0..lat {
            for j in 0..lon {
                let a = pt(i, j);
                let b = pt(i + 1, j);
                let c = pt(i + 1, j + 1);
                let d = pt(i, j + 1);
                if i > 0 {
                    m.push_tri(a, d, b, color, glow);
                }
                if i + 1 < lat {
                    m.push_tri(b, d, c, color, glow);
                }
            }
        }
        m
    }
}
