//! Plain `extern "C"` wasm boundary (no `wasm-bindgen`, no externref table).
//!
//! Matches `holon-draw`'s own `src/abi.rs` pattern: single-threaded `thread_local!`
//! state with reusable input/output byte buffers. Note to JS callers: always read
//! `memory.buffer` AFTER any call that may grow wasm memory.

use std::cell::RefCell;

use crate::scene::{build_frame, BuiltFrame};
use crate::state::{AppMode, GameApp, UiAction};

struct Runtime {
    app: GameApp,
    built: Option<BuiltFrame>,
    in_buf: Vec<u8>,
    out_buf: Vec<u8>,
    clear_rgba: [f32; 4],
}

impl Default for Runtime {
    fn default() -> Self {
        let app = GameApp::new(1280.0, 720.0, 1.0, AppMode::Human, false, None);
        let clear_rgba = app.clear_color();
        Self {
            app,
            built: None,
            in_buf: Vec::new(),
            out_buf: Vec::new(),
            clear_rgba,
        }
    }
}

thread_local! {
    static RT: RefCell<Runtime> = RefCell::new(Runtime::default());
}

/// Resize the reusable input byte buffer and return its pointer for JS to write into.
#[no_mangle]
pub extern "C" fn cg_alloc_in(len: u32) -> *mut u8 {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        rt.in_buf.clear();
        rt.in_buf.resize(len as usize, 0);
        rt.in_buf.as_mut_ptr()
    })
}

/// Initialize the game engine.
/// `mode_flags`: bit 0 = Agent mode (`?mode=agent`), bit 1 = kiosk screensaver (`#screensaver`).
/// If `daily_len > 0`, reads the UTC ISO date (`YYYY-MM-DD`) from `in_buf[..daily_len]`.
#[no_mangle]
pub extern "C" fn cg_init(width: f64, height: f64, dpr: f64, mode_flags: u32, daily_len: u32) {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        let mode = if (mode_flags & 1) != 0 {
            AppMode::Agent
        } else {
            AppMode::Human
        };
        let kiosk = (mode_flags & 2) != 0;
        let daily_date = if daily_len > 0 && (daily_len as usize) <= rt.in_buf.len() {
            std::str::from_utf8(&rt.in_buf[..daily_len as usize])
                .ok()
                .map(|s| s.to_string())
        } else {
            None
        };
        rt.app = GameApp::new(width, height, dpr, mode, kiosk, daily_date);
        rt.clear_rgba = rt.app.clear_color();
        rt.built = Some(build_frame(&rt.app));
    });
}

#[no_mangle]
pub extern "C" fn cg_resize(width: f64, height: f64, dpr: f64) {
    RT.with(|rt| {
        rt.borrow_mut().app.resize(width, height, dpr);
    });
}

/// Advance simulation by `dt` seconds and rebuild the packed `holon-draw` frame.
/// Returns `1` if the UI snapshot changed since the last read, `0` otherwise.
#[no_mangle]
pub extern "C" fn cg_tick(dt: f32) -> u32 {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        rt.app.tick(dt);
        rt.clear_rgba = rt.app.clear_color();
        rt.built = Some(build_frame(&rt.app));
        rt.app.ui_dirty as u32
    })
}

#[no_mangle]
pub extern "C" fn cg_batch_count() -> u32 {
    RT.with(|rt| {
        rt.borrow()
            .built
            .as_ref()
            .map_or(0, |b| b.batches.len() as u32)
    })
}

#[no_mangle]
pub extern "C" fn cg_batch_kind(idx: u32) -> u8 {
    RT.with(|rt| {
        rt.borrow()
            .built
            .as_ref()
            .and_then(|b| b.batches.get(idx as usize))
            .map_or(0, |batch| batch.kind)
    })
}

#[no_mangle]
pub extern "C" fn cg_batch_flags(idx: u32) -> u32 {
    RT.with(|rt| {
        rt.borrow()
            .built
            .as_ref()
            .and_then(|b| b.batches.get(idx as usize))
            .map_or(0, |batch| batch.flags)
    })
}

#[no_mangle]
pub extern "C" fn cg_batch_ptr(idx: u32) -> *const u8 {
    RT.with(|rt| {
        rt.borrow()
            .built
            .as_ref()
            .and_then(|b| b.batches.get(idx as usize))
            .map_or(std::ptr::null(), |batch| batch.bytes.as_ptr())
    })
}

#[no_mangle]
pub extern "C" fn cg_batch_len(idx: u32) -> u32 {
    RT.with(|rt| {
        rt.borrow()
            .built
            .as_ref()
            .and_then(|b| b.batches.get(idx as usize))
            .map_or(0, |batch| batch.bytes.len() as u32)
    })
}

#[no_mangle]
pub extern "C" fn cg_batch_offset_ptr(idx: u32) -> *const f32 {
    RT.with(|rt| {
        rt.borrow()
            .built
            .as_ref()
            .and_then(|b| b.batches.get(idx as usize))
            .map_or(std::ptr::null(), |batch| batch.offset.as_ptr())
    })
}

#[no_mangle]
pub extern "C" fn cg_camera_vp_ptr() -> *const f32 {
    RT.with(|rt| {
        rt.borrow()
            .built
            .as_ref()
            .map_or(std::ptr::null(), |b| b.vp.as_ptr())
    })
}

#[no_mangle]
pub extern "C" fn cg_camera_eye_ptr() -> *const f32 {
    RT.with(|rt| {
        rt.borrow()
            .built
            .as_ref()
            .map_or(std::ptr::null(), |b| b.eye.as_ptr())
    })
}

#[no_mangle]
pub extern "C" fn cg_clear_color_ptr() -> *const f32 {
    RT.with(|rt| rt.borrow().clear_rgba.as_ptr())
}

/// Update hovered cell using pure `holon_draw::Frame::pick` at physical pixels `(px, py)`.
#[no_mangle]
pub extern "C" fn cg_pointer_move(px: f64, py: f64) {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        let picked = rt.built.as_ref().and_then(|b| b.pick_cell(px, py));
        if rt.app.hovered_cell != picked {
            rt.app.hovered_cell = picked;
            rt.app.ui_dirty = true;
        }
    });
}

/// Handle a click at physical pixels `(px, py)`.
#[no_mangle]
pub extern "C" fn cg_pointer_click(px: f64, py: f64) {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        let picked = rt.built.as_ref().and_then(|b| b.pick_cell(px, py));
        if let Some(idx) = picked {
            rt.app.handle_cell_click(idx);
        }
    });
}

#[no_mangle]
pub extern "C" fn cg_camera_orbit(dx: f64, dy: f64) {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        let cam = &mut rt.app.camera;
        cam.target_yaw -= dx * 0.0065;
        cam.target_pitch = (cam.target_pitch + dy * 0.0055).clamp(-1.42, 1.42);
    });
}

#[no_mangle]
pub extern "C" fn cg_camera_zoom(delta: f64) {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        let cam = &mut rt.app.camera;
        cam.target_dist = (cam.target_dist * (1.0 + delta * 0.0012)).clamp(5.2, 22.0);
    });
}

/// Dispatch a keyboard code string written into `in_buf[..len]`.
#[no_mangle]
pub extern "C" fn cg_key_down(len: u32) {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        if (len as usize) <= rt.in_buf.len() {
            if let Ok(code) = std::str::from_utf8(&rt.in_buf[..len as usize]) {
                let owned = code.to_string();
                rt.app.handle_key(&owned);
            }
        }
    });
}

/// Dispatch a JSON `UiAction` written into `in_buf[..len]`. Returns `1` on success.
#[no_mangle]
pub extern "C" fn cg_action(len: u32) -> u32 {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        if (len as usize) > rt.in_buf.len() {
            return 0;
        }
        match serde_json::from_slice::<UiAction>(&rt.in_buf[..len as usize]) {
            Ok(action) => rt.app.dispatch_action(action) as u32,
            Err(_) => 0,
        }
    })
}

/// Serialize `UiSnapshot` JSON into `out_buf` and return its byte length.
#[no_mangle]
pub extern "C" fn cg_ui_snapshot() -> u32 {
    RT.with(|rt| {
        let mut rt = rt.borrow_mut();
        rt.app.ui_dirty = false;
        let snap = rt.app.ui_snapshot();
        rt.out_buf = serde_json::to_vec(&snap).unwrap_or_default();
        rt.out_buf.len() as u32
    })
}

#[no_mangle]
pub extern "C" fn cg_ui_snapshot_ptr() -> *const u8 {
    RT.with(|rt| rt.borrow().out_buf.as_ptr())
}
