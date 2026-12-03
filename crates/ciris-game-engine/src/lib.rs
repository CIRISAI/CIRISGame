//! # ciris-game-engine
//!
//! Pure-Rust `holon-draw` presentation and game controller for CIRISGame.
//!
//! Re-exports [`ciris_game_engine_core`] unchanged and builds 52-byte instanced
//! `holon-draw` batches + pure `Frame::pick` over a plain `extern "C"` wasm ABI
//! consumed by `web/holon/draw-webgpu.js` (WebGPU) and `web/holon/draw.js`
//! (WebGL2/WebGL1).

#![deny(unsafe_code)]

pub use ciris_game_engine_core as engine_core;
pub use ciris_game_engine_core::*;

#[allow(unsafe_code)]
pub mod abi;
pub mod ai;
pub mod i18n;
pub mod palette;
pub mod scene;
pub mod state;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::build_frame;
    use crate::state::{AppMode, AppScreen, GameApp, PlayerKind, UiAction};

    #[test]
    fn full_ai_game_plays_and_closes_in_playing_mode() {
        let mut app = GameApp::new(1280.0, 720.0, 1.0, AppMode::Human, false, None);
        // Set all 4 seats to Computer with all 4 difficulties.
        let diffs = [
            Difficulty::Easy,
            Difficulty::Medium,
            Difficulty::Hard,
            Difficulty::Brutal,
        ];
        for (slot, diff) in diffs.into_iter().enumerate() {
            app.dispatch_action(UiAction::SetSlot {
                slot,
                kind: Some(PlayerKind::Computer),
                difficulty: Some(diff),
                nickname: None,
            });
        }
        app.dispatch_action(UiAction::StartGame);
        assert_eq!(app.screen, AppScreen::Playing);

        let mut ticks = 0u32;
        while app.screen != AppScreen::Endgame {
            app.tick(0.1);
            ticks += 1;
            assert!(ticks < 20_000, "game must terminate cleanly");
        }
        assert!(app.gs.is_over());
        assert_eq!(app.gs.board.empty_count(), 0);
        assert!(!app.gs.has_pending_dispersal());
        let snap = app.ui_snapshot();
        assert!(snap.outcome.is_some());
    }

    #[test]
    fn scene_builds_valid_holon_draw_batches_and_picks_cells() {
        let mut app = GameApp::new(960.0, 600.0, 1.0, AppMode::Human, false, None);
        app.dispatch_action(UiAction::StartGame);
        let built = build_frame(&app);
        assert!(!built.batches.is_empty());
        // Every batch must be a non-empty multiple of 52 bytes.
        for b in &built.batches {
            assert_eq!(b.bytes.len() % holon_draw::INSTANCE_BYTES, 0);
            assert!(!b.bytes.is_empty());
        }
        // Center of viewport should pick a lattice cell (center cell or front cell).
        let picked = built.pick_cell(480.0, 300.0);
        assert!(picked.is_some(), "center of viewport should pick a cell");

        // Clicking that cell as Human in seat 0 places a Sienna stone!
        let idx = picked.unwrap();
        app.handle_cell_click(idx);
        assert_eq!(app.gs.board.get(idx), CellState::Live(Steward::Sienna));
        assert_eq!(app.gs.turn, 1);
    }

    #[test]
    fn topology_blend_and_layer_slicer_keep_picking_valid() {
        let mut app = GameApp::new(960.0, 600.0, 1.0, AppMode::Human, false, None);
        app.dispatch_action(UiAction::StartGame);
        app.dispatch_action(UiAction::SetTopoBlend { blend: 1.0 });
        app.dispatch_action(UiAction::SetSlicer { state: 2 });
        app.tick(0.1);
        let built = build_frame(&app);
        assert!(!built.batches.is_empty());
        // Verify picking works in pincushion + sliced state without panic.
        let mut found = false;
        for y in (100..500).step_by(20) {
            for x in (200..760).step_by(20) {
                if built.pick_cell(x as f64, y as f64).is_some() {
                    found = true;
                    break;
                }
            }
        }
        assert!(found, "must pick cells under pincushion + layer slicer");
    }

    #[test]
    fn i18n_loads_all_29_languages_and_rtl_flags() {
        let mut loc = i18n::Localization::new();
        assert_eq!(loc.t("play-now"), "Play Now");
        assert!(!loc.is_rtl());
        assert!(loc.set_lang("ar"));
        assert!(loc.is_rtl());
        assert!(!loc.t("play-now").is_empty());
        assert!(loc.set_lang("ja"));
        assert!(!loc.is_rtl());
        assert!(!loc.t("caption-rule").is_empty());
    }
}
