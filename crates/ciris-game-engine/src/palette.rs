//! Locked CIRISGame color palette (CLAUDE.md & tokens/tokens.json).
//!
//! Straight-alpha RGBA8 values for `holon_draw::Instance::rgba`.
//! Steward pigments are locked:
//!   - Sienna    #D97757 (Anthropic Clay)
//!   - Lapis     #6A9BCC
//!   - Verdigris #788C5D
//!   - Kaolin    #E8E6DC (rendered with mandatory 2 px Ink rim)

pub const BONE: [u8; 4] = [250, 249, 245, 255];
pub const LINEN: [u8; 4] = [232, 230, 220, 255];
pub const BOROSILICATE: [u8; 4] = [234, 242, 238, 255];
pub const INK: [u8; 4] = [20, 20, 19, 255];
pub const SLATE: [u8; 4] = [95, 92, 85, 255];
pub const STONE: [u8; 4] = [176, 174, 165, 255];
pub const CLAY: [u8; 4] = [217, 119, 87, 255];
pub const LAPIS_ACCENT: [u8; 4] = [106, 155, 204, 255];

/// Locked steward pigments in slot order: Sienna, Lapis, Verdigris, Kaolin.
pub const STEWARD_RGBA: [[u8; 4]; 4] = [
    [217, 119, 87, 255],  // 0: Sienna    #D97757
    [106, 155, 204, 255], // 1: Lapis     #6A9BCC
    [120, 140, 93, 255],  // 2: Verdigris #788C5D
    [232, 230, 220, 255], // 3: Kaolin    #E8E6DC
];

/// Brighter emissive inner cores for glass-marble live cells.
pub const STEWARD_CORE_GLOW: [[u8; 4]; 4] = [
    [255, 152, 112, 255], // Sienna core
    [138, 196, 255, 255], // Lapis core
    [154, 196, 118, 255], // Verdigris core
    [255, 252, 242, 255], // Kaolin core
];

/// Canonical locked pigment names (never replaced by custom nicknames on wire).
pub const STEWARD_PIGMENTS: [&str; 4] = ["Sienna", "Lapis", "Verdigris", "Kaolin"];

/// Hex strings for UI CSS styling.
pub const STEWARD_HEX: [&str; 4] = ["#D97757", "#6A9BCC", "#788C5D", "#E8E6DC"];

/// Deep-space atmospheric clear color (dark theme) and ciris.ai cerulean-bone clear color (light theme).
pub const BG_DARK: [f32; 4] = [0.036, 0.052, 0.088, 1.0];
pub const BG_LIGHT: [f32; 4] = [0.922, 0.945, 0.968, 1.0];

/// Smouldering TempDead charcoal + PermaDead mineral green mist.
pub const TEMP_DEAD_CORE: [u8; 4] = [28, 26, 30, 235];
pub const TEMP_DEAD_MIST: [u8; 4] = [70, 52, 46, 110];
pub const PERMA_DEAD_CORE: [u8; 4] = [72, 112, 82, 235];
pub const PERMA_DEAD_MIST: [u8; 4] = [94, 158, 108, 95];

/// Atari (|M| == 6) foreshadowing Verdigris warning ring.
pub const ATARI_RING: [u8; 4] = [142, 196, 112, 210];

/// Return `rgba` with its alpha replaced.
#[inline]
pub const fn with_alpha(c: [u8; 4], a: u8) -> [u8; 4] {
    [c[0], c[1], c[2], a]
}
