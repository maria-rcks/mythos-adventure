//! Software 3D rasterizer drawing into a pixel framebuffer, plus a ratatui
//! widget that maps two vertical pixels per terminal cell via '▀'.
//! Ratatui's buffer diffing means only changed cells reach the terminal.

use crate::math::{fbm, v3, vnoise, Mat4, Vec3};
use crate::mesh::Mesh;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;

pub struct Framebuffer {
    pub w: usize,
    pub h: usize,
    color: Vec<[u8; 3]>,
    depth: Vec<f32>,
}

impl Framebuffer {
    pub fn new() -> Framebuffer {
        Framebuffer {
            w: 0,
            h: 0,
            color: Vec::new(),
            depth: Vec::new(),
        }
    }

    /// Resize (if needed) and clear with a vertical sky gradient.
    pub fn clear(&mut self, w: usize, h: usize, sky_top: [u8; 3], sky_bottom: [u8; 3]) {
        if self.w != w || self.h != h {
            self.w = w;
            self.h = h;
            self.color = vec![[0; 3]; w * h];
            self.depth = vec![f32::INFINITY; w * h];
        }
        for y in 0..h {
            let t = y as f32 / h.max(1) as f32;
            let c = lerp_rgb(sky_top, sky_bottom, t);
            let row = y * w;
            self.color[row..row + w].fill(c);
        }
        self.depth.fill(f32::INFINITY);
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        self.color[y * self.w + x]
    }

    pub fn set_px(&mut self, x: usize, y: usize, c: [u8; 3]) {
        self.color[y * self.w + x] = c;
    }

    /// Blend `c` over the existing pixel with alpha `a` (0..1).
    pub fn blend_px(&mut self, x: usize, y: usize, c: [u8; 3], a: f32) {
        let p = &mut self.color[y * self.w + x];
        *p = lerp_rgb(*p, c, a);
    }
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
    ]
}

pub struct Camera {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
}

pub struct RenderParams {
    /// World-space directional light (toward the light), normalized.
    pub light: Vec3,
    pub ambient: f32,
    pub fog_color: [u8; 3],
    /// Distance at which fog fully takes over. <= 0 disables fog.
    pub fog_far: f32,
    /// PS1-style integer vertex snapping (the polygon "jiggle").
    pub ps1_snap: bool,
}

/// Sky colors fed to the procedural background.
pub struct Sky {
    pub top: [u8; 3],
    pub bottom: [u8; 3],
}

/// Paint the full procedural sky: gradient, sun + halo, drifting cloud
/// banks, and a fogged mountain ridge on the horizon. Depth stays at
/// infinity so all geometry draws over it.
pub fn draw_sky(fb: &mut Framebuffer, cam: &Camera, sky: &Sky, sun_dir: Vec3) {
    let (w, h) = (fb.w, fb.h);
    if w == 0 || h == 0 {
        return;
    }
    let tan = (cam.fov_y * 0.5).tan();
    let aspect = w as f32 / h as f32;
    let rot = Mat4::rot_y(cam.yaw).mul(Mat4::rot_x(cam.pitch));
    let sun = sun_dir.norm();
    let mountain: [u8; 3] = [98, 108, 134];

    for y in 0..h {
        let vy = (1.0 - (y as f32 + 0.5) / h as f32 * 2.0) * tan;
        for x in 0..w {
            let vx = ((x as f32 + 0.5) / w as f32 * 2.0 - 1.0) * tan * aspect;
            let dir = rot.mul_dir(v3(vx, vy, -1.0)).norm();
            let elev = dir.y; // sin of elevation angle, good enough
            let azim = dir.x.atan2(-dir.z);

            // Base gradient by elevation.
            let t = ((0.45 - elev) * 1.4).clamp(0.0, 1.0);
            let mut c = lerp_rgb(sky.top, sky.bottom, t);

            // Sun disc + halo.
            let d = dir.dot(sun);
            let halo = ((d - 0.94) / 0.06).clamp(0.0, 1.0);
            if halo > 0.0 {
                c = lerp_rgb(c, [255, 236, 180], halo * halo * 0.85);
            }
            if d > 0.9985 {
                c = [255, 250, 225];
            }

            // Cloud banks above the horizon.
            if elev > 0.015 {
                let n = fbm(azim * 2.2, elev * 7.0 + 3.0, 11);
                let dens = ((n - 0.52) / 0.22).clamp(0.0, 1.0);
                if dens > 0.0 {
                    let shade =
                        lerp_rgb([248, 250, 252], [196, 204, 216], (1.0 - n).clamp(0.0, 1.0));
                    c = lerp_rgb(c, shade, dens * 0.9);
                }
            }

            // Distant mountain ridge, heavily fogged.
            let ridge =
                0.03 + vnoise(azim * 1.9 + 9.0, 0.0, 7) * 0.075 + vnoise(azim * 6.0, 0.5, 8) * 0.02;
            if elev < ridge {
                let depth_t = ((ridge - elev) / ridge.max(1e-3)).clamp(0.0, 1.0);
                let mc = lerp_rgb(mountain, [70, 84, 102], depth_t * 0.6);
                let haze = (1.0 - depth_t * 0.8).clamp(0.25, 1.0);
                c = lerp_rgb(mc, sky.bottom, haze * 0.55);
                // Snow caps on the higher peaks.
                if ridge > 0.085 && ridge - elev < 0.012 {
                    c = lerp_rgb(c, [235, 240, 245], 0.7);
                }
            }

            fb.color[y * w + x] = c;
        }
    }
    fb.depth.fill(f32::INFINITY);
}

/// 4x4 Bayer matrix, scaled to +-1 range.
const BAYER: [[f32; 4]; 4] = [
    [0.0, 8.0, 2.0, 10.0],
    [12.0, 4.0, 14.0, 6.0],
    [3.0, 11.0, 1.0, 9.0],
    [15.0, 7.0, 13.0, 5.0],
];

/// PS1 finish: ordered dither down to 15-bit color (5 bits per channel).
pub fn dither_ps1(fb: &mut Framebuffer) {
    for y in 0..fb.h {
        for x in 0..fb.w {
            let spread = (BAYER[y & 3][x & 3] / 16.0 - 0.5) * 8.0;
            let px = &mut fb.color[y * fb.w + x];
            for ch in px.iter_mut() {
                let v = (*ch as f32 + spread).clamp(0.0, 255.0);
                *ch = ((v as u8) & 0xf8) | (v as u8 >> 5); // 5-bit, rescaled
            }
        }
    }
}

const NEAR: f32 = 0.15;
const FAR: f32 = 120.0;

/// Render a mesh with a model transform into the framebuffer.
pub fn draw_mesh(
    fb: &mut Framebuffer,
    cam: &Camera,
    params: &RenderParams,
    mesh: &Mesh,
    model: Mat4,
) {
    if fb.w == 0 || fb.h == 0 {
        return;
    }
    let view = Mat4::view(cam.eye, cam.yaw, cam.pitch);
    let mv = view.mul(model);
    let proj = Mat4::perspective(cam.fov_y, fb.w as f32 / fb.h as f32, NEAR, FAR);

    // Pre-transform vertices to view space once.
    let vview: Vec<Vec3> = mesh
        .verts
        .iter()
        .map(|&p| {
            let q = mv.mul_point(p);
            v3(q[0], q[1], q[2])
        })
        .collect();

    // Light dir transformed into view space (model has no shear; fine for shading).
    let lview = Mat4::view(Vec3::ZERO, cam.yaw, cam.pitch).mul_dir(params.light);

    for (ti, tri) in mesh.tris.iter().enumerate() {
        let a = vview[tri[0] as usize];
        let b = vview[tri[1] as usize];
        let c = vview[tri[2] as usize];

        // Face normal in view space for shading + fog by face depth.
        let n = b.sub(a).cross(c.sub(a)).norm();
        let diffuse = n.dot(lview).max(0.0);
        let glow = mesh.glow[ti];
        let lit = (params.ambient + (1.0 - params.ambient) * diffuse).clamp(0.0, 1.0);
        let intensity = glow + (1.0 - glow) * lit;
        let base = mesh.colors[ti];
        let mut col = [
            (base[0] as f32 * intensity) as u8,
            (base[1] as f32 * intensity) as u8,
            (base[2] as f32 * intensity) as u8,
        ];
        if params.fog_far > 0.0 {
            let depth = -(a.z + b.z + c.z) / 3.0;
            let f = ((depth / params.fog_far).clamp(0.0, 1.0)).powi(2) * (1.0 - glow);
            col = lerp_rgb(col, params.fog_color, f);
        }

        // Clip against the near plane (view z <= -NEAR is visible).
        let mut poly = [Vec3::ZERO; 4];
        let n_pts = clip_near(a, b, c, &mut poly);
        for k in 1..n_pts.saturating_sub(1) {
            raster_tri(
                fb,
                &proj,
                poly[0],
                poly[k],
                poly[k + 1],
                col,
                params.ps1_snap,
            );
        }
    }
}

/// Sutherland–Hodgman clip of one triangle against z = -NEAR.
/// Writes up to 4 vertices into `out`, returns count.
fn clip_near(a: Vec3, b: Vec3, c: Vec3, out: &mut [Vec3; 4]) -> usize {
    let pts = [a, b, c];
    let inside = |p: Vec3| p.z <= -NEAR;
    let mut n = 0;
    for i in 0..3 {
        let p = pts[i];
        let q = pts[(i + 1) % 3];
        let pin = inside(p);
        let qin = inside(q);
        if pin {
            out[n] = p;
            n += 1;
        }
        if pin != qin {
            let t = (-NEAR - p.z) / (q.z - p.z);
            out[n] = p.lerp(q, t);
            n += 1;
        }
        if n == 4 {
            break;
        }
    }
    n
}

/// Project a view-space point to screen space; returns (x, y, depth).
fn project(fb: &Framebuffer, proj: &Mat4, p: Vec3) -> (f32, f32, f32) {
    let q = proj.mul_point(p);
    let w = q[3].max(1e-6);
    let ndc_x = q[0] / w;
    let ndc_y = q[1] / w;
    (
        (ndc_x * 0.5 + 0.5) * fb.w as f32,
        (1.0 - (ndc_y * 0.5 + 0.5)) * fb.h as f32,
        -p.z, // linear view-space depth for the z-buffer
    )
}

fn raster_tri(
    fb: &mut Framebuffer,
    proj: &Mat4,
    a: Vec3,
    b: Vec3,
    c: Vec3,
    col: [u8; 3],
    snap: bool,
) {
    let (mut ax, mut ay, az) = project(fb, proj, a);
    let (mut bx, mut by, bz) = project(fb, proj, b);
    let (mut cx, mut cy, cz) = project(fb, proj, c);
    if snap {
        // PS1 had no subpixel precision: vertices land on whole pixels,
        // which is exactly where the wobble comes from.
        ax = ax.round();
        ay = ay.round();
        bx = bx.round();
        by = by.round();
        cx = cx.round();
        cy = cy.round();
    }

    // Backface cull (screen-space winding).
    let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    if area >= -1e-6 {
        return;
    }
    let inv_area = 1.0 / area;

    let min_x = ax.min(bx).min(cx).floor().max(0.0) as usize;
    let max_x = (ax.max(bx).max(cx).ceil() as i64).min(fb.w as i64 - 1);
    let min_y = ay.min(by).min(cy).floor().max(0.0) as usize;
    let max_y = (ay.max(by).max(cy).ceil() as i64).min(fb.h as i64 - 1);
    if max_x < min_x as i64 || max_y < min_y as i64 {
        return;
    }
    // Perspective-correct depth via 1/z interpolation.
    let (iza, izb, izc) = (1.0 / az, 1.0 / bz, 1.0 / cz);

    for y in min_y..=max_y as usize {
        let py = y as f32 + 0.5;
        let row = y * fb.w;
        for x in min_x..=max_x as usize {
            let px = x as f32 + 0.5;
            let w0 = ((cx - bx) * (py - by) - (cy - by) * (px - bx)) * inv_area;
            let w1 = ((ax - cx) * (py - cy) - (ay - cy) * (px - cx)) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let z = 1.0 / (w0 * iza + w1 * izb + w2 * izc);
            let idx = row + x;
            if z < fb.depth[idx] {
                fb.depth[idx] = z;
                fb.color[idx] = col;
            }
        }
    }
}

/// Project a world point to pixel coordinates inside a viewport of
/// `px_w` x `px_h` pixels. Returns None if behind the camera.
pub fn world_to_px(px_w: usize, px_h: usize, cam: &Camera, p: Vec3) -> Option<(i32, i32)> {
    if px_w == 0 || px_h == 0 {
        return None;
    }
    let q = Mat4::view(cam.eye, cam.yaw, cam.pitch).mul_point(p);
    if q[2] > -NEAR {
        return None;
    }
    let proj = Mat4::perspective(cam.fov_y, px_w as f32 / px_h as f32, NEAR, FAR);
    let r = proj.mul_point(v3(q[0], q[1], q[2]));
    let w = r[3].max(1e-6);
    let sx = (r[0] / w * 0.5 + 0.5) * px_w as f32;
    let sy = (1.0 - (r[1] / w * 0.5 + 0.5)) * px_h as f32;
    Some((sx as i32, sy as i32))
}

/// Same, but in terminal-cell coordinates (two pixels per cell row).
pub fn world_to_cell(px_w: usize, px_h: usize, cam: &Camera, p: Vec3) -> Option<(i32, i32)> {
    world_to_px(px_w, px_h, cam, p).map(|(x, y)| (x, y / 2))
}

/// Cast a ray through a terminal cell and intersect the ground plane (y = 0).
pub fn cell_to_ground(
    px_w: usize,
    px_h: usize,
    cam: &Camera,
    cell_x: u16,
    cell_y: u16,
) -> Option<Vec3> {
    if px_w == 0 || px_h == 0 {
        return None;
    }
    let px = cell_x as f32 + 0.5;
    let py = cell_y as f32 * 2.0 + 1.0; // cell row -> pixel row center
    let ndc_x = px / px_w as f32 * 2.0 - 1.0;
    let ndc_y = 1.0 - py / px_h as f32 * 2.0;
    let tan = (cam.fov_y * 0.5).tan();
    let aspect = px_w as f32 / px_h as f32;
    // Ray in view space, rotated into world space (inverse of the view rotation).
    let dir_view = v3(ndc_x * tan * aspect, ndc_y * tan, -1.0);
    let dir = Mat4::rot_y(cam.yaw)
        .mul(Mat4::rot_x(cam.pitch))
        .mul_dir(dir_view);
    if dir.y >= -1e-4 {
        return None; // looking at the sky
    }
    let t = -cam.eye.y / dir.y;
    if !(0.0..200.0).contains(&t) {
        return None;
    }
    Some(cam.eye.add(dir.scale(t)))
}

/// Ratatui widget: blits the framebuffer using half-block characters,
/// two pixel rows per terminal row (fg = top pixel, bg = bottom pixel).
pub struct FbWidget<'a> {
    pub fb: &'a Framebuffer,
}

impl Widget for FbWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let w = (area.width as usize).min(self.fb.w);
        let rows = (area.height as usize).min(self.fb.h / 2);
        for ry in 0..rows {
            for rx in 0..w {
                let top = self.fb.pixel(rx, ry * 2);
                let bot = self.fb.pixel(rx, ry * 2 + 1);
                let cell = &mut buf[(area.x + rx as u16, area.y + ry as u16)];
                cell.set_symbol("▀");
                cell.set_style(
                    Style::new()
                        .fg(Color::Rgb(top[0], top[1], top[2]))
                        .bg(Color::Rgb(bot[0], bot[1], bot[2])),
                );
            }
        }
    }
}
