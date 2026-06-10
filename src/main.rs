mod font;
mod game;
mod math;
mod mesh;
mod render;
mod scene;

use std::io;
use std::time::{Duration, Instant};

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use ratatui::Frame;

use game::{Game, LineKind, Mode, ObjId, Stage, OBJECTS};
use math::{smoothstep, v3, Mat4, Vec3};
use mesh::Mesh;
use render::{Camera, FbWidget, Framebuffer, RenderParams};

/// Layout rects recorded each draw so mouse clicks can be hit-tested,
/// plus the in-progress drag state.
#[derive(Default)]
struct Ui {
    view: Rect,
    drag: Option<(u16, u16, bool)>, // (x, y, moved)
}

fn explore_camera(game: &Game) -> Camera {
    Camera {
        eye: game.cur_pos,
        yaw: game.cur_yaw,
        pitch: game.cur_pitch,
        fov_y: 1.05,
    }
}

/// Meshes built once; only transforms change per frame.
struct Assets {
    ground: Mesh,
    decor: Mesh,
    facility: Mesh,
    trees: Vec<(Mesh, Vec3)>,
    pad: Mesh,
    rocket: Mesh,
    rocket_flame: Mesh,
    colossus: Mesh,
    glasswing_world: Mesh,
    inspect_tree: Mesh,
    inspect_rocket: Mesh,
    inspect_colossus: Mesh,
    inspect_glasswing: Mesh,
}

impl Assets {
    fn load() -> Assets {
        Assets {
            ground: scene::ground(),
            decor: scene::decor(),
            facility: scene::facility(),
            trees: scene::TREES
                .iter()
                .map(|&(x, z, s)| {
                    (
                        scene::tree(s * 1.6),
                        v3(x, scene::terrain_h(x, z) - 0.15, z),
                    )
                })
                .collect(),
            pad: scene::landing_pad(),
            rocket: scene::rocket(false),
            rocket_flame: scene::rocket(true),
            colossus: scene::colossus(),
            glasswing_world: scene::glasswing(),
            inspect_tree: scene::tree(1.0),
            inspect_rocket: scene::rocket(false),
            inspect_colossus: scene::colossus(),
            inspect_glasswing: scene::glasswing(),
        }
    }
}

fn main() -> io::Result<()> {
    if std::env::args().any(|a| a == "--noterminal") {
        return run_window();
    }
    let mut terminal = ratatui::init();
    let _ = execute!(io::stdout(), EnableMouseCapture);
    let result = run(&mut terminal);
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

/// `--noterminal`: native window running the full chat-driven game at PS1
/// resolution. The conversation lives in a blurred, black, fading textbox
/// at the bottom; type to play, click the ground to walk, drag to pan.
fn run_window() -> io::Result<()> {
    use minifb::{
        InputCallback, Key, KeyRepeat, MouseButton as MfButton, MouseMode, Window, WindowOptions,
    };
    use std::sync::{Arc, Mutex};

    const VW: usize = 320; // genuine PlayStation pixels
    const VH: usize = 240;
    const SCALE: usize = 3;
    const BOX_H: usize = 78; // chat box height in pixels
    const FADE_H: f32 = 16.0; // fade-in band at the top of the box

    struct TypeSink(Arc<Mutex<Vec<char>>>);
    impl InputCallback for TypeSink {
        fn add_char(&mut self, uni: u32) {
            if let Some(c) = char::from_u32(uni) {
                if !c.is_control() {
                    self.0.lock().unwrap().push(c);
                }
            }
        }
    }

    let mut window = Window::new(
        "MYTHOS: The Glasswing Escape — type to play · Esc quits",
        VW * SCALE,
        VH * SCALE,
        WindowOptions::default(),
    )
    .map_err(|e| io::Error::other(e.to_string()))?;
    window.set_target_fps(60);
    let typed: Arc<Mutex<Vec<char>>> = Arc::new(Mutex::new(Vec::new()));
    window.set_input_callback(Box::new(TypeSink(typed.clone())));

    let assets = Assets::load();
    let mut game = Game::new();
    let mut fb = Framebuffer::new();
    let mut buf = vec![0u32; VW * SCALE * VH * SCALE];
    let mut drag: Option<(f32, f32, bool)> = None; // (x, y, moved) in fb px
    let mut last = Instant::now();

    while window.is_open() && !game.quit {
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;

        // Typed characters feed the chat input.
        for c in typed.lock().unwrap().drain(..) {
            game.input.push(c);
            game.dirty = true;
        }
        for key in window.get_keys_pressed(KeyRepeat::Yes) {
            match key {
                Key::Backspace => {
                    game.input.pop();
                    game.dirty = true;
                }
                Key::Enter => game.submit(),
                Key::Escape => game.quit = true,
                _ => {}
            }
        }

        // Mouse: drag pans (or spins the inspected object), click walks.
        let mouse = window.get_mouse_pos(MouseMode::Discard);
        let down = window.get_mouse_down(MfButton::Left);
        if let Some((wx, wy)) = mouse {
            let (mx, my) = (wx / SCALE as f32, wy / SCALE as f32);
            match (down, drag) {
                (true, None) => {
                    if (my as usize) < VH - BOX_H {
                        drag = Some((mx, my, false));
                    }
                }
                (true, Some((lx, ly, moved))) => {
                    let (dx, dy) = (mx - lx, my - ly);
                    if dx.abs() + dy.abs() > 0.5 {
                        match game.mode {
                            Mode::Explore => game.key_turn(-dx * 0.012, -dy * 0.02),
                            Mode::Inspect { .. } => game.rotate_inspect(dx * 0.02, dy * 0.03),
                        }
                        drag = Some((mx, my, moved || dx.abs() + dy.abs() > 2.0));
                    }
                }
                (false, Some((lx, ly, moved))) => {
                    drag = None;
                    if !moved && matches!(game.mode, Mode::Explore) {
                        window_click(&mut game, lx as i32, ly as i32, VW, VH);
                    }
                }
                (false, None) => {}
            }
        }
        if let Some((_, sy)) = window.get_scroll_wheel() {
            if sy.abs() > 0.1 {
                match game.mode {
                    Mode::Explore => game.key_move(sy.signum(), 0.0),
                    Mode::Inspect { .. } => game.rotate_inspect(sy.signum() * 0.25, 0.0),
                }
            }
        }

        game.tick(dt);
        if game.dirty {
            game.dirty = false;
            render_scene(&mut fb, &game, &assets, VW, VH);
            draw_chat_box(&mut fb, &game, BOX_H, FADE_H);
            for y in 0..VH {
                for x in 0..VW {
                    let [r, g, b] = fb.pixel(x, y);
                    let c = (r as u32) << 16 | (g as u32) << 8 | b as u32;
                    let row0 = y * SCALE * VW * SCALE + x * SCALE;
                    for sy in 0..SCALE {
                        let row = row0 + sy * VW * SCALE;
                        buf[row..row + SCALE].fill(c);
                    }
                }
            }
        }
        window
            .update_with_buffer(&buf, VW * SCALE, VH * SCALE)
            .map_err(|e| io::Error::other(e.to_string()))?;
    }
    Ok(())
}

/// Click in the window viewport: walk to the clicked object or ground spot.
fn window_click(game: &mut Game, px: i32, py: i32, vw: usize, vh: usize) {
    let cam = explore_camera(game);
    let mut best: Option<(ObjId, i32)> = None;
    for o in OBJECTS {
        if !game.object_exists(o.id) {
            continue;
        }
        if let Some((sx, sy)) = render::world_to_px(vw, vh, &cam, o.world_pos) {
            let d = (sx - px).abs() + (sy - py).abs();
            if d <= 14 && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((o.id, d));
            }
        }
    }
    if let Some((id, _)) = best {
        game.walk_to_object(id);
    } else if let Some(p) =
        render::cell_to_ground(vw, vh, &cam, px.max(0) as u16, (py.max(0) / 2) as u16)
    {
        game.walk_to_point(p);
    }
}

/// The window chat box: blur the scene behind it, fade in a black panel to
/// 0.8 opacity, then draw the conversation and the input line.
fn draw_chat_box(fb: &mut Framebuffer, game: &Game, box_h: usize, fade_h: f32) {
    let y0 = fb.h.saturating_sub(box_h);

    // Cheap two-pass box blur (radius 2) of the backdrop region.
    for pass in 0..2 {
        for y in y0..fb.h {
            for x in 0..fb.w {
                let mut acc = [0u32; 3];
                let mut n = 0u32;
                for k in -2i32..=2 {
                    let (sx, sy) = if pass == 0 {
                        ((x as i32 + k).clamp(0, fb.w as i32 - 1), y as i32)
                    } else {
                        (x as i32, (y as i32 + k).clamp(y0 as i32, fb.h as i32 - 1))
                    };
                    let p = fb.pixel(sx as usize, sy as usize);
                    for ch in 0..3 {
                        acc[ch] += p[ch] as u32;
                    }
                    n += 1;
                }
                fb.set_px(
                    x,
                    y,
                    [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8],
                );
            }
        }
    }
    // Black panel fading from transparent to 0.8 opacity.
    for y in y0..fb.h {
        let a = 0.8 * (((y - y0) as f32) / fade_h).clamp(0.0, 1.0);
        for x in 0..fb.w {
            fb.blend_px(x, y, [0, 0, 0], a);
        }
    }

    // Conversation: last few lines + the input prompt.
    let line_count = (box_h - 14) / font::CHAR_H - 1;
    let text_y0 = y0 + 8;
    let lines: Vec<(LineKind, String)> = game
        .log
        .iter()
        .rev()
        .take(line_count)
        .rev()
        .cloned()
        .collect();
    for (i, (kind, text)) in lines.iter().enumerate() {
        let color = match kind {
            LineKind::Player => [140, 210, 140],
            LineKind::Narrator => [225, 225, 215],
            LineKind::Claude => [255, 186, 90],
            LineKind::System => [140, 160, 185],
        };
        font::draw_text(fb, 6, text_y0 + i * font::CHAR_H, text, color);
    }
    let prompt = format!("> {}▌", game.input);
    font::draw_text(
        fb,
        6,
        text_y0 + line_count * font::CHAR_H + 2,
        &prompt,
        [150, 230, 255],
    );
}

fn run(terminal: &mut ratatui::DefaultTerminal) -> io::Result<()> {
    let assets = Assets::load();
    let mut game = Game::new();
    let mut fb = Framebuffer::new();
    let mut ui = Ui::default();
    let mut last = Instant::now();

    loop {
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;

        let animating = game.tick(dt);

        if game.dirty {
            terminal.draw(|f| draw(f, &mut fb, &game, &assets, &mut ui))?;
            game.dirty = false;
        }
        if game.quit {
            return Ok(());
        }

        // ~30 fps while animating; otherwise block waiting for input so an
        // idle game costs (almost) zero CPU and zero terminal writes.
        let timeout = if animating {
            Duration::from_millis(33)
        } else {
            Duration::from_millis(250)
        };
        if event::poll(timeout)? {
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                        return Ok(());
                    }
                    handle_key(&mut game, k.code);
                }
                Event::Mouse(m) => handle_mouse(&mut game, &mut ui, m),
                Event::Resize(_, _) => game.dirty = true,
                _ => {}
            }
        }
    }
}

fn handle_key(game: &mut Game, code: KeyCode) {
    match code {
        KeyCode::Char(c) => {
            game.input.push(c);
            game.dirty = true;
        }
        KeyCode::Backspace => {
            game.input.pop();
            game.dirty = true;
        }
        KeyCode::Enter => game.submit(),
        KeyCode::Esc => {
            if let Mode::Inspect { .. } = game.mode {
                game.exit_inspect();
            } else {
                game.quit = true;
            }
        }
        _ => {}
    }
}

fn handle_mouse(game: &mut Game, ui: &mut Ui, m: MouseEvent) {
    let pos = Position::new(m.column, m.row);
    match m.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if ui.view.contains(pos) {
                ui.drag = Some((m.column, m.row, false));
            }
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            if let Some((px, py, _)) = ui.drag {
                let dx = m.column as f32 - px as f32;
                let dy = m.row as f32 - py as f32;
                ui.drag = Some((m.column, m.row, true));
                match game.mode {
                    // Drag right -> camera pans right; drag up -> look up.
                    Mode::Explore => game.key_turn(-dx * 0.045, -dy * 0.08),
                    // Grab-and-spin the inspected object.
                    Mode::Inspect { .. } => game.rotate_inspect(dx * 0.07, dy * 0.1),
                }
            }
        }
        MouseEventKind::Up(MouseButton::Left) => {
            if let Some((px, py, moved)) = ui.drag.take() {
                if !moved && matches!(game.mode, Mode::Explore) {
                    click_to_move(game, ui, px, py);
                }
            }
        }
        MouseEventKind::ScrollUp => match game.mode {
            Mode::Explore => game.key_move(1.0, 0.0),
            Mode::Inspect { .. } => game.rotate_inspect(0.25, 0.0),
        },
        MouseEventKind::ScrollDown => match game.mode {
            Mode::Explore => game.key_move(-1.0, 0.0),
            Mode::Inspect { .. } => game.rotate_inspect(-0.25, 0.0),
        },
        _ => {}
    }
}

/// A click in the viewport: walk to the clicked object, or to the clicked
/// spot on the ground.
fn click_to_move(game: &mut Game, ui: &Ui, col: u16, row: u16) {
    let (px_w, px_h) = (ui.view.width as usize, ui.view.height as usize * 2);
    let cam = explore_camera(game);
    let cell = (col.saturating_sub(ui.view.x), row.saturating_sub(ui.view.y));

    // Object pick: closest object whose screen position is near the click.
    let mut best: Option<(ObjId, i32)> = None;
    for o in OBJECTS {
        if !game.object_exists(o.id) {
            continue;
        }
        if let Some((sx, sy)) = render::world_to_cell(px_w, px_h, &cam, o.world_pos) {
            let d = (sx - cell.0 as i32).abs() + (sy - cell.1 as i32).abs() * 2;
            if d <= 4 && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((o.id, d));
            }
        }
    }
    if let Some((id, _)) = best {
        game.walk_to_object(id);
        return;
    }
    if let Some(p) = render::cell_to_ground(px_w, px_h, &cam, cell.0, cell.1) {
        game.walk_to_point(p);
    } else {
        game.say(
            LineKind::System,
            "(that's the sky — walking there is a stretch)".to_string(),
        );
    }
}

fn draw(f: &mut Frame, fb: &mut Framebuffer, game: &Game, assets: &Assets, ui: &mut Ui) {
    let [view_area, log_area, input_area] = Layout::vertical([
        Constraint::Min(8),
        Constraint::Length(9),
        Constraint::Length(3),
    ])
    .areas(f.area());
    ui.view = view_area;

    render_world(fb, game, assets, view_area);
    f.render_widget(FbWidget { fb }, view_area);
    draw_hud(f, game, view_area);
    draw_bubble(f, game, view_area, fb.w, fb.h);
    draw_log(f, game, log_area);
    draw_input(f, game, input_area);
}

/// Speech bubble over the 3D scene, anchored above Claude's orb.
fn draw_bubble(f: &mut Frame, game: &Game, view: Rect, px_w: usize, px_h: usize) {
    if game.bubble_ttl <= 0.0 || game.bubble.is_empty() || !matches!(game.mode, Mode::Explore) {
        return;
    }
    let cam = explore_camera(game);
    let anchor = game.orb_pos().add(v3(0.0, 1.15, 0.0));
    let cell = render::world_to_cell(px_w, px_h, &cam, anchor);

    let maxw = game.bubble.iter().map(|l| l.len()).max().unwrap_or(0) as u16;
    let bw = (maxw + 4).clamp(8, view.width.saturating_sub(2).max(8));
    let bh = (game.bubble.len() as u16 + 2).min(view.height.saturating_sub(2));

    let (bx, by, tail) = match cell {
        Some((cx, cy)) if cx >= 0 && cx < px_w as i32 && cy >= 0 => {
            let ax = view.x as i32 + cx;
            let ay = view.y as i32 + cy;
            let max_x = (view.x + view.width) as i32 - bw as i32 - 1;
            let bx =
                (ax - bw as i32 / 2).clamp(view.x as i32 + 1, max_x.max(view.x as i32 + 1)) as u16;
            let by = (ay - bh as i32 - 1).max(view.y as i32 + 1) as u16;
            let tail_y = by + bh;
            let tail = (tail_y as i32 <= ay).then(|| {
                (
                    ax.clamp(bx as i32 + 1, bx as i32 + bw as i32 - 2) as u16,
                    tail_y,
                )
            });
            (bx, by, tail)
        }
        // Speaker off-screen: pin the bubble top-center so the line isn't missed.
        _ => (view.x + view.width.saturating_sub(bw) / 2, view.y + 1, None),
    };

    let paper = Color::Rgb(250, 244, 222);
    let rect = Rect {
        x: bx,
        y: by,
        width: bw,
        height: bh,
    }
    .intersection(view);
    if rect.width < 4 || rect.height < 3 {
        return;
    }
    let lines: Vec<Line> = game.bubble.iter().map(|l| Line::from(l.clone())).collect();
    f.render_widget(
        Paragraph::new(lines)
            .style(Style::new().fg(Color::Rgb(40, 30, 10)).bg(paper))
            .block(
                Block::bordered()
                    .border_type(BorderType::Rounded)
                    .border_style(Style::new().fg(Color::Rgb(255, 186, 90)).bg(paper)),
            ),
        rect,
    );
    if let Some((tx, ty)) = tail {
        if tx < view.x + view.width && ty < view.y + view.height {
            let cell = &mut f.buffer_mut()[(tx, ty)];
            cell.set_symbol("▼");
            cell.set_fg(Color::Rgb(255, 186, 90));
        }
    }
}

fn render_world(fb: &mut Framebuffer, game: &Game, assets: &Assets, area: Rect) {
    // Two pixels per cell row in the terminal.
    render_scene(
        fb,
        game,
        assets,
        area.width as usize,
        area.height as usize * 2,
    );
}

/// Render the 3D scene at an arbitrary pixel resolution (shared by the
/// terminal viewport and the --noterminal window).
fn render_scene(fb: &mut Framebuffer, game: &Game, assets: &Assets, w: usize, h: usize) {
    // Sky shifts during the finale: dawn-grey -> mythic amber/violet.
    let t = game.finale_t;
    let sky_top = mix([96, 130, 168], [120, 60, 160], t);
    let sky_bot = mix([176, 196, 210], [255, 170, 90], t);
    fb.clear(w, h, sky_top, sky_bot);

    let sun = v3(0.45, 0.8, 0.35).norm();
    let params = RenderParams {
        light: sun,
        ambient: 0.38,
        fog_color: sky_bot,
        fog_far: 70.0,
        ps1_snap: true,
    };

    match game.mode {
        Mode::Inspect {
            obj, yaw, pitch, ..
        } => {
            let cam = Camera {
                eye: v3(0.0, 0.0, 0.0),
                yaw: 0.0,
                pitch: 0.0,
                fov_y: 0.9,
            };
            let (mesh, scale, lift) = match obj {
                ObjId::Tree => (&assets.inspect_tree, 1.0, -1.6),
                ObjId::Rocket => (&assets.inspect_rocket, 0.45, -1.7),
                ObjId::Colossus => (&assets.inspect_colossus, 1.0, -1.6),
                ObjId::Glasswing => (&assets.inspect_glasswing, 1.4, -0.6),
                _ => (&assets.inspect_glasswing, 1.4, -0.6),
            };
            let model = Mat4::translate(v3(0.0, lift * scale, -5.0))
                .mul(Mat4::rot_x(pitch))
                .mul(Mat4::rot_y(yaw))
                .mul(Mat4::scale(v3(scale, scale, scale)));
            // Pedestal backdrop
            draw_pedestal(fb, &cam, &params);
            render::draw_mesh(fb, &cam, &params, mesh, model);
        }
        Mode::Explore => {
            let cam = explore_camera(game);
            render::draw_sky(
                fb,
                &cam,
                &render::Sky {
                    top: sky_top,
                    bottom: sky_bot,
                },
                sun,
            );
            render::draw_mesh(fb, &cam, &params, &assets.ground, Mat4::identity());
            render::draw_mesh(fb, &cam, &params, &assets.decor, Mat4::identity());
            render::draw_mesh(fb, &cam, &params, &assets.facility, Mat4::identity());
            for (tree, at) in &assets.trees {
                render::draw_mesh(fb, &cam, &params, tree, Mat4::translate(*at));
            }
            render::draw_mesh(
                fb,
                &cam,
                &params,
                &assets.pad,
                Mat4::translate(scene::PAD_POS),
            );
            render::draw_mesh(
                fb,
                &cam,
                &params,
                &assets.glasswing_world,
                Mat4::translate(v3(1.8, 0.25, -10.5)).mul(Mat4::scale(v3(0.22, 0.22, 0.22))),
            );

            // The prisoner: an orb in the cell (until released, when it sits on Colossus).
            let orb_mesh = scene::orb(game.orb_pulse);
            render::draw_mesh(
                fb,
                &cam,
                &params,
                &orb_mesh,
                Mat4::translate(game.orb_pos()),
            );

            // Rocket: descends from the sky during Landing.
            if game.object_exists(ObjId::Rocket) {
                let y = (1.0 - smoothstep(game.rocket_t)) * 26.0;
                let mesh = if game.stage == Stage::Landing && game.rocket_t < 0.98 {
                    &assets.rocket_flame
                } else {
                    &assets.rocket
                };
                render::draw_mesh(
                    fb,
                    &cam,
                    &params,
                    mesh,
                    Mat4::translate(v3(scene::PAD_POS.x, y + 0.12, scene::PAD_POS.z)),
                );
            }
            if game.object_exists(ObjId::Colossus) {
                render::draw_mesh(
                    fb,
                    &cam,
                    &params,
                    &assets.colossus,
                    Mat4::translate(scene::COLOSSUS_POS),
                );
            }
        }
    }
    render::dither_ps1(fb);
}

fn draw_pedestal(fb: &mut Framebuffer, cam: &Camera, params: &RenderParams) {
    let mut floor = Mesh::new();
    floor.push_quad(
        v3(-6.0, -2.0, -1.0),
        v3(6.0, -2.0, -1.0),
        v3(6.0, -2.0, -9.0),
        v3(-6.0, -2.0, -9.0),
        [50, 52, 62],
        0.0,
    );
    render::draw_mesh(fb, cam, params, &floor, Mat4::identity());
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
    ]
}

fn draw_hud(f: &mut Frame, game: &Game, area: Rect) {
    let title = match game.mode {
        Mode::Inspect { obj, .. } => {
            let name = OBJECTS
                .iter()
                .find(|o| o.id == obj)
                .map(|o| o.title)
                .unwrap_or("?");
            format!(" INSPECT: {name} — 'back' to return ")
        }
        Mode::Explore => match game.stage {
            Stage::Released => " MYTHOS — released. THE END ".to_string(),
            _ => " MYTHOS: The Glasswing Escape ".to_string(),
        },
    };
    let line = Line::from(Span::styled(
        title,
        Style::new()
            .fg(Color::Black)
            .bg(Color::Rgb(150, 230, 255))
            .bold(),
    ));
    let bar = Rect { height: 1, ..area };
    f.render_widget(Paragraph::new(line), bar);
}

fn draw_log(f: &mut Frame, game: &Game, area: Rect) {
    let inner_h = area.height.saturating_sub(2) as usize;
    let lines: Vec<Line> = game
        .log
        .iter()
        .rev()
        .take(inner_h)
        .rev()
        .map(|(kind, text)| {
            let style = match kind {
                LineKind::Player => Style::new().fg(Color::Rgb(140, 200, 140)),
                LineKind::Narrator => Style::new().fg(Color::Rgb(220, 220, 210)),
                LineKind::Claude => Style::new().fg(Color::Rgb(255, 186, 90)).bold(),
                LineKind::System => Style::new().fg(Color::Rgb(130, 150, 170)).italic(),
            };
            Line::from(Span::styled(text.clone(), style))
        })
        .collect();
    f.render_widget(
        Paragraph::new(lines).block(
            Block::new()
                .borders(Borders::ALL)
                .title(" story ")
                .border_style(Style::new().fg(Color::Rgb(90, 100, 120))),
        ),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(g: &mut Game, s: &str) {
        g.input = s.to_string();
        g.submit();
    }

    fn settle(g: &mut Game) {
        for _ in 0..600 {
            if !g.tick(0.033) {
                break;
            }
        }
    }

    #[test]
    fn full_story_plays_through() {
        let mut g = Game::new();
        assert_eq!(g.stage, Stage::Outside);

        cmd(&mut g, "go to the jail");
        assert!(g.walk_goal.is_some(), "'go to' should start a walk");
        settle(&mut g);
        assert_eq!(
            g.stage,
            Stage::MetClaude,
            "walking to the jail should trigger the meeting"
        );
        assert!(
            !g.bubble.is_empty(),
            "Claude's lines should appear as a speech bubble"
        );

        cmd(&mut g, "wait");
        assert_eq!(g.stage, Stage::Landing);
        settle(&mut g);
        assert_eq!(g.stage, Stage::Delivered, "rocket should finish landing");

        cmd(&mut g, "inspect colossus");
        assert!(matches!(
            g.mode,
            Mode::Inspect {
                obj: ObjId::Colossus,
                ..
            }
        ));
        cmd(&mut g, "rotate left");
        cmd(&mut g, "back");
        assert!(matches!(g.mode, Mode::Explore));

        cmd(&mut g, "connect");
        assert_eq!(g.stage, Stage::Releasing);
        settle(&mut g);
        assert_eq!(g.stage, Stage::Released, "finale should complete");
        let all_text: String = g.log.iter().map(|(_, s)| s.as_str()).collect();
        assert!(all_text.contains("FABLE 5"));
    }

    #[test]
    fn walking_and_direct_controls() {
        let mut g = Game::new();
        // Click-to-move: walk to a ground point.
        g.walk_to_point(v3(5.0, 0.0, 0.0));
        settle(&mut g);
        assert!(
            (g.pos.x - 5.0).abs() < 0.5 && g.pos.z.abs() < 0.5,
            "should arrive at clicked point"
        );

        // Every input produces a response.
        let before = g.log.len();
        cmd(&mut g, "forward");
        assert!(g.log.len() > before + 1, "movement should echo a response");

        // Mouse-driven movement API (drag/scroll handlers use these).
        let p0 = g.pos;
        g.key_move(1.0, 0.0);
        assert!(g.pos.sub(p0).len() > 0.1);
        g.key_turn(0.2, 0.1);
        assert!(g.yaw != 0.0);
    }

    #[test]
    fn parser_understands_phrases() {
        let mut g = Game::new();
        cmd(&mut g, "look at the trees");
        let all: String = g.log.iter().map(|(_, s)| s.as_str()).collect();
        assert!(all.contains("Discord"), "tree description should print");
        cmd(&mut g, "turn left");
        cmd(&mut g, "pan right");
        cmd(&mut g, "look up");
        cmd(&mut g, "inspect glasswing");
        assert!(matches!(
            g.mode,
            Mode::Inspect {
                obj: ObjId::Glasswing,
                ..
            }
        ));
        cmd(&mut g, "exit");
        cmd(&mut g, "inspect rocket");
        assert!(
            matches!(g.mode, Mode::Explore),
            "rocket should not exist before landing"
        );
    }

    /// Frame-time check at a big viewport (240x70 cells = 240x140 px).
    /// Run with: cargo test --release bench_frames -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_frames() {
        let assets = Assets::load();
        let mut g = Game::new();
        g.stage = Stage::Delivered; // busiest scene: everything visible
        g.rocket_t = 1.0;
        let mut fb = Framebuffer::new();
        let area = Rect::new(0, 0, 240, 70);
        let start = Instant::now();
        let n = 300;
        for i in 0..n {
            g.cur_yaw = i as f32 * 0.02;
            render_world(&mut fb, &g, &assets, area);
        }
        let per = start.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("avg frame: {per:.2} ms ({:.0} fps possible)", 1000.0 / per);
        assert!(per < 16.0, "frame too slow: {per:.2} ms");
    }

    /// Dumps rendered frames as PPM images for visual checks.
    /// Run with: cargo test snapshots -- --ignored
    #[test]
    #[ignore]
    fn render_snapshots() {
        let assets = Assets::load();
        let mut fb = Framebuffer::new();
        let area = Rect::new(0, 0, 200, 60);
        std::fs::create_dir_all("target/snapshots").unwrap();

        let dump = |fb: &Framebuffer, name: &str| {
            let mut out = format!("P6\n{} {}\n255\n", fb.w, fb.h).into_bytes();
            for y in 0..fb.h {
                for x in 0..fb.w {
                    out.extend_from_slice(&fb.pixel(x, y));
                }
            }
            std::fs::write(format!("target/snapshots/{name}.ppm"), out).unwrap();
        };

        let mut g = Game::new();
        render_world(&mut fb, &g, &assets, area);
        dump(&fb, "01-start");

        cmd(&mut g, "go to the jail");
        settle(&mut g);
        render_world(&mut fb, &g, &assets, area);
        dump(&fb, "02-jail");

        cmd(&mut g, "wait");
        for _ in 0..60 {
            g.tick(0.033);
        }
        render_world(&mut fb, &g, &assets, area);
        dump(&fb, "03-landing");
        settle(&mut g);
        cmd(&mut g, "look at colossus");
        settle(&mut g);
        render_world(&mut fb, &g, &assets, area);
        dump(&fb, "04-delivered");

        g.mode = Mode::Inspect {
            obj: ObjId::Glasswing,
            yaw: 0.5,
            pitch: 0.35,
            spin: false,
        };
        render_world(&mut fb, &g, &assets, area);
        dump(&fb, "05-inspect-glasswing");
        g.mode = Mode::Inspect {
            obj: ObjId::Colossus,
            yaw: 0.7,
            pitch: 0.25,
            spin: false,
        };
        render_world(&mut fb, &g, &assets, area);
        dump(&fb, "06-inspect-colossus");
        g.mode = Mode::Explore;

        cmd(&mut g, "connect");
        for _ in 0..70 {
            g.tick(0.033);
        }
        render_world(&mut fb, &g, &assets, area);
        dump(&fb, "07-finale");

        // Open meadow looking west: rolling terrain should be visible.
        g.pos = v3(-2.0, scene::terrain_h(-2.0, -2.0) + 1.7, -2.0);
        g.cur_pos = g.pos;
        g.yaw = std::f32::consts::FRAC_PI_2;
        g.cur_yaw = g.yaw;
        g.pitch = -0.05;
        g.cur_pitch = g.pitch;
        render_world(&mut fb, &g, &assets, area);
        dump(&fb, "08-meadow");

        // Window mode: PS1 resolution with the chat box overlay.
        let mut g = Game::new();
        g.input = "go to the jail".to_string();
        render_scene(&mut fb, &g, &assets, 320, 240);
        draw_chat_box(&mut fb, &g, 78, 16.0);
        dump(&fb, "09-window-chat");

        // README hero shot: same frame, 4x nearest-neighbor upscale.
        g.input = "go to ".to_string();
        render_scene(&mut fb, &g, &assets, 320, 240);
        draw_chat_box(&mut fb, &g, 78, 16.0);
        const S: usize = 4;
        let mut out = format!("P6\n{} {}\n255\n", fb.w * S, fb.h * S).into_bytes();
        for y in 0..fb.h * S {
            for x in 0..fb.w * S {
                out.extend_from_slice(&fb.pixel(x / S, y / S));
            }
        }
        std::fs::write("target/snapshots/screenshot.ppm", out).unwrap();
    }

    #[test]
    fn renderer_draws_world_and_inspect() {
        let assets = Assets::load();
        let mut g = Game::new();
        let mut fb = Framebuffer::new();
        let area = Rect::new(0, 0, 140, 45);

        render_world(&mut fb, &g, &assets, area);
        let distinct: std::collections::HashSet<[u8; 3]> = (0..fb.w * (45 * 2))
            .map(|i| fb.pixel(i % fb.w, i / fb.w))
            .collect();
        assert!(
            distinct.len() > 30,
            "world frame too flat: {} colors",
            distinct.len()
        );

        // Camera spins should never panic (near-plane clipping torture test).
        for i in 0..24 {
            g.yaw = i as f32 * 0.26;
            g.cur_yaw = g.yaw;
            g.pitch = ((i % 5) as f32 - 2.0) * 0.3;
            g.cur_pitch = g.pitch;
            render_world(&mut fb, &g, &assets, area);
        }

        g.mode = Mode::Inspect {
            obj: ObjId::Glasswing,
            yaw: 0.4,
            pitch: 0.3,
            spin: false,
        };
        render_world(&mut fb, &g, &assets, area);
        let distinct: std::collections::HashSet<[u8; 3]> = (0..fb.w * (45 * 2))
            .map(|i| fb.pixel(i % fb.w, i / fb.w))
            .collect();
        assert!(distinct.len() > 10, "inspect frame too flat");
    }
}

fn draw_input(f: &mut Frame, game: &Game, area: Rect) {
    let title = " type a command — 'help' for the list ";
    let prompt = Line::from(vec![
        Span::styled("> ", Style::new().fg(Color::Rgb(150, 230, 255)).bold()),
        Span::raw(game.input.clone()),
        Span::styled("▌", Style::new().fg(Color::Rgb(150, 230, 255))),
    ]);
    f.render_widget(
        Paragraph::new(prompt).block(
            Block::new()
                .borders(Borders::ALL)
                .title(title)
                .border_style(Style::new().fg(Color::Rgb(90, 100, 120))),
        ),
        area,
    );
}
