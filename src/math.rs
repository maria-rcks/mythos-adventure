//! Minimal 3D math: vectors and 4x4 matrices. No dependencies.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec3 {
    pub const ZERO: Vec3 = v3(0.0, 0.0, 0.0);

    pub fn add(self, o: Vec3) -> Vec3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn sub(self, o: Vec3) -> Vec3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn scale(self, s: f32) -> Vec3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> Vec3 {
        let l = self.len();
        if l > 1e-8 {
            self.scale(1.0 / l)
        } else {
            Vec3::ZERO
        }
    }
    pub fn lerp(self, o: Vec3, t: f32) -> Vec3 {
        self.add(o.sub(self).scale(t))
    }
}

/// Column-major 4x4 matrix: m[col][row].
#[derive(Clone, Copy)]
pub struct Mat4(pub [[f32; 4]; 4]);

impl Mat4 {
    pub fn identity() -> Mat4 {
        let mut m = [[0.0; 4]; 4];
        for (i, col) in m.iter_mut().enumerate() {
            col[i] = 1.0;
        }
        Mat4(m)
    }

    pub fn mul(self, o: Mat4) -> Mat4 {
        let mut r = [[0.0; 4]; 4];
        for (c, rcol) in r.iter_mut().enumerate() {
            for (row, cell) in rcol.iter_mut().enumerate() {
                let mut s = 0.0;
                for k in 0..4 {
                    s += self.0[k][row] * o.0[c][k];
                }
                *cell = s;
            }
        }
        Mat4(r)
    }

    /// Transform a point (w = 1), returning (x, y, z, w).
    pub fn mul_point(self, p: Vec3) -> [f32; 4] {
        let m = &self.0;
        [
            m[0][0] * p.x + m[1][0] * p.y + m[2][0] * p.z + m[3][0],
            m[0][1] * p.x + m[1][1] * p.y + m[2][1] * p.z + m[3][1],
            m[0][2] * p.x + m[1][2] * p.y + m[2][2] * p.z + m[3][2],
            m[0][3] * p.x + m[1][3] * p.y + m[2][3] * p.z + m[3][3],
        ]
    }

    /// Transform a direction (w = 0), ignoring translation.
    pub fn mul_dir(self, p: Vec3) -> Vec3 {
        let m = &self.0;
        v3(
            m[0][0] * p.x + m[1][0] * p.y + m[2][0] * p.z,
            m[0][1] * p.x + m[1][1] * p.y + m[2][1] * p.z,
            m[0][2] * p.x + m[1][2] * p.y + m[2][2] * p.z,
        )
    }

    pub fn translate(t: Vec3) -> Mat4 {
        let mut m = Mat4::identity();
        m.0[3][0] = t.x;
        m.0[3][1] = t.y;
        m.0[3][2] = t.z;
        m
    }

    pub fn scale(s: Vec3) -> Mat4 {
        let mut m = Mat4::identity();
        m.0[0][0] = s.x;
        m.0[1][1] = s.y;
        m.0[2][2] = s.z;
        m
    }

    pub fn rot_y(a: f32) -> Mat4 {
        let (s, c) = a.sin_cos();
        let mut m = Mat4::identity();
        m.0[0][0] = c;
        m.0[0][2] = -s;
        m.0[2][0] = s;
        m.0[2][2] = c;
        m
    }

    pub fn rot_x(a: f32) -> Mat4 {
        let (s, c) = a.sin_cos();
        let mut m = Mat4::identity();
        m.0[1][1] = c;
        m.0[1][2] = s;
        m.0[2][1] = -s;
        m.0[2][2] = c;
        m
    }

    /// View matrix for a camera at `eye` with the given yaw/pitch (radians).
    /// Yaw 0 looks down -Z; positive yaw turns left-handed toward +X.
    pub fn view(eye: Vec3, yaw: f32, pitch: f32) -> Mat4 {
        Mat4::rot_x(-pitch)
            .mul(Mat4::rot_y(-yaw))
            .mul(Mat4::translate(eye.scale(-1.0)))
    }

    /// Perspective projection. `aspect` is width / height in *pixels*.
    pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
        let f = 1.0 / (fov_y * 0.5).tan();
        let mut m = Mat4([[0.0; 4]; 4]);
        m.0[0][0] = f / aspect;
        m.0[1][1] = f;
        m.0[2][2] = (far + near) / (near - far);
        m.0[2][3] = -1.0;
        m.0[3][2] = (2.0 * far * near) / (near - far);
        m
    }
}

/// Deterministic integer hash to [0, 1).
pub fn hash01(i: i32, j: i32, salt: u32) -> f32 {
    let mut h = (i as u32).wrapping_mul(374761393)
        ^ (j as u32).wrapping_mul(668265263)
        ^ salt.wrapping_mul(2246822519);
    h ^= h >> 13;
    h = h.wrapping_mul(1274126177);
    h ^= h >> 16;
    (h & 0xffff) as f32 / 65536.0
}

/// Smooth 2D value noise in [0, 1).
pub fn vnoise(x: f32, y: f32, salt: u32) -> f32 {
    let xi = x.floor();
    let yi = y.floor();
    let (fx, fy) = (smoothstep(x - xi), smoothstep(y - yi));
    let (i, j) = (xi as i32, yi as i32);
    let a = hash01(i, j, salt);
    let b = hash01(i + 1, j, salt);
    let c = hash01(i, j + 1, salt);
    let d = hash01(i + 1, j + 1, salt);
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}

/// Two-octave fractal value noise in [0, 1).
pub fn fbm(x: f32, y: f32, salt: u32) -> f32 {
    vnoise(x, y, salt) * 0.65 + vnoise(x * 2.3, y * 2.3, salt ^ 0x9e37) * 0.35
}

/// Hermite smoothstep for animation easing.
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Shortest-path angle interpolation helper.
pub fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let mut d = (b - a) % (std::f32::consts::TAU);
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    } else if d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    a + d * t
}
