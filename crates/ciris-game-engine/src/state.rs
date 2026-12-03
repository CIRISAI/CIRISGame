//! Full CIRISGame application state, turn loop, human rebuild-dispersal flow,
//! camera/topology state, and JSON UI/Agent bridge.

use ciris_game_engine_core::{
    algorithm_a, dispersal_counts, validate_layout, BoardView, CellState, Coord, Difficulty,
    GameState, Move, Outcome, DEFAULT_BOARD_N,
};
use fluent::FluentArgs;
use rand_chacha::ChaCha8Rng;
use rand_core::SeedableRng;
use serde::{Deserialize, Serialize};

use crate::ai;
use crate::i18n::{lang_options, LangOption, Localization};
use crate::palette::{BG_DARK, BG_LIGHT, STEWARD_HEX, STEWARD_PIGMENTS};

/// Front-of-house & gameplay screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppScreen {
    Attract,
    Intro,
    Setup,
    Playing,
    Endgame,
}

/// Launch mode (`?mode=agent` flips seat 0 to Agent and step 2 to BoardView).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppMode {
    Human,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerKind {
    Human,
    Computer,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextScale {
    Small,
    Normal,
    Large,
}

/// One steward seat configuration.
/// `nickname` is STRICTLY LOCAL (never placed in BoardView, replays, or wire).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlotConfig {
    pub kind: PlayerKind,
    pub difficulty: Difficulty,
    pub nickname: String,
    pub endpoint_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RosterConfig {
    pub slots: [SlotConfig; 4],
}

impl RosterConfig {
    pub fn default_for(mode: AppMode) -> Self {
        let seat0 = match mode {
            AppMode::Agent => PlayerKind::Agent,
            AppMode::Human => PlayerKind::Human,
        };
        Self {
            slots: [
                SlotConfig {
                    kind: seat0,
                    difficulty: Difficulty::Easy,
                    nickname: String::new(),
                    endpoint_url: "http://localhost:9000".into(),
                },
                SlotConfig {
                    kind: PlayerKind::Computer,
                    difficulty: Difficulty::Medium,
                    nickname: String::new(),
                    endpoint_url: "http://localhost:9001".into(),
                },
                SlotConfig {
                    kind: PlayerKind::Computer,
                    difficulty: Difficulty::Hard,
                    nickname: String::new(),
                    endpoint_url: "http://localhost:9002".into(),
                },
                SlotConfig {
                    kind: PlayerKind::Computer,
                    difficulty: Difficulty::Easy,
                    nickname: String::new(),
                    endpoint_url: "http://localhost:9003".into(),
                },
            ],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ViewConfig {
    pub dark_theme: bool,
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub colorblind_emphasis: bool,
    pub flat_view: bool,
    pub text_scale: TextScale,
    pub audio_mute: bool,
    pub captions: bool,
    pub agent_format: String,
}

impl Default for ViewConfig {
    fn default() -> Self {
        Self {
            dark_theme: true,
            reduced_motion: false,
            high_contrast: false,
            colorblind_emphasis: false,
            flat_view: false,
            text_scale: TextScale::Normal,
            audio_mute: true,
            captions: true,
            agent_format: "json".into(),
        }
    }
}

/// Z-up orbit camera with smooth damping.
#[derive(Clone, Debug)]
pub struct CameraState {
    pub yaw: f64,
    pub pitch: f64,
    pub dist: f64,
    pub target_yaw: f64,
    pub target_pitch: f64,
    pub target_dist: f64,
    pub focus: [f64; 3],
    pub fov_y: f64,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            yaw: 0.68,
            pitch: 0.44,
            dist: 12.2,
            target_yaw: 0.68,
            target_pitch: 0.44,
            target_dist: 12.2,
            focus: [0.0, 0.0, 0.0],
            fov_y: 0.68,
        }
    }
}

impl CameraState {
    pub fn recenter(&mut self) {
        self.target_yaw = 0.68;
        self.target_pitch = 0.44;
        self.target_dist = 12.2;
    }

    /// Snap orbit to one of the four cardinal steward seats (E/N/W/S).
    pub fn face_steward(&mut self, slot: u8) {
        self.target_yaw = match slot & 3 {
            0 => 0.0,
            1 => std::f64::consts::FRAC_PI_2,
            2 => std::f64::consts::PI,
            _ => -std::f64::consts::FRAC_PI_2,
        };
        self.target_pitch = 0.38;
    }

    pub fn tick(&mut self, dt: f32, auto_orbit: bool, reduced_motion: bool, flat_view: bool) {
        if auto_orbit && !reduced_motion && !flat_view {
            self.target_yaw += (dt as f64) * 0.18;
        }
        if flat_view {
            self.target_pitch = 1.48; // nearly top-down along +Z
        }
        let k = (1.0 - (-dt * 10.0).exp()).clamp(0.0, 1.0) as f64;
        self.yaw += (self.target_yaw - self.yaw) * k;
        self.pitch += (self.target_pitch - self.pitch) * k;
        self.dist += (self.target_dist - self.dist) * k;
    }
}

/// Lattice embedding + layer slicer state.
#[derive(Clone, Debug)]
pub struct TopologyState {
    /// 0.0 = Cube, 1.0 = Pincushion.
    pub topo_blend: f32,
    /// 0..=4 layers peeled upward.
    pub slicer_state: u8,
    /// Smoothly animated layer peel progress.
    pub slicer_anim: f32,
    pub peer_distance: f32,
    pub marble_size: f32,
    pub tube_width: f32,
}

impl Default for TopologyState {
    fn default() -> Self {
        Self {
            topo_blend: 0.0,
            slicer_state: 0,
            slicer_anim: 0.0,
            peer_distance: 1.0,
            marble_size: 1.0,
            tube_width: 1.0,
        }
    }
}

impl TopologyState {
    pub fn tick(&mut self, dt: f32) {
        let target = self.slicer_state as f32;
        let k = (1.0 - (-dt * 9.0).exp()).clamp(0.0, 1.0);
        self.slicer_anim += (target - self.slicer_anim) * k;
    }
}

/// World-space Z-up position of cell `c` under the current topology + layer slicer.
/// (In CIRISGame core, `k` is the vertical layer axis; `i, j` are horizontal.)
pub fn cell_world_pos(c: Coord, n: u8, topo: &TopologyState) -> [f32; 3] {
    let half = (n as f32 - 1.0) / 2.0;
    let x = c.i as f32 - half;
    let y = c.j as f32 - half;
    let z = c.k as f32 - half;

    let (ex, ey) = if topo.topo_blend > 0.0 {
        let norm_z = if half > 0.0 {
            (z.abs() / half).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let expansion = 1.6 - 0.7 * norm_z;
        (
            x + topo.topo_blend * (x * expansion - x),
            y + topo.topo_blend * (y * expansion - y),
        )
    } else {
        (x, y)
    };

    // Layer slicer peels top layers (k = n-1 down to 1) upward along +Z.
    let threshold = (n as f32 - 1.0) - c.k as f32;
    let t = (topo.slicer_anim - threshold).clamp(0.0, 1.0);
    let lift = smoothstep(t) * 2.8;

    let s = topo.peer_distance;
    [ex * s, ey * s, (z + lift) * s]
}

#[inline]
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Seed helper (deterministic per round).
pub fn seed_from_counter(counter: u64) -> [u8; 32] {
    let mut seed = [0u8; 32];
    seed[..8].copy_from_slice(&counter.to_le_bytes());
    seed
}

fn ai_seed(counter: u64) -> [u8; 32] {
    let mut seed = seed_from_counter(counter);
    seed[31] = 0xA5;
    seed
}

/// Interactive human dispersal selection while a human's crater is pending.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RebuildUi {
    pub active: bool,
    pub crater_size: usize,
    pub floor: usize,
    pub selected: Vec<Coord>,
    pub valid: bool,
    pub endgame_only: bool,
}

/// Complete game application state.
pub struct GameApp {
    pub gs: GameState,
    pub screen: AppScreen,
    pub mode: AppMode,
    pub kiosk_screensaver: bool,
    pub daily_date: Option<String>,
    pub roster: RosterConfig,
    pub view: ViewConfig,
    pub camera: CameraState,
    pub topo: TopologyState,
    pub i18n: Localization,

    pub width: f64,
    pub height: f64,
    pub dpr: f64,

    pub elapsed: f32,
    pub step_timer: f32,
    pub hold_timer: f32,
    pub round: u64,
    pub ai_rng: ChaCha8Rng,

    pub intro_step: u8,
    pub wizard_step: u8,
    pub hovered_cell: Option<usize>,
    pub cell_birth_t: Vec<f32>,
    pub prev_states: Vec<CellState>,

    /// Human-selected perma-dead coords during a rebuild turn.
    pub rebuild_selected: Vec<Coord>,
    pub last_announcement: String,
    pub ui_dirty: bool,
}

/// Actions sent from the browser UI or external agent into Rust.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiAction {
    OpenIntro,
    OpenSetup,
    BackToAttract,
    IntroStep {
        step: u8,
    },
    WizardStep {
        step: u8,
    },
    StartGame,
    PlayAgain,
    SetSlot {
        slot: usize,
        kind: Option<PlayerKind>,
        difficulty: Option<Difficulty>,
        nickname: Option<String>,
    },
    SetLang {
        code: String,
    },
    SetTopoBlend {
        blend: f32,
    },
    CycleSlicer,
    SetSlicer {
        state: u8,
    },
    ToggleTheme,
    SetViewConfig {
        reduced_motion: Option<bool>,
        high_contrast: Option<bool>,
        colorblind_emphasis: Option<bool>,
        flat_view: Option<bool>,
        text_scale: Option<TextScale>,
        audio_mute: Option<bool>,
        captions: Option<bool>,
        agent_format: Option<String>,
    },
    Recenter,
    FaceSteward {
        slot: u8,
    },
    AutoRebuild,
    ConfirmEndgameRebuild,
    AgentMove {
        i: u8,
        j: u8,
        k: u8,
        dispersal: Option<Vec<Coord>>,
    },
    SetDailyDate {
        date: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct UiStrings {
    pub play_now: String,
    pub caption_rule: String,
    pub intro_tagline: String,
    pub intro_titles: [String; 3],
    pub intro_bodies: [String; 3],
    pub intro_next: String,
    pub intro_back: String,
    pub intro_skip: String,
    pub intro_play: String,
    pub wizard_title: String,
    pub wizard_back: String,
    pub wizard_next: String,
    pub wizard_start: String,
    pub wizard_step_players: String,
    pub wizard_step_view: String,
    pub wizard_step_language: String,
    pub player_human: String,
    pub player_computer: String,
    pub player_agent: String,
    pub diff_easy: String,
    pub diff_medium: String,
    pub diff_hard: String,
    pub diff_brutal: String,
    pub end_federation_held: String,
    pub end_new_game: String,
    pub a11y_reduced_motion: String,
    pub a11y_high_contrast: String,
    pub a11y_colorblind: String,
    pub a11y_flat_view: String,
    pub a11y_captions: String,
    pub a11y_text_size: String,
    pub a11y_audio_mute: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct UiSnapshot {
    pub screen: AppScreen,
    pub mode: AppMode,
    pub kiosk_screensaver: bool,
    pub daily_date: Option<String>,
    pub lang: &'static str,
    pub rtl: bool,
    pub langs: Vec<LangOption>,
    pub intro_step: u8,
    pub wizard_step: u8,
    pub turn: u32,
    pub current_slot: u8,
    pub current_pigment: &'static str,
    pub current_hex: &'static str,
    pub current_is_human: bool,
    pub current_is_agent: bool,
    pub scores: [u32; 4],
    pub empty_count: usize,
    pub total_cells: usize,
    pub is_over: bool,
    pub outcome: Option<Outcome>,
    pub roster: RosterConfig,
    pub view: ViewConfig,
    pub topo_blend: f32,
    pub slicer_state: u8,
    pub hovered_coord: Option<Coord>,
    pub rebuild: RebuildUi,
    pub announcement: String,
    pub bg_rgba: [f32; 4],
    pub steward_pigments: [&'static str; 4],
    pub steward_hex: [&'static str; 4],
    pub strings: UiStrings,
    pub board_view_json: Option<String>,
}

const SCREENSAVER_STEP_SECS: f32 = 1.4;
const AI_TURN_SECS: f32 = 0.85;
const HOLD_NORMAL_SECS: f32 = 8.0;
const HOLD_WILD_SECS: f32 = 16.0;

impl GameApp {
    pub fn new(
        width: f64,
        height: f64,
        dpr: f64,
        mode: AppMode,
        kiosk_screensaver: bool,
        daily_date: Option<String>,
    ) -> Self {
        let gs = make_game_state(0, daily_date.as_deref());
        let len = gs.board.len();
        let prev_states: Vec<CellState> = (0..len).map(|i| gs.board.get(i)).collect();
        let screen = if daily_date.is_some() {
            AppScreen::Playing
        } else {
            AppScreen::Attract
        };
        let mut app = Self {
            gs,
            screen,
            mode,
            kiosk_screensaver,
            daily_date,
            roster: RosterConfig::default_for(mode),
            view: ViewConfig::default(),
            camera: CameraState::default(),
            topo: TopologyState::default(),
            i18n: Localization::new(),
            width: width.max(1.0),
            height: height.max(1.0),
            dpr: dpr.clamp(1.0, 3.0),
            elapsed: 0.0,
            step_timer: 0.0,
            hold_timer: 0.0,
            round: 0,
            ai_rng: ChaCha8Rng::from_seed(ai_seed(0)),
            intro_step: 0,
            wizard_step: 0,
            hovered_cell: None,
            cell_birth_t: vec![-10.0; len],
            prev_states,
            rebuild_selected: Vec::new(),
            last_announcement: String::new(),
            ui_dirty: true,
        };
        app.last_announcement = app.i18n.t("caption-rule");
        // Pre-populate the Attract screensaver with 24 moves so frame 1 already
        // showcases live glass marbles and glowing gas bonds.
        if app.screen == AppScreen::Attract {
            for _ in 0..24 {
                if app.gs.is_over() {
                    break;
                }
                let mv = ai::choose_move(&app.gs, Difficulty::Easy, &mut app.ai_rng);
                app.apply_and_sync(mv);
            }
        }
        app
    }

    pub fn resize(&mut self, width: f64, height: f64, dpr: f64) {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self.dpr = dpr.clamp(1.0, 3.0);
    }

    pub fn clear_color(&self) -> [f32; 4] {
        if self.view.dark_theme {
            BG_DARK
        } else {
            BG_LIGHT
        }
    }

    /// Reset board for a fresh round.
    pub fn reset_board(&mut self) {
        self.round += 1;
        self.gs = make_game_state(self.round, self.daily_date.as_deref());
        self.ai_rng = ChaCha8Rng::from_seed(ai_seed(self.round));
        self.step_timer = 0.0;
        self.hold_timer = 0.0;
        self.hovered_cell = None;
        self.rebuild_selected.clear();
        let len = self.gs.board.len();
        self.cell_birth_t = vec![-10.0; len];
        self.prev_states = (0..len).map(|i| self.gs.board.get(i)).collect();
        self.ui_dirty = true;
    }

    /// Advance animations, camera, screensaver, and AI turns.
    pub fn tick(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        self.elapsed += dt;
        let auto_orbit = matches!(
            self.screen,
            AppScreen::Attract | AppScreen::Intro | AppScreen::Setup
        );
        self.camera.tick(
            dt,
            auto_orbit,
            self.view.reduced_motion,
            self.view.flat_view,
        );
        self.topo.tick(dt);

        match self.screen {
            AppScreen::Attract | AppScreen::Intro | AppScreen::Setup => {
                self.tick_screensaver(dt);
            }
            AppScreen::Playing => {
                self.tick_playing(dt);
            }
            AppScreen::Endgame => {}
        }
    }

    fn tick_screensaver(&mut self, dt: f32) {
        if self.gs.is_over() {
            self.hold_timer += dt;
            let limit = if self.gs.outcome().all_survivors {
                HOLD_WILD_SECS
            } else {
                HOLD_NORMAL_SECS
            };
            if self.hold_timer >= limit {
                self.reset_board();
            }
            return;
        }
        self.step_timer += dt;
        if self.step_timer >= SCREENSAVER_STEP_SECS {
            self.step_timer = 0.0;
            let mv = ai::choose_move(&self.gs, Difficulty::Easy, &mut self.ai_rng);
            self.apply_and_sync(mv);
        }
    }

    fn tick_playing(&mut self, dt: f32) {
        if self.gs.is_over() {
            self.screen = AppScreen::Endgame;
            let out = self.gs.outcome();
            self.last_announcement = if out.all_survivors {
                self.i18n.t("end-federation-held")
            } else {
                let mut args = FluentArgs::new();
                args.set("game", self.round);
                args.set("turns", self.gs.turn);
                args.set("time", format!("{:.0}s", self.elapsed));
                self.i18n.t_args("end-subline", Some(&args))
            };
            self.ui_dirty = true;
            return;
        }

        let slot = self.gs.current_steward().slot() as usize;
        let kind = self.roster.slots[slot].kind;

        // Endgame saturation closure: if board is full (0 empty) and current
        // steward does NOT own a pending crater, advance their pass turn
        // automatically so gameplay never stalls waiting for an impossible click.
        if self.gs.board.empty_count() == 0 && !self.gs.is_rebuild_turn() {
            self.step_timer += dt;
            if self.step_timer >= 0.35 {
                self.step_timer = 0.0;
                self.apply_and_sync(Move::place(Coord::new(0, 0, 0)));
            }
            return;
        }

        match kind {
            PlayerKind::Human => {
                // Ensure rebuild selection is seeded if this is a human rebuild turn.
                if self.gs.is_rebuild_turn() && self.rebuild_selected.is_empty() {
                    self.seed_rebuild_selection();
                }
            }
            PlayerKind::Computer => {
                self.step_timer += dt;
                let delay = if self.view.reduced_motion {
                    0.35
                } else {
                    AI_TURN_SECS
                };
                if self.step_timer >= delay {
                    self.step_timer = 0.0;
                    let diff = self.roster.slots[slot].difficulty;
                    let mv = ai::choose_move(&self.gs, diff, &mut self.ai_rng);
                    self.apply_and_sync(mv);
                }
            }
            PlayerKind::Agent => {
                // Waits for UiAction::AgentMove (or external BoardView consumer).
            }
        }
    }

    /// Populate `rebuild_selected` with Algorithm A's legal default when a human
    /// starts a rebuild turn.
    fn seed_rebuild_selection(&mut self) {
        if let Some(fp) = self.gs.pending_footprint() {
            let idx_fp: Vec<usize> = fp.iter().filter_map(|&c| self.gs.board.index(c)).collect();
            let d = algorithm_a(&self.gs.board, &idx_fp);
            self.rebuild_selected = d.perma.iter().map(|&i| self.gs.board.coord(i)).collect();
            self.ui_dirty = true;
        }
    }

    /// Handle a click on a picked lattice cell index.
    pub fn handle_cell_click(&mut self, idx: usize) {
        if self.screen != AppScreen::Playing || self.gs.is_over() {
            return;
        }
        let slot = self.gs.current_steward().slot() as usize;
        if self.roster.slots[slot].kind != PlayerKind::Human {
            return;
        }
        let coord = self.gs.board.coord(idx);

        // If the human is on a rebuild turn and clicks inside their own crater,
        // toggle that crater cell between PermaDead and Live!
        if self.gs.is_rebuild_turn() {
            if let Some(fp) = self.gs.pending_footprint() {
                if fp.contains(&coord) {
                    if let Some(pos) = self.rebuild_selected.iter().position(|c| *c == coord) {
                        self.rebuild_selected.remove(pos);
                    } else {
                        self.rebuild_selected.push(coord);
                    }
                    self.ui_dirty = true;
                    return;
                }
            }
        }

        // Otherwise, place on an empty legal cell (carrying the chosen dispersal
        // if this is a rebuild turn).
        if self.gs.board.get(idx) != CellState::Empty {
            return;
        }

        let mv = if self.gs.is_rebuild_turn() {
            if self.is_rebuild_selection_valid() {
                Move::rebuild(coord, self.rebuild_selected.clone())
            } else {
                // Silently refuse illegal layout (DESIGN_BRIEF §7.7: never scold).
                return;
            }
        } else {
            Move::place(coord)
        };

        self.apply_and_sync(mv);
    }

    pub fn is_rebuild_selection_valid(&self) -> bool {
        let Some(fp) = self.gs.pending_footprint() else {
            return false;
        };
        let fp_idx: Vec<usize> = fp.iter().filter_map(|&c| self.gs.board.index(c)).collect();
        let perma_idx: Vec<usize> = self
            .rebuild_selected
            .iter()
            .filter_map(|&c| self.gs.board.index(c))
            .collect();
        validate_layout(&self.gs.board, &fp_idx, &perma_idx).is_ok()
    }

    fn apply_and_sync(&mut self, mv: Move) {
        let mover_slot = self.gs.current_steward().slot() as usize;
        let prev_score = self.gs.scores[mover_slot];
        if self.gs.apply_move(mv).is_ok() {
            let now = self.elapsed;
            for i in 0..self.gs.board.len() {
                let cur = self.gs.board.get(i);
                if cur != self.prev_states[i] {
                    if matches!(cur, CellState::Live(_)) {
                        self.cell_birth_t[i] = now;
                    }
                    self.prev_states[i] = cur;
                }
            }
            self.rebuild_selected.clear();
            let added_perma = self.gs.scores[mover_slot].saturating_sub(prev_score);
            let mut args = FluentArgs::new();
            args.set("pigment", STEWARD_PIGMENTS[mover_slot]);
            if added_perma > 0 {
                args.set("perma", added_perma);
                self.last_announcement = self.i18n.t_args("aria-dispersal", Some(&args));
            } else {
                self.last_announcement = self.i18n.t_args("aria-placed", Some(&args));
            }
            if self.gs.is_over() && self.screen == AppScreen::Playing {
                self.screen = AppScreen::Endgame;
            } else if self.screen == AppScreen::Playing {
                let next_slot = self.gs.current_steward().slot() as usize;
                if self.roster.slots[next_slot].kind == PlayerKind::Human
                    && self.gs.is_rebuild_turn()
                {
                    self.seed_rebuild_selection();
                }
            }
            self.ui_dirty = true;
        }
    }

    /// Handle keyboard shortcuts (Escape, R recenter, L slice, 1-4 steward seats).
    pub fn handle_key(&mut self, code: &str) {
        match code {
            "Escape" => {
                if matches!(self.screen, AppScreen::Intro | AppScreen::Setup) {
                    self.screen = AppScreen::Playing;
                    self.reset_board();
                } else if self.screen == AppScreen::Endgame {
                    self.screen = AppScreen::Attract;
                    self.reset_board();
                }
            }
            "KeyR" => self.camera.recenter(),
            "KeyL" => {
                self.topo.slicer_state = (self.topo.slicer_state + 1) % 5;
                self.ui_dirty = true;
            }
            "Digit1" => self.camera.face_steward(0),
            "Digit2" => self.camera.face_steward(1),
            "Digit3" => self.camera.face_steward(2),
            "Digit4" => self.camera.face_steward(3),
            _ => {}
        }
    }

    /// Execute a JSON UI/Agent action. Returns true if recognized.
    pub fn dispatch_action(&mut self, action: UiAction) -> bool {
        match action {
            UiAction::OpenIntro => {
                self.screen = AppScreen::Intro;
                self.intro_step = 0;
            }
            UiAction::OpenSetup => {
                self.screen = AppScreen::Setup;
                self.wizard_step = 0;
            }
            UiAction::BackToAttract => {
                self.screen = AppScreen::Attract;
                self.reset_board();
            }
            UiAction::IntroStep { step } => {
                self.intro_step = step.min(2);
            }
            UiAction::WizardStep { step } => {
                self.wizard_step = step.min(2);
            }
            UiAction::StartGame | UiAction::PlayAgain => {
                self.screen = AppScreen::Playing;
                self.reset_board();
            }
            UiAction::SetSlot {
                slot,
                kind,
                difficulty,
                nickname,
            } => {
                if slot < 4 {
                    if let Some(k) = kind {
                        self.roster.slots[slot].kind = k;
                    }
                    if let Some(d) = difficulty {
                        self.roster.slots[slot].difficulty = d;
                    }
                    if let Some(n) = nickname {
                        self.roster.slots[slot].nickname = n;
                    }
                }
            }
            UiAction::SetLang { code } => {
                self.i18n.set_lang(&code);
            }
            UiAction::SetTopoBlend { blend } => {
                self.topo.topo_blend = blend.clamp(0.0, 1.0);
            }
            UiAction::CycleSlicer => {
                self.topo.slicer_state = (self.topo.slicer_state + 1) % 5;
            }
            UiAction::SetSlicer { state } => {
                self.topo.slicer_state = state.min(4);
            }
            UiAction::ToggleTheme => {
                self.view.dark_theme = !self.view.dark_theme;
            }
            UiAction::SetViewConfig {
                reduced_motion,
                high_contrast,
                colorblind_emphasis,
                flat_view,
                text_scale,
                audio_mute,
                captions,
                agent_format,
            } => {
                if let Some(v) = reduced_motion {
                    self.view.reduced_motion = v;
                }
                if let Some(v) = high_contrast {
                    self.view.high_contrast = v;
                }
                if let Some(v) = colorblind_emphasis {
                    self.view.colorblind_emphasis = v;
                }
                if let Some(v) = flat_view {
                    self.view.flat_view = v;
                }
                if let Some(v) = text_scale {
                    self.view.text_scale = v;
                }
                if let Some(v) = audio_mute {
                    self.view.audio_mute = v;
                }
                if let Some(v) = captions {
                    self.view.captions = v;
                }
                if let Some(v) = agent_format {
                    self.view.agent_format = v;
                }
            }
            UiAction::Recenter => self.camera.recenter(),
            UiAction::FaceSteward { slot } => self.camera.face_steward(slot),
            UiAction::AutoRebuild => {
                self.seed_rebuild_selection();
            }
            UiAction::ConfirmEndgameRebuild => {
                if self.screen == AppScreen::Playing
                    && self.gs.board.empty_count() == 0
                    && self.gs.is_rebuild_turn()
                    && self.is_rebuild_selection_valid()
                {
                    let mv = Move::rebuild(Coord::new(0, 0, 0), self.rebuild_selected.clone());
                    self.apply_and_sync(mv);
                }
            }
            UiAction::AgentMove { i, j, k, dispersal } => {
                if self.screen == AppScreen::Playing && !self.gs.is_over() {
                    let mv = Move {
                        coord: Coord::new(i, j, k),
                        dispersal,
                    };
                    self.apply_and_sync(mv);
                }
            }
            UiAction::SetDailyDate { date } => {
                self.daily_date = date;
                self.screen = AppScreen::Playing;
                self.reset_board();
            }
        }
        self.ui_dirty = true;
        true
    }

    pub fn ui_snapshot(&self) -> UiSnapshot {
        let cur_slot = self.gs.current_steward().slot();
        let kind = self.roster.slots[cur_slot as usize].kind;
        let rebuild = if self.screen == AppScreen::Playing
            && kind == PlayerKind::Human
            && self.gs.is_rebuild_turn()
        {
            let crater_size = self.gs.pending_footprint().map_or(0, |v| v.len());
            let floor = dispersal_counts(crater_size).1;
            RebuildUi {
                active: true,
                crater_size,
                floor,
                selected: self.rebuild_selected.clone(),
                valid: self.is_rebuild_selection_valid(),
                endgame_only: self.gs.board.empty_count() == 0,
            }
        } else {
            RebuildUi::default()
        };

        let board_view_json = if self.mode == AppMode::Agent
            || (self.screen == AppScreen::Playing && kind == PlayerKind::Agent)
        {
            let bv = BoardView::from_game_state(&self.gs);
            Some(bv.to_json())
        } else {
            None
        };

        let i = &self.i18n;
        let strings = UiStrings {
            play_now: i.t("play-now"),
            caption_rule: i.t("caption-rule"),
            intro_tagline: i.t("intro-tagline"),
            intro_titles: [
                i.t("intro-screen-1-title"),
                i.t("intro-screen-2-title"),
                i.t("intro-screen-3-title"),
            ],
            intro_bodies: [
                i.t("intro-screen-1-body"),
                i.t("intro-screen-2-body"),
                i.t("intro-screen-3-body"),
            ],
            intro_next: i.t("intro-next"),
            intro_back: i.t("intro-back"),
            intro_skip: i.t("intro-skip"),
            intro_play: i.t("intro-play"),
            wizard_title: i.t("wizard-title"),
            wizard_back: i.t("wizard-back"),
            wizard_next: i.t("wizard-next"),
            wizard_start: i.t("wizard-start"),
            wizard_step_players: i.t("wizard-step-players-title"),
            wizard_step_view: if self.mode == AppMode::Agent {
                i.t("wizard-step-view-title-agent")
            } else {
                i.t("wizard-step-view-title-human")
            },
            wizard_step_language: i.t("wizard-step-language-title"),
            player_human: i.t("player-human"),
            player_computer: i.t("player-computer"),
            player_agent: i.t("player-agent"),
            diff_easy: i.t("diff-easy"),
            diff_medium: i.t("diff-medium"),
            diff_hard: i.t("diff-hard"),
            diff_brutal: i.t("diff-brutal"),
            end_federation_held: i.t("end-federation-held"),
            end_new_game: i.t("end-new-game"),
            a11y_reduced_motion: i.t("a11y-reduced-motion"),
            a11y_high_contrast: i.t("a11y-high-contrast"),
            a11y_colorblind: i.t("a11y-colorblind"),
            a11y_flat_view: i.t("a11y-flat-view"),
            a11y_captions: i.t("a11y-captions"),
            a11y_text_size: i.t("a11y-text-size"),
            a11y_audio_mute: i.t("a11y-audio-mute"),
        };

        UiSnapshot {
            screen: self.screen,
            mode: self.mode,
            kiosk_screensaver: self.kiosk_screensaver,
            daily_date: self.daily_date.clone(),
            lang: self.i18n.code(),
            rtl: self.i18n.is_rtl(),
            langs: lang_options(),
            intro_step: self.intro_step,
            wizard_step: self.wizard_step,
            turn: self.gs.turn,
            current_slot: cur_slot,
            current_pigment: STEWARD_PIGMENTS[cur_slot as usize],
            current_hex: STEWARD_HEX[cur_slot as usize],
            current_is_human: kind == PlayerKind::Human,
            current_is_agent: kind == PlayerKind::Agent,
            scores: self.gs.scores,
            empty_count: self.gs.board.empty_count(),
            total_cells: self.gs.board.len(),
            is_over: self.gs.is_over(),
            outcome: if self.gs.is_over() {
                Some(self.gs.outcome())
            } else {
                None
            },
            roster: self.roster.clone(),
            view: self.view.clone(),
            topo_blend: self.topo.topo_blend,
            slicer_state: self.topo.slicer_state,
            hovered_coord: self.hovered_cell.map(|idx| self.gs.board.coord(idx)),
            rebuild,
            announcement: self.last_announcement.clone(),
            bg_rgba: self.clear_color(),
            steward_pigments: STEWARD_PIGMENTS,
            steward_hex: STEWARD_HEX,
            strings,
            board_view_json,
        }
    }
}

fn make_game_state(round: u64, daily_date: Option<&str>) -> GameState {
    let seed = seed_from_counter(round);
    match daily_date {
        Some(date) if !date.is_empty() => GameState::from_daily_seed(date, DEFAULT_BOARD_N, seed),
        _ => GameState::new(DEFAULT_BOARD_N, seed),
    }
}
