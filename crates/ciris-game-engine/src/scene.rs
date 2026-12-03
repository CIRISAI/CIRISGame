//! Pure-Rust `holon-draw` 3D scene builder and pure `Frame::pick` integration.
//!
//! Visual craft grounded in 3D abstract-strategy readability best practices and
//! CIRIS's luminous atmospheric aesthetic:
//! - **Depth-graded empty lattice**: delicate translucent nodes (`0.088`) and
//!   softly curved prayer-ball plasma arcs (`Kind::Arc`) that fade with camera
//!   distance so front layers read crisply and negative space breathes.
//! - **Multi-axis hover reticle + ghost bond preview**: hovering a legal empty
//!   cell projects delicate X/Y/Z coordinate guides to the lattice boundary,
//!   rushes plasma inward (`VARIANT_FLOW`), previews bonds that would form, and
//!   foreshadows atari (6) or collapse (7) before you click.
//! - **Layered glass marbles**: emissive inner nucleus + rich tinted body +
//!   specular glass rim shell + mandatory Ink collar on Kaolin (`#E8E6DC`).
//! - **Faceted double-pyramid cardinal signets** with a delicate orbital ring
//!   around the active steward (no flat solid-circle halos).
//! - **Layer-slice perimeter frame**: when layers are peeled, faint horizontal
//!   tier rails delineate each lifted plane.

use std::collections::BTreeSet;

use ciris_game_engine_core::{CellState, Coord, Steward, ATARI_SIZE, COLLAPSE_THRESHOLD};
use holon_draw::{Bind, Camera, Frame, Instance, Kind, Ring, Scene, Tile, PARAMS_NEUTRAL};

use crate::ai::placed_mesh_size;
use crate::palette::{
    with_alpha, ATARI_RING, BOROSILICATE, INK, PERMA_DEAD_CORE, PERMA_DEAD_MIST, STEWARD_CORE_GLOW,
    STEWARD_RGBA, TEMP_DEAD_CORE, TEMP_DEAD_MIST,
};
use crate::state::{cell_world_pos, smoothstep, AppScreen, GameApp, PlayerKind};

/// Tag base for pickable lattice cells (`tag = CELL_TAG_BASE + idx`).
pub const CELL_TAG_BASE: u32 = 100;

/// Material & effect variant bits matching `web/holon/draw.js`.
const VARIANT_FLOW: u8 = 0x01;
const VARIANT_ORIENT: u8 = 0x08;
const VARIANT_MATTE: u8 = 0x10;
const VARIANT_METAL: u8 = 0x20;
const VARIANT_GLOW: u8 = 0x30;
const VARIANT_PRISM_PYRAMID: u8 = 0x05;

/// Batch rendering flags passed across the wasm ABI to `web/main.js`.
pub const FLAG_SCREEN: u32 = 1 << 0;
pub const FLAG_ADDITIVE: u32 = 1 << 1;
pub const FLAG_NO_SHADOW: u32 = 1 << 2;

/// One packed batch ready for `drawer.draw(...)`.
#[derive(Clone, Debug)]
pub struct ExportBatch {
    pub kind: u8,
    pub flags: u32,
    pub offset: [f32; 3],
    pub bytes: Vec<u8>,
}

/// Complete built frame: packed GPU batches, camera matrices, and `holon_draw::Frame`
/// retained for pure `pick(x, y)` queries.
pub struct BuiltFrame {
    pub frame: Frame,
    pub camera: Camera,
    pub vp: [f32; 16],
    pub eye: [f32; 4],
    pub batches: Vec<ExportBatch>,
}

impl BuiltFrame {
    /// Pure `holon-draw` pick at physical pixel coordinates `(px, py)` (top-left origin).
    pub fn pick_cell(&self, px: f64, py: f64) -> Option<usize> {
        let tag = self.frame.pick(px, py)?;
        if tag >= CELL_TAG_BASE {
            Some((tag - CELL_TAG_BASE) as usize)
        } else {
            None
        }
    }
}

/// Build the `holon_draw::Camera` and its column-major `vp` + `eye` for `app`.
pub fn build_camera(app: &GameApp) -> (Camera, [f32; 16], [f32; 4]) {
    let c = &app.camera;
    let cam = Camera::orbit(
        c.focus,
        c.yaw,
        c.pitch,
        c.dist,
        c.fov_y,
        app.width * app.dpr,
        app.height * app.dpr,
    );
    let vp = cam.relative();
    let (cp, sp, cy, sy) = (c.pitch.cos(), c.pitch.sin(), c.yaw.cos(), c.yaw.sin());
    let eye = [
        (c.dist * cp * cy) as f32,
        (c.dist * cp * sy) as f32,
        (c.dist * sp) as f32,
        1.0,
    ];
    (cam, vp, eye)
}

/// Build the full 3D CIRISGame scene for the current frame.
pub fn build_frame(app: &GameApp) -> BuiltFrame {
    let (camera, vp, eye) = build_camera(app);
    let eye3 = [eye[0], eye[1], eye[2]];
    let n = app.gs.board.n;
    let total = app.gs.board.len();
    let t = app.elapsed;
    let cur_steward = app.gs.current_steward();
    let cur_slot = cur_steward.slot() as usize;
    let active_rgba = STEWARD_RGBA[cur_slot];
    let active_glow = STEWARD_CORE_GLOW[cur_slot];
    let reduced = app.view.reduced_motion;
    let dark = app.view.dark_theme;

    // Precompute all 125 cell world positions and normalized camera-depth factor
    // (1.0 = closest to camera, 0.35 = farthest) for atmospheric perspective.
    let mut positions = Vec::with_capacity(total);
    let mut depth_fade = Vec::with_capacity(total);
    let d_near = (app.camera.dist as f32 - 3.6).max(1.0);
    let d_far = app.camera.dist as f32 + 3.6;
    for idx in 0..total {
        let coord = app.gs.board.coord(idx);
        let p = cell_world_pos(coord, n, &app.topo);
        let d = dist3(p, eye3);
        let f = 1.0 - ((d - d_near) / (d_far - d_near)).clamp(0.0, 1.0);
        positions.push(p);
        depth_fade.push(0.32 + 0.68 * f);
    }

    // Precompute atari meshes (|M| == 6).
    let mut in_atari = vec![false; total];
    for steward in Steward::ALL {
        for mesh in app.gs.atari_meshes(steward) {
            if mesh.len() == ATARI_SIZE {
                for idx in mesh {
                    in_atari[idx] = true;
                }
            }
        }
    }

    let is_human_rebuild = app.screen == AppScreen::Playing
        && app.roster.slots[cur_slot].kind == PlayerKind::Human
        && app.gs.is_rebuild_turn();
    let rebuild_crater: BTreeSet<usize> = if is_human_rebuild {
        app.gs
            .pending_footprint()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|c| app.gs.board.index(c))
            .collect()
    } else {
        BTreeSet::new()
    };
    let rebuild_perma: BTreeSet<usize> = if is_human_rebuild {
        app.rebuild_selected
            .iter()
            .filter_map(|&c| app.gs.board.index(c))
            .collect()
    } else {
        BTreeSet::new()
    };

    let mut opaque_marks: Vec<Instance> = Vec::with_capacity(total * 3);
    let mut glass_marks: Vec<Instance> = Vec::with_capacity(total * 2);
    let mut glow_marks: Vec<Instance> = Vec::with_capacity(total * 5);

    // 1. Atmospheric starfield + delicate celestial meridian rings (dark) or light motes (light).
    push_atmosphere(&mut glow_marks, t, reduced, dark);

    // 2. Four cardinal Steward Signets — faceted double-pyramid jewels + orbital ring on active.
    push_signets(&mut opaque_marks, &mut glow_marks, cur_slot, t, reduced);

    // 3. Layer-slice perimeter rails when the slicer is open (helps parse vertical tiers).
    if app.topo.slicer_anim > 0.02 {
        push_slice_frames(&mut glow_marks, n, &app.topo, dark);
    }

    // 4. Multi-axis hover reticle ("Crosshair Drop") + ghost bond & mesh-size preview.
    let hovered = app.hovered_cell;
    let hovered_empty = hovered.filter(|&i| app.gs.board.get(i) == CellState::Empty);
    if let Some(h_idx) = hovered_empty {
        if app.screen == AppScreen::Playing {
            push_hover_reticle(
                &mut glow_marks,
                app,
                h_idx,
                &positions,
                cur_steward,
                active_glow,
                t,
                reduced,
            );
        }
    }

    // 5. Lattice bonds: glowing gas tubes between live same-steward marbles, and
    //    depth-graded curved prayer-ball plasma filaments between empty cells.
    let strand_rgb = if dark {
        [138, 178, 214]
    } else {
        [82, 108, 134]
    };
    let base_strand_alpha: f32 = if dark { 42.0 } else { 52.0 };

    for idx in 0..total {
        let a_state = app.gs.board.get(idx);
        let pa = positions[idx];
        for nb in app.gs.board.neighbors(idx) {
            if nb <= idx {
                continue;
            }
            let b_state = app.gs.board.get(nb);
            let pb = positions[nb];

            // Live same-steward bond: luminous dual-layer gas tube!
            if let (CellState::Live(sa), CellState::Live(sb)) = (a_state, b_state) {
                if sa == sb {
                    let s = sa.slot() as usize;
                    let birth = app.cell_birth_t[idx].max(app.cell_birth_t[nb]);
                    let grow = if reduced {
                        1.0
                    } else {
                        smoothstep(((t - birth) / 0.34).clamp(0.0, 1.0)).max(0.08)
                    };
                    let end = lerp3(pa, pb, grow);
                    let r = 0.082 * app.topo.tube_width;

                    // Bright glowing core rod.
                    opaque_marks.push(mark(
                        Kind::Rod,
                        pa,
                        [r, 0.0, 0.0],
                        end,
                        0.0,
                        with_alpha(STEWARD_CORE_GLOW[s], 245),
                        0,
                        VARIANT_GLOW,
                    ));
                    // Tinted specular glass jacket.
                    glass_marks.push(mark(
                        Kind::Rod,
                        pa,
                        [r * 1.55, 0.0, 0.0],
                        end,
                        0.0,
                        with_alpha(STEWARD_RGBA[s], 96),
                        0,
                        VARIANT_METAL,
                    ));
                    continue;
                }
            }

            // Hover inward-rushing plasma flow along strands touching hovered cell.
            let touches_hover = hovered_empty == Some(idx) || hovered_empty == Some(nb);
            if touches_hover && (a_state == CellState::Empty || b_state == CellState::Empty) {
                let (from, to) = if hovered_empty == Some(idx) {
                    (pb, pa)
                } else {
                    (pa, pb)
                };
                glow_marks.push(mark(
                    Kind::Line,
                    from,
                    [0.036, 0.0, 0.0],
                    to,
                    0.0,
                    with_alpha(active_glow, 220),
                    0,
                    VARIANT_FLOW,
                ));
            } else if a_state == CellState::Empty && b_state == CellState::Empty {
                // Depth-graded subtle curved prayer-ball plasma arc.
                let df = 0.5 * (depth_fade[idx] + depth_fade[nb]);
                let wave = if reduced {
                    1.0
                } else {
                    0.85 + 0.15 * (t * 1.1 + (idx as f32) * 0.41).sin()
                };
                let alpha = (base_strand_alpha * df * wave).clamp(8.0, 95.0) as u8;
                // Subtle organic lift so the empty lattice reads as a woven prayer ball.
                let lift = 0.055 * (1.0 - app.topo.slicer_anim.min(1.0) * 0.6);
                glow_marks.push(mark(
                    Kind::Arc,
                    pa,
                    [0.015, lift, 0.0],
                    pb,
                    0.0,
                    [strand_rgb[0], strand_rgb[1], strand_rgb[2], alpha],
                    0,
                    0,
                ));
            }
        }
    }

    // 6. Per-cell marks (delicate empty orbs, layered glass marbles, craters, perma-dead).
    let breath_atari = if reduced {
        1.0
    } else {
        1.0 + 0.13 * (t * std::f32::consts::TAU * 0.6).sin()
    };

    for idx in 0..total {
        let p = positions[idx];
        let df = depth_fade[idx];
        let tag = CELL_TAG_BASE + idx as u32;
        let is_hovered = hovered == Some(idx);
        let ms = app.topo.marble_size;

        match app.gs.board.get(idx) {
            CellState::Empty => {
                // Delicate depth-faded empty node so negative space breathes and live marbles pop.
                let r = if is_hovered { 0.22 * ms } else { 0.092 * ms };
                let base_a = if dark { 86.0 } else { 78.0 };
                let orb_rgba = if is_hovered {
                    with_alpha(active_rgba, 220)
                } else if dark {
                    with_alpha(BOROSILICATE, (base_a * df) as u8)
                } else {
                    with_alpha(INK, (base_a * df) as u8)
                };
                glass_marks.push(mark(
                    Kind::Sphere,
                    p,
                    [r, 0.0, 0.0],
                    [0.0; 3],
                    0.0,
                    orb_rgba,
                    tag,
                    VARIANT_METAL,
                ));

                if is_hovered {
                    opaque_marks.push(mark(
                        Kind::Sphere,
                        p,
                        [0.135 * ms, 0.0, 0.0],
                        [0.0; 3],
                        0.0,
                        active_glow,
                        0,
                        VARIANT_GLOW,
                    ));
                }
            }
            CellState::Live(steward) => {
                let s = steward.slot() as usize;
                let birth = if reduced {
                    1.0
                } else {
                    smoothstep(((t - app.cell_birth_t[idx]) / 0.28).clamp(0.0, 1.0)).max(0.15)
                };
                let atari_mul = if in_atari[idx] { breath_atari } else { 1.0 };

                // Layer A: bright inner emissive nucleus.
                opaque_marks.push(mark(
                    Kind::Sphere,
                    p,
                    [0.215 * ms * birth * atari_mul, 0.0, 0.0],
                    [0.0; 3],
                    0.0,
                    STEWARD_CORE_GLOW[s],
                    0,
                    VARIANT_GLOW,
                ));

                // Layer B: lit pigment body (gives 3D shading + specular depth).
                opaque_marks.push(mark(
                    Kind::Sphere,
                    p,
                    [0.285 * ms * birth * atari_mul, 0.0, 0.0],
                    [0.0; 3],
                    0.0,
                    with_alpha(STEWARD_RGBA[s], 210),
                    0,
                    0,
                ));

                // Mandatory Ink collar for Kaolin (slot 3) so #E8E6DC always reads crisply.
                if s == 3 {
                    push_ring(
                        &mut opaque_marks,
                        p,
                        0.32 * ms * birth * atari_mul,
                        0.026,
                        with_alpha(INK, 235),
                        10,
                    );
                }

                // Layer C: thick clear specular glass outer marble shell.
                let shell_alpha: u8 = if s == 3 { 112 } else { 96 };
                glass_marks.push(mark(
                    Kind::Sphere,
                    p,
                    [0.385 * ms * birth, 0.0, 0.0],
                    [0.0; 3],
                    0.0,
                    with_alpha(STEWARD_RGBA[s], shell_alpha),
                    tag,
                    VARIANT_METAL,
                ));

                // Atari (|M| == 6) foreshadowing Verdigris orbital ring (clean, never a flat disc!).
                if in_atari[idx] {
                    push_ring(
                        &mut glow_marks,
                        p,
                        0.46 * ms * breath_atari,
                        0.032,
                        ATARI_RING,
                        12,
                    );
                }
            }
            CellState::TempDead(steward) => {
                let s = steward.slot() as usize;
                let pulse = if reduced {
                    1.0
                } else {
                    0.92 + 0.08 * (t * 3.2 + (idx as f32) * 0.5).sin()
                };

                if rebuild_crater.contains(&idx) {
                    let marked_perma = rebuild_perma.contains(&idx);
                    let r = if is_hovered { 0.34 * ms } else { 0.29 * ms };
                    let core_col = if marked_perma {
                        PERMA_DEAD_CORE
                    } else {
                        STEWARD_CORE_GLOW[s]
                    };
                    opaque_marks.push(mark(
                        Kind::Sphere,
                        p,
                        [r * pulse, 0.0, 0.0],
                        [0.0; 3],
                        0.0,
                        core_col,
                        tag,
                        if marked_perma {
                            VARIANT_MATTE
                        } else {
                            VARIANT_GLOW
                        },
                    ));
                    push_ring(
                        &mut glow_marks,
                        p,
                        (r + 0.10) * pulse,
                        0.028,
                        if marked_perma {
                            with_alpha(PERMA_DEAD_MIST, 210)
                        } else {
                            with_alpha(STEWARD_CORE_GLOW[s], 210)
                        },
                        10,
                    );
                } else {
                    opaque_marks.push(mark(
                        Kind::Sphere,
                        p,
                        [0.29 * ms * pulse, 0.0, 0.0],
                        [0.0; 3],
                        0.0,
                        TEMP_DEAD_CORE,
                        tag,
                        VARIANT_MATTE,
                    ));
                    push_ring(
                        &mut glow_marks,
                        p,
                        0.39 * ms * pulse,
                        0.028,
                        with_alpha(TEMP_DEAD_MIST, 175),
                        10,
                    );
                }
            }
            CellState::PermaDead => {
                opaque_marks.push(mark(
                    Kind::Sphere,
                    p,
                    [0.23 * ms, 0.0, 0.0],
                    [0.0; 3],
                    0.0,
                    PERMA_DEAD_CORE,
                    tag,
                    VARIANT_MATTE,
                ));
                glass_marks.push(mark(
                    Kind::Sphere,
                    p,
                    [0.33 * ms, 0.0, 0.0],
                    [0.0; 3],
                    0.0,
                    with_alpha(PERMA_DEAD_MIST, 105),
                    0,
                    VARIANT_METAL,
                ));
            }
        }
    }

    let version = app.gs.turn as u64;
    let scene = Scene {
        tiles: vec![
            Tile {
                id: 1,
                origin: [0.0, 0.0, 0.0],
                version,
                layer: 0,
                screen: false,
                marks: opaque_marks,
                params: PARAMS_NEUTRAL,
            },
            Tile {
                id: 2,
                origin: [0.0, 0.0, 0.0],
                version,
                layer: 1,
                screen: false,
                marks: glass_marks,
                params: PARAMS_NEUTRAL,
            },
            Tile {
                id: 3,
                origin: [0.0, 0.0, 0.0],
                version,
                layer: 2,
                screen: false,
                marks: glow_marks,
                params: PARAMS_NEUTRAL,
            },
        ],
        modal: None,
    };

    let alloc = Ring;
    let frame = scene
        .frame(&camera, version, &alloc, 10_000_000)
        .expect("CIRISGame scene must never emit non-finite or invalid marks");

    let mut batches = Vec::with_capacity(frame.batches.len());
    for b in &frame.batches {
        if b.count == 0 {
            continue;
        }
        let mut flags = 0u32;
        if b.screen {
            flags |= FLAG_SCREEN;
        }
        if b.tile == 2 {
            flags |= FLAG_NO_SHADOW;
        }
        if b.tile == 3 {
            flags |= FLAG_ADDITIVE | FLAG_NO_SHADOW;
        }
        batches.push(ExportBatch {
            kind: b.kind as u8,
            flags,
            offset: b.offset,
            bytes: b.bytes.clone(),
        });
    }

    BuiltFrame {
        frame,
        camera,
        vp,
        eye,
        batches,
    }
}

/// Multi-axis hover reticle ("Crosshair Drop") + ghost bond & atari/collapse preview.
#[allow(clippy::too_many_arguments)]
fn push_hover_reticle(
    glow: &mut Vec<Instance>,
    app: &GameApp,
    h_idx: usize,
    positions: &[[f32; 3]],
    steward: Steward,
    active_glow: [u8; 4],
    t: f32,
    reduced: bool,
) {
    let n = app.gs.board.n;
    let c = app.gs.board.coord(h_idx);
    let p = positions[h_idx];

    // Project delicate coordinate axes through (i, j, k) to the lattice boundary.
    let x0 = cell_world_pos(Coord::new(0, c.j, c.k), n, &app.topo);
    let x1 = cell_world_pos(Coord::new(n - 1, c.j, c.k), n, &app.topo);
    let y0 = cell_world_pos(Coord::new(c.i, 0, c.k), n, &app.topo);
    let y1 = cell_world_pos(Coord::new(c.i, n - 1, c.k), n, &app.topo);
    let z0 = cell_world_pos(Coord::new(c.i, c.j, 0), n, &app.topo);
    let z1 = cell_world_pos(Coord::new(c.i, c.j, n - 1), n, &app.topo);

    let guide_col = with_alpha(active_glow, 72);
    for (a, b) in [(x0, x1), (y0, y1), (z0, z1)] {
        glow.push(mark(
            Kind::Line,
            a,
            [0.014, 0.0, 0.0],
            b,
            0.0,
            guide_col,
            0,
            0,
        ));
    }

    // Ghost bond preview: highlight every same-steward neighbor that would bond.
    for nb in app.gs.board.neighbors(h_idx) {
        if app.gs.board.get(nb) == CellState::Live(steward) {
            glow.push(mark(
                Kind::Line,
                p,
                [0.062, 0.0, 0.0],
                positions[nb],
                0.0,
                with_alpha(active_glow, 225),
                0,
                VARIANT_FLOW,
            ));
        }
    }

    // Tactical foresight ring: warn softly if placing here hits 6 (atari) or 7 (collapse).
    let resulting_size = placed_mesh_size(&app.gs.board, steward, h_idx);
    let pulse = if reduced {
        1.0
    } else {
        1.0 + 0.10 * (t * 4.0).sin()
    };
    let ring_col = if resulting_size >= COLLAPSE_THRESHOLD {
        [242, 118, 92, 235] // warm coral warning for collapse
    } else if resulting_size == ATARI_SIZE {
        ATARI_RING // Verdigris warning for atari
    } else {
        with_alpha(active_glow, 185)
    };
    push_ring(glow, p, 0.34 * pulse, 0.026, ring_col, 12);
}

/// Delicate horizontal perimeter rails when the layer slicer peels tiers apart.
fn push_slice_frames(
    glow: &mut Vec<Instance>,
    n: u8,
    topo: &crate::state::TopologyState,
    dark: bool,
) {
    let col = if dark {
        [142, 182, 222, 58]
    } else {
        [68, 96, 128, 72]
    };
    for k in 0..n {
        let c00 = cell_world_pos(Coord::new(0, 0, k), n, topo);
        let c10 = cell_world_pos(Coord::new(n - 1, 0, k), n, topo);
        let c11 = cell_world_pos(Coord::new(n - 1, n - 1, k), n, topo);
        let c01 = cell_world_pos(Coord::new(0, n - 1, k), n, topo);
        for (a, b) in [(c00, c10), (c10, c11), (c11, c01), (c01, c00)] {
            glow.push(mark(Kind::Line, a, [0.016, 0.0, 0.0], b, 0.0, col, 0, 0));
        }
    }
}

/// Atmospheric starfield + delicate celestial horizon ring.
fn push_atmosphere(out: &mut Vec<Instance>, t: f32, reduced: bool, dark: bool) {
    if !dark {
        // Subtle luminous cerulean ring on the ground plane for light-mode depth framing.
        push_ring(out, [0.0, 0.0, -3.2], 5.8, 0.02, [106, 155, 204, 48], 24);
        return;
    }

    let mut seed: u32 = 0x51A7_F1E1;
    let mut next_f = || -> f32 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f32) / (u32::MAX as f32)
    };

    for i in 0..160 {
        let u = next_f() * 2.0 - 1.0;
        let theta = next_f() * std::f32::consts::TAU;
        let r = 16.5 + next_f() * 12.0;
        let s = (1.0 - u * u).max(0.0).sqrt();
        let pos = [r * s * theta.cos(), r * s * theta.sin(), r * u];
        let twinkle = if reduced {
            1.0
        } else {
            0.60 + 0.40 * (t * (0.8 + (i % 7) as f32 * 0.21) + i as f32).sin()
        };
        let sz = 0.030 + next_f() * 0.048;
        let tint = match i % 5 {
            0 => [255, 224, 196],
            1 => [186, 218, 255],
            _ => [228, 236, 248],
        };
        out.push(mark(
            Kind::Sphere,
            pos,
            [sz, 0.0, 0.0],
            [0.0; 3],
            0.0,
            [tint[0], tint[1], tint[2], (165.0 * twinkle) as u8],
            0,
            VARIANT_GLOW,
        ));
    }

    // Delicate celestial ring framing the cardinal steward plane.
    push_ring(out, [0.0, 0.0, 0.0], 5.8, 0.018, [120, 156, 198, 36], 32);
}

/// Four cardinal steward signets (E/N/W/S) — faceted double-pyramid jewels.
/// Active steward's jewel burns brighter and wears a delicate orbital ring.
fn push_signets(
    opaque: &mut Vec<Instance>,
    glow: &mut Vec<Instance>,
    active_slot: usize,
    t: f32,
    reduced: bool,
) {
    let dirs: [[f32; 3]; 4] = [
        [5.8, 0.0, 0.0],  // 0: Sienna (East)
        [0.0, 5.8, 0.0],  // 1: Lapis (North)
        [-5.8, 0.0, 0.0], // 2: Verdigris (West)
        [0.0, -5.8, 0.0], // 3: Kaolin (South)
    ];

    for (slot, &pos) in dirs.iter().enumerate() {
        let is_active = slot == active_slot;
        let pulse = if is_active && !reduced {
            1.0 + 0.08 * (t * 2.4).sin()
        } else {
            1.0
        };
        let scale = if is_active { 0.42 * pulse } else { 0.28 };
        let angle = std::f32::consts::FRAC_PI_4 + if reduced { 0.0 } else { t * 0.35 };
        let col = if is_active {
            STEWARD_CORE_GLOW[slot]
        } else {
            with_alpha(STEWARD_RGBA[slot], 195)
        };
        let mat = if is_active {
            VARIANT_GLOW
        } else {
            VARIANT_METAL
        };

        // Upper pyramid half (+Z).
        opaque.push(mark(
            Kind::Prism,
            pos,
            [scale, scale, scale * 1.1],
            [0.0; 3],
            angle,
            col,
            0,
            VARIANT_PRISM_PYRAMID | mat,
        ));
        // Lower mirrored pyramid half (-Z via VARIANT_ORIENT) -> true faceted diamond jewel!
        opaque.push(mark(
            Kind::Prism,
            pos,
            [scale, scale, scale * 1.1],
            [0.0, 0.0, -1.0],
            angle,
            with_alpha(STEWARD_RGBA[slot], if is_active { 235 } else { 175 }),
            0,
            VARIANT_PRISM_PYRAMID | VARIANT_ORIENT | mat,
        ));

        // Active steward gets a crisp orbital ring instead of a flat disc halo!
        if is_active {
            push_ring(
                glow,
                pos,
                scale * 1.55,
                0.026,
                with_alpha(STEWARD_CORE_GLOW[slot], 185),
                16,
            );
        }
    }
}

/// Draw a crisp 3D horizontal ring around `center` using `segs` thin glowing segments.
fn push_ring(
    out: &mut Vec<Instance>,
    center: [f32; 3],
    radius: f32,
    width: f32,
    rgba: [u8; 4],
    segs: usize,
) {
    let step = std::f32::consts::TAU / (segs as f32);
    for i in 0..segs {
        let a0 = (i as f32) * step;
        let a1 = ((i + 1) as f32) * step;
        let p0 = [
            center[0] + radius * a0.cos(),
            center[1] + radius * a0.sin(),
            center[2],
        ];
        let p1 = [
            center[0] + radius * a1.cos(),
            center[1] + radius * a1.sin(),
            center[2],
        ];
        out.push(mark(Kind::Line, p0, [width, 0.0, 0.0], p1, 0.0, rgba, 0, 0));
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn mark(
    kind: Kind,
    pos: [f32; 3],
    size: [f32; 3],
    aux: [f32; 3],
    angle: f32,
    rgba: [u8; 4],
    tag: u32,
    variant: u8,
) -> Instance {
    Instance {
        kind,
        pos,
        size,
        aux,
        angle,
        rgba,
        tag,
        detail: 0,
        pin: tag != 0,
        variant,
        bind: Bind::None,
    }
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}
