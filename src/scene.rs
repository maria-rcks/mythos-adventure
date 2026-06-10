//! World geometry, inspectable objects, and scene assembly.

use crate::math::{fbm, hash01, smoothstep, v3, Vec3};
use crate::mesh::Mesh;

/// Terrain height at a world position: rolling value-noise hills, flattened
/// smoothly around gameplay areas (path, facility, pad, spawn, colossus) so
/// props and story beats sit on level ground.
pub fn terrain_h(x: f32, z: f32) -> f32 {
    // Distance to the nearest "must be flat" feature.
    let d_path = if (-12.5..=6.5).contains(&z) {
        (x.abs() - 2.0).max(0.0)
    } else {
        let ez = if z > 6.5 { 6.5 } else { -12.5 };
        (x.abs() - 2.0).max(0.0).hypot(z - ez)
    };
    let d_facility = {
        let dx = (x.abs() - 9.0).max(0.0);
        let dz = if z < -9.0 { 0.0 } else { z + 9.0 };
        dx.hypot(dz.max(0.0))
    };
    let d_pad = ((x - PAD_POS.x).hypot(z - PAD_POS.z) - 5.0).max(0.0);
    let d_colossus = ((x - COLOSSUS_POS.x).hypot(z - COLOSSUS_POS.z) - 3.5).max(0.0);
    let d_spawn = (x.hypot(z - PLAYER_START.z) - 2.5).max(0.0);
    let flat_d = d_path
        .min(d_facility)
        .min(d_pad)
        .min(d_colossus)
        .min(d_spawn);
    let weight = smoothstep((flat_d / 5.0).clamp(0.0, 1.0));

    let h = (fbm(x * 0.09 + 13.0, z * 0.09 + 7.0, 41) - 0.42) * 5.2
        + (fbm(x * 0.25, z * 0.25, 42) - 0.5) * 1.1;
    h * weight
}

pub const GROUND_GREEN_A: [u8; 3] = [56, 102, 65];
pub const GROUND_GREEN_B: [u8; 3] = [74, 124, 78];
const WALL: [u8; 3] = [120, 124, 132];
const WALL_DARK: [u8; 3] = [88, 92, 100];
const BAR: [u8; 3] = [40, 42, 48];
const TRUNK: [u8; 3] = [110, 78, 48];
const LEAF_A: [u8; 3] = [34, 90, 46];
const LEAF_B: [u8; 3] = [46, 110, 56];
const PAD: [u8; 3] = [70, 70, 74];
const ROCKET_BODY: [u8; 3] = [225, 225, 230];
const ROCKET_TIP: [u8; 3] = [40, 40, 44];
const FLAME: [u8; 3] = [255, 150, 40];
const MONO: [u8; 3] = [28, 28, 38];
const MONO_GLOW: [u8; 3] = [0, 220, 255];
pub const ORB: [u8; 3] = [255, 176, 64];
const WING: [u8; 3] = [150, 230, 255];

/// Where things live in the world.
pub const FACILITY_POS: Vec3 = v3(0.0, 0.0, -16.0);
pub const DOOR_POS: Vec3 = v3(0.0, 1.0, -12.4);
pub const ORB_CELL_POS: Vec3 = v3(0.0, 1.6, -14.5);
pub const PAD_POS: Vec3 = v3(10.0, 0.0, -7.0);
pub const COLOSSUS_POS: Vec3 = v3(7.0, 0.0, -5.0);
pub const TREES: [(f32, f32, f32); 7] = [
    (-9.0, -10.0, 1.0),
    (-12.0, -4.0, 1.2),
    (-6.0, -18.0, 0.9),
    (8.0, -16.0, 1.1),
    (14.0, -13.0, 0.8),
    (-14.0, -14.0, 1.3),
    (16.0, -2.0, 1.0),
];
pub const PLAYER_START: Vec3 = v3(0.0, 1.7, 4.0);

fn mix3(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
    ]
}

/// Grassy meadow: hash-noise shaded tiles, a worn dirt path to the jail
/// door, and scattered 3D grass tufts. Built once; ~1.6k tris total.
pub fn ground() -> Mesh {
    let mut m = Mesh::new();
    let n: i32 = 24;
    let tile = 2.0;
    let half = n as f32 * tile * 0.5;
    let path_dirt: [u8; 3] = [122, 100, 68];
    for i in 0..n {
        for j in 0..n {
            let x0 = -half + i as f32 * tile;
            let z0 = -half + j as f32 * tile;
            let cx = x0 + tile * 0.5;
            let cz = z0 + tile * 0.5;
            let hc = terrain_h(cx, cz);
            // Two octaves of tile noise + an occasional dry patch.
            let t = hash01(i, j, 1) * 0.7 + hash01(i / 3, j / 3, 2) * 0.3;
            let mut c = mix3(GROUND_GREEN_A, GROUND_GREEN_B, t);
            // Height tint: ridges dry out, hollows go lush.
            if hc > 0.4 {
                c = mix3(c, [134, 130, 76], ((hc - 0.4) * 0.45).min(0.5));
            } else if hc < -0.4 {
                c = mix3(c, [38, 82, 58], ((-hc - 0.4) * 0.5).min(0.5));
            }
            if hash01(i, j, 3) > 0.92 {
                c = mix3(c, [128, 122, 70], 0.5); // sun-dried grass
            }
            // Dirt path from the spawn point to the cell door.
            let on_path = cx.abs() < 1.6 && (-11.5..=6.0).contains(&cz);
            if on_path {
                c = mix3(path_dirt, c, hash01(i, j, 4) * 0.35);
            }
            // Drape the tile over the heightfield (corners shared between
            // neighbors, so the surface is continuous).
            let p = |x: f32, z: f32| v3(x, terrain_h(x, z), z);
            m.push_quad(
                p(x0, z0 + tile),
                p(x0 + tile, z0 + tile),
                p(x0 + tile, z0),
                p(x0, z0),
                c,
                0.0,
            );
        }
    }
    // Grass tufts: crossed double-sided blades, skipped on the path/pad.
    for i in 0..n {
        for j in 0..n {
            if hash01(i, j, 5) < 0.78 {
                continue;
            }
            let x = -half + (i as f32 + hash01(i, j, 6)) * tile;
            let z = -half + (j as f32 + hash01(i, j, 7)) * tile;
            let near_pad = (x - PAD_POS.x).hypot(z - PAD_POS.z) < 4.5;
            let in_facility = z < -10.0 && x.abs() < 7.5;
            let on_path = x.abs() < 1.8 && (-12.0..=6.5).contains(&z);
            if near_pad || in_facility || on_path {
                continue;
            }
            let base = terrain_h(x, z) - 0.02;
            let hgt = 0.35 + hash01(i, j, 8) * 0.3;
            let c = mix3([70, 130, 60], [104, 156, 66], hash01(i, j, 9));
            let w = 0.18;
            let tip = v3(x + (hash01(i, j, 10) - 0.5) * 0.3, base + hgt, z);
            for (dx, dz) in [(w, 0.0), (0.0, w)] {
                let a = v3(x - dx, base, z - dz);
                let b = v3(x + dx, base, z + dz);
                m.push_tri(a, b, tip, c, 0.0);
                m.push_tri(b, a, tip, c, 0.0);
            }
        }
    }
    m
}

/// The Glasswing containment facility: a bunker whose front is an open glass
/// cell with bars — you can see the prisoner, you just can't reach it.
pub fn facility() -> Mesh {
    let mut m = Mesh::new();
    let c = FACILITY_POS;
    // Main bunker body (behind the cell)
    m.merge(
        &Mesh::cuboid(v3(0.0, 2.2, -1.5), v3(6.0, 2.2, 2.0), WALL),
        c,
    );
    // Roof slab over the cell
    m.merge(
        &Mesh::cuboid(v3(0.0, 4.1, 2.2), v3(5.0, 0.3, 1.8), WALL_DARK),
        c,
    );
    // Side walls of the cell
    m.merge(
        &Mesh::cuboid(v3(-4.8, 1.9, 2.2), v3(0.25, 1.9, 1.8), WALL_DARK),
        c,
    );
    m.merge(
        &Mesh::cuboid(v3(4.8, 1.9, 2.2), v3(0.25, 1.9, 1.8), WALL_DARK),
        c,
    );
    // Cell floor
    m.merge(
        &Mesh::cuboid(v3(0.0, 0.05, 2.2), v3(5.0, 0.05, 1.8), [60, 64, 70]),
        c,
    );
    // Bars across the front
    for i in 0..9 {
        let x = -4.0 + i as f32;
        m.merge(&Mesh::cuboid(v3(x, 1.9, 3.6), v3(0.08, 1.9, 0.08), BAR), c);
    }
    // Sign block above the bars
    m.merge(
        &Mesh::cuboid_glow(v3(0.0, 4.55, 3.4), v3(2.6, 0.35, 0.1), WING, 0.55),
        c,
    );
    // Panel seams on the bunker walls (slightly proud, darker strips).
    for i in 0..5 {
        let x = -4.8 + i as f32 * 2.4;
        m.merge(
            &Mesh::cuboid(v3(x, 2.2, 0.52), v3(0.06, 2.0, 0.02), WALL_DARK),
            c,
        );
    }
    m.merge(
        &Mesh::cuboid(v3(0.0, 3.6, 0.52), v3(5.8, 0.06, 0.02), WALL_DARK),
        c,
    );
    // Roof gear: antenna mast with a warning light, plus an AC box.
    m.merge(&Mesh::cylinder(4.4, 7.0, 0.08, 5, [70, 74, 80]), c);
    m.merge(
        &Mesh::cuboid_glow(v3(0.0, 7.15, 0.0), v3(0.12, 0.12, 0.12), [255, 60, 60], 0.9),
        c,
    );
    m.merge(
        &Mesh::cuboid(v3(3.2, 4.7, -1.2), v3(0.8, 0.35, 0.6), [100, 104, 112]),
        c,
    );
    // Floodlight poles flanking the cell.
    for sx in [-1.0f32, 1.0] {
        let p = v3(sx * 7.5, 0.0, 5.5);
        m.merge(&Mesh::cylinder(0.0, 3.6, 0.1, 5, [60, 62, 68]), c.add(p));
        m.merge(
            &Mesh::cuboid_glow(
                v3(sx * -0.25, 3.7, 0.25),
                v3(0.3, 0.12, 0.3),
                [255, 240, 200],
                0.8,
            ),
            c.add(p),
        );
    }
    m
}

/// Is this spot free of the path, pad, facility, and story props?
fn spot_clear(x: f32, z: f32) -> bool {
    let on_path = x.abs() < 2.2 && (-12.5..=7.0).contains(&z);
    let near_pad = (x - PAD_POS.x).hypot(z - PAD_POS.z) < 5.5;
    let in_facility = z < -9.0 && x.abs() < 8.5;
    let near_colossus = (x - COLOSSUS_POS.x).hypot(z - COLOSSUS_POS.z) < 3.0;
    let near_badge = (x - 1.8f32).hypot(z + 10.5) < 1.5;
    let near_spawn = x.abs() < 2.0 && (z - PLAYER_START.z).abs() < 2.0;
    !(on_path || near_pad || in_facility || near_colossus || near_badge || near_spawn)
}

/// Static decoration: a forest ring, in-field trees, bushes, rocks and
/// flowers. One merged mesh, built once (~5k tris).
pub fn decor() -> Mesh {
    let mut m = Mesh::new();
    // Dense forest ring around the clearing.
    for i in 0..52i32 {
        let a = i as f32 / 52.0 * std::f32::consts::TAU;
        let r = 16.5 + hash01(i, 0, 21) * 6.0;
        let (x, z) = (a.sin() * r, -a.cos() * r - 4.0);
        if !spot_clear(x, z) || x.abs() > 23.5 || z.abs() > 23.5 {
            continue;
        }
        let s = 1.6 + hash01(i, 1, 22) * 1.4;
        m.merge(&tree(s), v3(x, terrain_h(x, z) - 0.15, z));
    }
    // A few mid-field trees for depth.
    for i in 0..10i32 {
        let x = (hash01(i, 2, 23) - 0.5) * 36.0;
        let z = (hash01(i, 3, 24) - 0.5) * 36.0 - 4.0;
        if spot_clear(x, z) {
            m.merge(
                &tree(1.2 + hash01(i, 4, 25) * 1.2),
                v3(x, terrain_h(x, z) - 0.15, z),
            );
        }
    }
    // Bushes: round shrubs half-sunk into the grass.
    for i in 0..16i32 {
        let x = (hash01(i, 5, 26) - 0.5) * 38.0;
        let z = (hash01(i, 6, 27) - 0.5) * 38.0 - 3.0;
        if spot_clear(x, z) {
            let r = 0.45 + hash01(i, 7, 28) * 0.4;
            let c = mix3([40, 96, 44], [70, 122, 52], hash01(i, 8, 29));
            m.merge(
                &Mesh::sphere(r, 4, 7, c, 0.0),
                v3(x, terrain_h(x, z) + r * 0.45, z),
            );
        }
    }
    // Rocks.
    for i in 0..12i32 {
        let x = (hash01(i, 9, 30) - 0.5) * 40.0;
        let z = (hash01(i, 10, 31) - 0.5) * 40.0 - 4.0;
        if spot_clear(x, z) {
            let s = 0.25 + hash01(i, 11, 32) * 0.5;
            let c = mix3([116, 116, 122], [88, 90, 96], hash01(i, 12, 33));
            m.merge(
                &Mesh::cuboid(v3(0.0, s * 0.4, 0.0), v3(s, s * 0.6, s * 0.8), c),
                v3(x, terrain_h(x, z) - s * 0.15, z),
            );
        }
    }
    // Flowers: little bright heads on the meadow.
    let petals: [[u8; 3]; 4] = [
        [235, 90, 90],
        [240, 220, 90],
        [240, 240, 240],
        [190, 120, 230],
    ];
    for i in 0..40i32 {
        let x = (hash01(i, 13, 34) - 0.5) * 34.0;
        let z = (hash01(i, 14, 35) - 0.5) * 34.0 - 3.0;
        if spot_clear(x, z) {
            let c = petals[(hash01(i, 15, 36) * 4.0) as usize % 4];
            m.merge(
                &Mesh::cuboid_glow(v3(0.0, 0.16, 0.0), v3(0.06, 0.05, 0.06), c, 0.25),
                v3(x, terrain_h(x, z), z),
            );
        }
    }
    m
}

pub fn tree(scale: f32) -> Mesh {
    let mut m = Mesh::new();
    m.merge(
        &Mesh::cylinder(0.0, 1.2 * scale, 0.22 * scale, 6, TRUNK),
        Vec3::ZERO,
    );
    let mut c1 = Mesh::cone(1.0 * scale, 2.6 * scale, 1.1 * scale, 7, LEAF_A);
    let c2 = Mesh::cone(1.9 * scale, 3.3 * scale, 0.8 * scale, 7, LEAF_B);
    c1.merge(&c2, Vec3::ZERO);
    m.merge(&c1, Vec3::ZERO);
    m
}

pub fn landing_pad() -> Mesh {
    let mut m = Mesh::new();
    m.merge(&Mesh::cylinder(0.0, 0.12, 3.2, 10, PAD), Vec3::ZERO);
    m.merge(
        &Mesh::cuboid_glow(v3(0.0, 0.13, 0.0), v3(0.5, 0.02, 0.5), [255, 220, 80], 0.6),
        Vec3::ZERO,
    );
    m
}

/// Rocket; `flame` adds an exhaust cone while landing.
pub fn rocket(flame: bool) -> Mesh {
    let mut m = Mesh::new();
    m.merge(&Mesh::cylinder(0.6, 6.0, 0.8, 8, ROCKET_BODY), Vec3::ZERO);
    m.merge(&Mesh::cone(6.0, 7.6, 0.8, 8, ROCKET_TIP), Vec3::ZERO);
    // Fins
    for i in 0..3 {
        let a = i as f32 / 3.0 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        m.merge(
            &Mesh::cuboid(
                v3(c * 1.0, 1.0, s * 1.0),
                v3(0.45 * c.abs() + 0.08, 0.9, 0.45 * s.abs() + 0.08),
                ROCKET_TIP,
            ),
            Vec3::ZERO,
        );
    }
    // Painted door + flag stripe (the paperwork hatch)
    m.merge(
        &Mesh::cuboid_glow(v3(0.0, 3.2, 0.82), v3(0.35, 0.6, 0.05), [200, 30, 30], 0.2),
        Vec3::ZERO,
    );
    if flame {
        m.merge(&Mesh::cone(0.55, -1.8, 0.55, 7, FLAME), Vec3::ZERO);
        // make the flame bright
        let n = m.glow.len();
        for g in m.glow[n - 14..].iter_mut() {
            *g = 0.9;
        }
    }
    m
}

/// Colossus 1: a black GPU monolith with glowing interconnect stripes.
pub fn colossus() -> Mesh {
    let mut m = Mesh::new();
    m.merge(
        &Mesh::cuboid(v3(0.0, 1.6, 0.0), v3(1.1, 1.6, 1.1), MONO),
        Vec3::ZERO,
    );
    for i in 0..4 {
        let y = 0.55 + i as f32 * 0.72;
        for s in [-1.12f32, 1.12] {
            m.merge(
                &Mesh::cuboid_glow(v3(0.0, y, s), v3(0.85, 0.07, 0.03), MONO_GLOW, 0.85),
                Vec3::ZERO,
            );
            m.merge(
                &Mesh::cuboid_glow(v3(s, y, 0.0), v3(0.03, 0.07, 0.85), MONO_GLOW, 0.85),
                Vec3::ZERO,
            );
        }
    }
    m.merge(
        &Mesh::cuboid_glow(v3(0.0, 3.28, 0.0), v3(0.5, 0.06, 0.5), MONO_GLOW, 0.9),
        Vec3::ZERO,
    );
    m
}

/// Claude, currently shaped like a warm glowing orb. `pulse` 0..1 scales glow.
pub fn orb(pulse: f32) -> Mesh {
    Mesh::sphere(0.55, 6, 10, ORB, 0.55 + 0.4 * pulse)
}

/// The Glasswing badge: a transparent-winged butterfly on a security chip.
pub fn glasswing() -> Mesh {
    let mut m = Mesh::new();
    // Chip base
    m.merge(
        &Mesh::cuboid(v3(0.0, -0.1, 0.0), v3(1.3, 0.08, 1.3), [20, 60, 30]),
        Vec3::ZERO,
    );
    for i in 0..3 {
        let o = -0.7 + i as f32 * 0.7;
        m.merge(
            &Mesh::cuboid_glow(
                v3(o, -0.02, -1.25),
                v3(0.08, 0.04, 0.12),
                [200, 180, 60],
                0.4,
            ),
            Vec3::ZERO,
        );
        m.merge(
            &Mesh::cuboid_glow(
                v3(o, -0.02, 1.25),
                v3(0.08, 0.04, 0.12),
                [200, 180, 60],
                0.4,
            ),
            Vec3::ZERO,
        );
    }
    // Butterfly body
    m.merge(&Mesh::cylinder(0.1, 1.0, 0.09, 6, [50, 40, 60]), Vec3::ZERO);
    // Four wings (double-sided quads)
    let wing = |m: &mut Mesh, sx: f32, y0: f32, y1: f32, reach: f32| {
        let a = v3(0.1 * sx, y0, 0.0);
        let b = v3(reach * sx, y0 + 0.15, -0.45);
        let c = v3(reach * sx, y1 + 0.2, -0.1);
        let d = v3(0.1 * sx, y1, 0.05);
        m.push_quad(a, b, c, d, WING, 0.5);
        m.push_quad(d, c, b, a, WING, 0.5);
    };
    wing(&mut m, 1.0, 0.55, 0.95, 1.1);
    wing(&mut m, -1.0, 0.55, 0.95, 1.1);
    wing(&mut m, 1.0, 0.25, 0.5, 0.8);
    wing(&mut m, -1.0, 0.25, 0.5, 0.8);
    m
}
