// CIRISGame browser host — pure Rust wasm + CIRISHolon `holon-draw`.
//
// Auto-selects WebGPU (`./holon/draw-webgpu.js`) when available and falls back
// cleanly to WebGL2 / WebGL1 (`./holon/draw.js`). Zero bundler, zero wasm-bindgen.

import { createDrawer, INSTANCE_BYTES, PARAMS_NEUTRAL } from './holon/draw.js';
import { createDrawerWebGPU } from './holon/draw-webgpu.js';

const FLAG_SCREEN = 1 << 0;
const FLAG_ADDITIVE = 1 << 1;
const FLAG_NO_SHADOW = 1 << 2;

const LIGHT_DIR = [0.42, -0.58, 0.70];
const enc = new TextEncoder();
const dec = new TextDecoder();

const canvas = document.getElementById('holon-canvas');
const topbarEl = document.getElementById('topbar');
const bottomBarEl = document.getElementById('bottom-bar');
const centerOverlayEl = document.getElementById('center-overlay');
const agentPanelEl = document.getElementById('agent-panel');
const ariaLiveEl = document.getElementById('aria-live');

let dpr = Math.min(window.devicePixelRatio || 1, 2);
let backendKind = 'webgl2';
let gl = null;
let gpuCtx = null;
let drawer = null;
let wasm = null;
let lastSnap = null;

// ── 1. Detect launch mode from URL (?mode=agent, #screensaver, #d=YYYY-MM-DD) ──
function parseLaunchParams() {
  const qs = new URLSearchParams(window.location.search);
  const hash = window.location.hash || '';
  const isAgent = qs.get('mode') === 'agent' || hash.includes('mode=agent');
  const isScreensaver = qs.get('mode') === 'screensaver' || hash.includes('screensaver');
  let dailyDate = qs.get('d') || '';
  if (!dailyDate) {
    const m = hash.match(/d=(\d{4}-\d{2}-\d{2})/);
    if (m) dailyDate = m[1];
  }
  const modeFlags = (isAgent ? 1 : 0) | (isScreensaver ? 2 : 0);
  return { modeFlags, dailyDate };
}

// ── 2. Initialize holon-draw backend (WebGPU primary, WebGL2/1 fallback) ──
async function initRenderer() {
  // Try WebGPU first unless ?renderer=webgl2 is explicitly requested.
  const qs = new URLSearchParams(window.location.search);
  const forceWebGL = qs.get('renderer') === 'webgl2' || qs.get('renderer') === 'webgl';

  if (!forceWebGL && navigator.gpu) {
    try {
      const adapter = await navigator.gpu.requestAdapter();
      if (adapter) {
        const device = await adapter.requestDevice();
        const ctx = canvas.getContext('webgpu');
        const format = navigator.gpu.getPreferredCanvasFormat();
        if (ctx) {
          ctx.configure({ device, format, alphaMode: 'opaque' });
          drawer = createDrawerWebGPU(device, {
            format,
            sphereSegments: 24,
            rodSides: 18,
          });
          gpuCtx = ctx;
          backendKind = 'webgpu';
          return;
        }
      }
    } catch (_) {
      // Fall through seamlessly to WebGL2/1.
    }
  }

  gl = canvas.getContext('webgl2', { antialias: true, alpha: false }) ||
       canvas.getContext('webgl', { antialias: true, alpha: false });
  if (!gl) {
    centerOverlayEl.innerHTML = `<div class="card pointer"><h2 class="title-serif">Graphics unavailable</h2><p class="subtitle">CIRISGame needs WebGPU or WebGL to draw the 3D lattice.</p></div>`;
    throw new Error('Neither WebGPU nor WebGL is available');
  }
  drawer = createDrawer(gl, { sphereSegments: 24, rodSides: 18 });
  backendKind = gl instanceof WebGL2RenderingContext ? 'webgl2' : 'webgl1';
}

// ── 3. Load plain extern "C" Rust wasm module ──
async function loadWasm() {
  const url = './ciris_game_engine.wasm';
  let result;
  try {
    result = await WebAssembly.instantiateStreaming(fetch(url), {});
  } catch (_) {
    const resp = await fetch(url);
    const bytes = await resp.arrayBuffer();
    result = await WebAssembly.instantiate(bytes, {});
  }
  wasm = result.instance.exports;
}

function writeInBuf(str) {
  const bytes = enc.encode(str);
  const ptr = wasm.cg_alloc_in(bytes.length);
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  return bytes.length;
}

function sendAction(obj) {
  const len = writeInBuf(JSON.stringify(obj));
  wasm.cg_action(len);
  syncUi(true);
}

function readSnapshot() {
  const len = wasm.cg_ui_snapshot();
  const ptr = wasm.cg_ui_snapshot_ptr();
  const bytes = new Uint8Array(wasm.memory.buffer, ptr, len);
  return JSON.parse(dec.decode(bytes));
}

// ── 4. Resize handling ──
function resize() {
  dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(320, window.innerWidth);
  const h = Math.max(240, window.innerHeight);
  canvas.width = Math.round(w * dpr);
  canvas.height = Math.round(h * dpr);
  if (wasm) wasm.cg_resize(w, h, dpr);
}
window.addEventListener('resize', resize);

// ── 5. Pointer, wheel, touch, and keyboard controls ──
let pointerDown = false;
let pointerMoved = false;
let startX = 0, startY = 0;
let lastX = 0, lastY = 0;
let pinchDist = 0;
const activePointers = new Map();

function canvasPixelCoords(clientX, clientY) {
  const rect = canvas.getBoundingClientRect();
  return [(clientX - rect.left) * dpr, (clientY - rect.top) * dpr];
}

canvas.addEventListener('pointerdown', (e) => {
  activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  canvas.setPointerCapture(e.pointerId);
  if (activePointers.size === 1) {
    pointerDown = true;
    pointerMoved = false;
    startX = lastX = e.clientX;
    startY = lastY = e.clientY;
  } else if (activePointers.size === 2) {
    const [a, b] = [...activePointers.values()];
    pinchDist = Math.hypot(a.x - b.x, a.y - b.y);
  }
});

canvas.addEventListener('pointermove', (e) => {
  if (!wasm) return;
  if (activePointers.has(e.pointerId)) {
    activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  }
  if (activePointers.size === 2) {
    const [a, b] = [...activePointers.values()];
    const d = Math.hypot(a.x - b.x, a.y - b.y);
    if (pinchDist > 0) wasm.cg_camera_zoom((pinchDist - d) * 4.0);
    pinchDist = d;
    pointerMoved = true;
    return;
  }
  if (pointerDown) {
    const dx = e.clientX - lastX;
    const dy = e.clientY - lastY;
    if (Math.hypot(e.clientX - startX, e.clientY - startY) > 5) {
      pointerMoved = true;
    }
    if (pointerMoved) {
      wasm.cg_camera_orbit(dx, dy);
    }
    lastX = e.clientX;
    lastY = e.clientY;
  } else {
    const [px, py] = canvasPixelCoords(e.clientX, e.clientY);
    wasm.cg_pointer_move(px, py);
  }
});

canvas.addEventListener('pointerup', (e) => {
  activePointers.delete(e.pointerId);
  if (pointerDown && !pointerMoved && activePointers.size === 0 && wasm) {
    const [px, py] = canvasPixelCoords(e.clientX, e.clientY);
    wasm.cg_pointer_click(px, py);
    syncUi(true);
  }
  if (activePointers.size === 0) {
    pointerDown = false;
    pinchDist = 0;
  }
});

canvas.addEventListener('pointercancel', (e) => {
  activePointers.delete(e.pointerId);
  if (activePointers.size === 0) pointerDown = false;
});

canvas.addEventListener('wheel', (e) => {
  if (!wasm) return;
  e.preventDefault();
  wasm.cg_camera_zoom(e.deltaY);
}, { passive: false });

window.addEventListener('keydown', (e) => {
  if (!wasm) return;
  if (e.target && (e.target.tagName === 'INPUT' || e.target.tagName === 'TEXTAREA' || e.target.tagName === 'SELECT')) {
    if (e.code !== 'Escape') return;
  }
  const len = writeInBuf(e.code);
  wasm.cg_key_down(len);
  syncUi(true);
});

// ── 6. UI Rendering (driven 100% by Rust UiSnapshot) ──
function esc(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'
  }[c]));
}

function stewardDisplayName(snap, slot) {
  const nick = (snap.roster.slots[slot].nickname || '').trim();
  return nick || snap.steward_pigments[slot];
}

function dotHtml(snap, slot) {
  const cls = slot === 3 ? 'dot kaolin' : 'dot';
  return `<span class="${cls}" style="background:${snap.steward_hex[slot]}"></span>`;
}

function syncUi(force = false) {
  if (!wasm) return;
  const snap = readSnapshot();
  lastSnap = snap;

  // Apply theme, contrast, text scale, and RTL direction.
  document.body.classList.toggle('light', !snap.view.dark_theme);
  document.body.classList.toggle('high-contrast', !!snap.view.high_contrast);
  document.body.classList.remove('text-small', 'text-normal', 'text-large');
  document.body.classList.add(`text-${snap.view.text_scale}`);
  document.documentElement.dir = snap.rtl ? 'rtl' : 'ltr';
  document.documentElement.lang = snap.lang;

  // Cursor hint when hovering a placeable cell.
  canvas.classList.toggle('can-place', snap.screen === 'playing' && snap.current_is_human && !!snap.hovered_coord);

  // Unified ARIA-live announcement.
  if (snap.announcement && ariaLiveEl.textContent !== snap.announcement) {
    ariaLiveEl.textContent = snap.announcement;
  }

  // Kiosk screensaver: clean ambient board, no UI chrome.
  if (snap.kiosk_screensaver && snap.screen === 'attract') {
    topbarEl.innerHTML = '';
    bottomBarEl.innerHTML = '';
    centerOverlayEl.innerHTML = '';
    agentPanelEl.classList.add('hidden');
    return;
  }

  renderTopbar(snap);
  renderBottomBar(snap);
  renderCenterOverlay(snap);
  renderAgentPanel(snap);
}

function renderTopbar(snap) {
  const sliceLabel = snap.slicer_state === 0 ? 'Slice' : `Slice ${snap.slicer_state}/4`;
  const leftControls = `
    <div class="controls-row pointer">
      <button class="icon-btn" id="btn-slicer" title="Peel horizontal layers (L)">☰ ${sliceLabel}</button>
      <div class="pill" title="Cube ↔ Pincushion topology">
        <span style="font-size:0.78em;color:var(--muted)">C</span>
        <input type="range" id="topo-slider" min="0" max="1" step="0.01" value="${snap.topo_blend.toFixed(2)}" aria-label="Topology blend" />
        <span style="font-size:0.78em;color:var(--muted)">P</span>
      </div>
      <button class="icon-btn" id="btn-recenter" title="Recenter camera (R)">⌖</button>
      <button class="icon-btn theme-pill" id="btn-theme" title="Toggle dark/light theme" aria-label="Toggle theme">
        <span class="theme-dot ${snap.view.dark_theme ? 'filled' : ''}"></span>
        <span class="theme-dot ${snap.view.dark_theme ? '' : 'filled'}"></span>
      </button>
      ${snap.screen === 'playing' ? `<button class="icon-btn" id="btn-setup-open">⚙ Setup</button>` : ''}
    </div>
  `;

  let rightSide = '';
  if (snap.screen === 'playing' || snap.screen === 'endgame') {
    const chips = [0, 1, 2, 3].map((slot) => {
      const active = snap.screen === 'playing' && snap.current_slot === slot ? 'active' : '';
      return `<button class="score-chip ${active}" data-face-slot="${slot}" title="View from ${esc(snap.steward_pigments[slot])}'s seat (${slot + 1})">
        ${dotHtml(snap, slot)}
        <span>${esc(stewardDisplayName(snap, slot))}</span>
        <span class="score-num">${snap.scores[slot]}</span>
      </button>`;
    }).join('');
    rightSide = `<div class="scores-strip pointer">${chips}</div>`;
  } else {
    const opts = snap.langs.map((l) =>
      `<option value="${l.code}" ${l.code === snap.lang ? 'selected' : ''}>${esc(l.endonym)} (${esc(l.english)})</option>`
    ).join('');
    rightSide = `
      <div class="controls-row pointer">
        <span class="backend-badge">${backendKind}</span>
        <select id="lang-quick" aria-label="Language">${opts}</select>
      </div>
    `;
  }

  topbarEl.innerHTML = leftControls + rightSide;

  document.getElementById('btn-slicer')?.addEventListener('click', () => sendAction({ type: 'cycle_slicer' }));
  document.getElementById('topo-slider')?.addEventListener('input', (e) => {
    sendAction({ type: 'set_topo_blend', blend: parseFloat(e.target.value) });
  });
  document.getElementById('btn-recenter')?.addEventListener('click', () => sendAction({ type: 'recenter' }));
  document.getElementById('btn-theme')?.addEventListener('click', () => sendAction({ type: 'toggle_theme' }));
  document.getElementById('btn-setup-open')?.addEventListener('click', () => sendAction({ type: 'open_setup' }));
  document.getElementById('lang-quick')?.addEventListener('change', (e) => {
    sendAction({ type: 'set_lang', code: e.target.value });
  });
  topbarEl.querySelectorAll('[data-face-slot]').forEach((btn) => {
    btn.addEventListener('click', () => sendAction({ type: 'face_steward', slot: Number(btn.dataset.faceSlot) }));
  });
}

function renderBottomBar(snap) {
  if (snap.screen === 'attract') {
    const today = new Date().toISOString().slice(0, 10);
    bottomBarEl.innerHTML = `
      <div class="pill pointer" style="gap:14px;padding:10px 20px;">
        <span class="eyebrow">CIRIS · NO CENTER</span>
        <span style="font-family:var(--font-serif);font-size:1.12em;">CIRISGame</span>
        <span style="color:var(--muted);font-size:0.88em;">${esc(snap.strings.caption_rule)}</span>
      </div>
      <div class="controls-row pointer">
        <button class="primary" id="btn-play-now">${esc(snap.strings.play_now)}</button>
        <button id="btn-how-to-play">Rule</button>
        <button id="btn-daily" data-date="${today}">Daily · ${today}</button>
      </div>
    `;
    document.getElementById('btn-play-now')?.addEventListener('click', () => sendAction({ type: 'open_setup' }));
    document.getElementById('btn-how-to-play')?.addEventListener('click', () => sendAction({ type: 'open_intro' }));
    document.getElementById('btn-daily')?.addEventListener('click', (e) => {
      sendAction({ type: 'set_daily_date', date: e.currentTarget.dataset.date });
    });
    return;
  }

  if (snap.screen === 'playing') {
    let rebuildHtml = '';
    if (snap.rebuild.active) {
      const sel = snap.rebuild.selected.length;
      const status = snap.rebuild.valid ? 'Ready — click an empty orb to place' : `Pick at least ${snap.rebuild.floor} crater cells`;
      rebuildHtml = `
        <div class="rebuild-bar pointer">
          <span><strong>Crater dispersal</strong> (${snap.rebuild.crater_size} cells · perma-dead ${sel}/${snap.rebuild.floor}) — ${status}</span>
          <button id="btn-auto-rebuild">Auto (Algorithm A)</button>
          ${snap.rebuild.endgame_only && snap.rebuild.valid ? `<button class="primary" id="btn-confirm-endgame">Confirm</button>` : ''}
        </div>
      `;
    }

    const name = stewardDisplayName(snap, snap.current_slot);
    const verb = snap.current_is_human
      ? (snap.rebuild.active ? 'lay out crater & place' : 'your move')
      : (snap.current_is_agent ? 'awaiting agent' : 'thinking…');
    const hoverStr = snap.hovered_coord
      ? `<span style="font-family:var(--font-mono);font-size:0.82em;color:var(--muted)">(${snap.hovered_coord.i},${snap.hovered_coord.j},${snap.hovered_coord.k})</span>`
      : '';

    bottomBarEl.innerHTML = `
      ${rebuildHtml}
      <div class="pill pointer">
        ${dotHtml(snap, snap.current_slot)}
        <strong>${esc(name)}</strong>
        <span style="color:var(--muted)">— ${verb}</span>
        ${hoverStr}
        <span style="font-family:var(--font-mono);font-size:0.8em;color:var(--muted)">· ${snap.total_cells - snap.empty_count}/${snap.total_cells}</span>
      </div>
    `;

    document.getElementById('btn-auto-rebuild')?.addEventListener('click', () => sendAction({ type: 'auto_rebuild' }));
    document.getElementById('btn-confirm-endgame')?.addEventListener('click', () => sendAction({ type: 'confirm_endgame_rebuild' }));
    return;
  }

  bottomBarEl.innerHTML = '';
}

function renderCenterOverlay(snap) {
  if (snap.screen === 'intro') {
    const idx = snap.intro_step;
    centerOverlayEl.innerHTML = `
      <div class="card pointer">
        <div style="font-size:0.8em;color:var(--muted);margin-bottom:6px;">${esc(snap.strings.intro_tagline)} · ${idx + 1}/3</div>
        <h2 class="title-serif">${esc(snap.strings.intro_titles[idx])}</h2>
        <p class="subtitle">${esc(snap.strings.intro_bodies[idx])}</p>
        <div class="card-actions">
          <div class="controls-row">
            ${idx > 0 ? `<button id="intro-back">${esc(snap.strings.intro_back)}</button>` : `<button id="intro-skip">${esc(snap.strings.intro_skip)}</button>`}
          </div>
          <div class="controls-row">
            ${idx < 2
              ? `<button class="primary" id="intro-next">${esc(snap.strings.intro_next)}</button>`
              : `<button class="primary" id="intro-play">${esc(snap.strings.intro_play)}</button>`}
          </div>
        </div>
      </div>
    `;
    document.getElementById('intro-back')?.addEventListener('click', () => sendAction({ type: 'intro_step', step: idx - 1 }));
    document.getElementById('intro-next')?.addEventListener('click', () => sendAction({ type: 'intro_step', step: idx + 1 }));
    document.getElementById('intro-skip')?.addEventListener('click', () => sendAction({ type: 'open_setup' }));
    document.getElementById('intro-play')?.addEventListener('click', () => sendAction({ type: 'open_setup' }));
    return;
  }

  if (snap.screen === 'setup') {
    const step = snap.wizard_step;
    const stepper = `
      <div class="stepper">
        <div class="step-pill ${step === 0 ? 'active' : ''}" data-wstep="0">1. ${esc(snap.strings.wizard_step_players)}</div>
        <div class="step-pill ${step === 1 ? 'active' : ''}" data-wstep="1">2. ${esc(snap.strings.wizard_step_view)}</div>
        <div class="step-pill ${step === 2 ? 'active' : ''}" data-wstep="2">3. ${esc(snap.strings.wizard_step_language)}</div>
      </div>
    `;

    let body = '';
    if (step === 0) {
      const rows = [0, 1, 2, 3].map((slot) => {
        const cfg = snap.roster.slots[slot];
        const diffSel = cfg.kind === 'computer' ? `
          <select data-diff-slot="${slot}" aria-label="Difficulty">
            <option value="Easy" ${cfg.difficulty === 'Easy' ? 'selected' : ''}>${esc(snap.strings.diff_easy)}</option>
            <option value="Medium" ${cfg.difficulty === 'Medium' ? 'selected' : ''}>${esc(snap.strings.diff_medium)}</option>
            <option value="Hard" ${cfg.difficulty === 'Hard' ? 'selected' : ''}>${esc(snap.strings.diff_hard)}</option>
            <option value="Brutal" ${cfg.difficulty === 'Brutal' ? 'selected' : ''}>${esc(snap.strings.diff_brutal)}</option>
          </select>
        ` : `<input type="text" data-nick-slot="${slot}" placeholder="Local name (optional)" value="${esc(cfg.nickname)}" maxlength="24" />`;

        return `
          <div class="slot-row">
            <div class="slot-name">${dotHtml(snap, slot)}<span>${esc(snap.steward_pigments[slot])}</span></div>
            <div class="seg">
              <button class="${cfg.kind === 'human' ? 'active' : ''}" data-kind-slot="${slot}" data-kind="human">${esc(snap.strings.player_human)}</button>
              <button class="${cfg.kind === 'computer' ? 'active' : ''}" data-kind-slot="${slot}" data-kind="computer">${esc(snap.strings.player_computer)}</button>
              <button class="${cfg.kind === 'agent' ? 'active' : ''}" data-kind-slot="${slot}" data-kind="agent">${esc(snap.strings.player_agent)}</button>
            </div>
            <div style="min-width:128px">${diffSel}</div>
          </div>
        `;
      }).join('');
      body = `<div class="slot-grid">${rows}</div>`;
    } else if (step === 1) {
      const v = snap.view;
      if (snap.mode === 'agent') {
        body = `
          <div class="a11y-list">
            <div class="a11y-row">
              <span>BoardView format</span>
              <select id="agent-format">
                <option value="json" ${v.agent_format === 'json' ? 'selected' : ''}>JSON</option>
                <option value="ascii" ${v.agent_format === 'ascii' ? 'selected' : ''}>ASCII</option>
                <option value="png" ${v.agent_format === 'png' ? 'selected' : ''}>PNG</option>
              </select>
            </div>
            <div class="a11y-row">
              <span>${esc(snap.strings.a11y_reduced_motion)}</span>
              <button data-toggle="reduced_motion">${v.reduced_motion ? 'On' : 'Off'}</button>
            </div>
          </div>
        `;
      } else {
        body = `
          <div class="a11y-list">
            <div class="a11y-row"><span>${esc(snap.strings.a11y_reduced_motion)}</span><button data-toggle="reduced_motion">${v.reduced_motion ? 'On' : 'Off'}</button></div>
            <div class="a11y-row"><span>${esc(snap.strings.a11y_high_contrast)}</span><button data-toggle="high_contrast">${v.high_contrast ? 'On' : 'Off'}</button></div>
            <div class="a11y-row"><span>${esc(snap.strings.a11y_flat_view)}</span><button data-toggle="flat_view">${v.flat_view ? 'On' : 'Off'}</button></div>
            <div class="a11y-row"><span>${esc(snap.strings.a11y_captions)}</span><button data-toggle="captions">${v.captions ? 'On' : 'Off'}</button></div>
            <div class="a11y-row">
              <span>${esc(snap.strings.a11y_text_size)}</span>
              <div class="seg">
                <button class="${v.text_scale === 'small' ? 'active' : ''}" data-tscale="small">S</button>
                <button class="${v.text_scale === 'normal' ? 'active' : ''}" data-tscale="normal">M</button>
                <button class="${v.text_scale === 'large' ? 'active' : ''}" data-tscale="large">L</button>
              </div>
            </div>
          </div>
        `;
      }
    } else {
      const btns = snap.langs.map((l) => `
        <button class="lang-btn ${l.code === snap.lang ? 'active' : ''}" data-lang="${l.code}">
          <span>${esc(l.endonym)}</span>
          <small>${esc(l.english)}</small>
        </button>
      `).join('');
      body = `<div class="lang-grid">${btns}</div>`;
    }

    centerOverlayEl.innerHTML = `
      <div class="card pointer">
        <h2 class="title-serif">${esc(snap.strings.wizard_title)}</h2>
        ${stepper}
        ${body}
        <div class="card-actions">
          <div class="controls-row">
            ${step > 0
              ? `<button id="wiz-back">${esc(snap.strings.wizard_back)}</button>`
              : `<button id="wiz-attract">Attract</button>`}
          </div>
          <div class="controls-row">
            ${step < 2 ? `<button id="wiz-next">${esc(snap.strings.wizard_next)}</button>` : ''}
            <button class="primary" id="wiz-start">${esc(snap.strings.wizard_start)}</button>
          </div>
        </div>
      </div>
    `;

    centerOverlayEl.querySelectorAll('[data-wstep]').forEach((el) => {
      el.addEventListener('click', () => sendAction({ type: 'wizard_step', step: Number(el.dataset.wstep) }));
    });
    centerOverlayEl.querySelectorAll('[data-kind-slot]').forEach((btn) => {
      btn.addEventListener('click', () => sendAction({
        type: 'set_slot',
        slot: Number(btn.dataset.kindSlot),
        kind: btn.dataset.kind,
      }));
    });
    centerOverlayEl.querySelectorAll('[data-diff-slot]').forEach((sel) => {
      sel.addEventListener('change', () => sendAction({
        type: 'set_slot',
        slot: Number(sel.dataset.diffSlot),
        difficulty: sel.value,
      }));
    });
    centerOverlayEl.querySelectorAll('[data-nick-slot]').forEach((inp) => {
      inp.addEventListener('change', () => sendAction({
        type: 'set_slot',
        slot: Number(inp.dataset.nickSlot),
        nickname: inp.value,
      }));
    });
    centerOverlayEl.querySelectorAll('[data-toggle]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const key = btn.dataset.toggle;
        sendAction({ type: 'set_view_config', [key]: !snap.view[key] });
      });
    });
    centerOverlayEl.querySelectorAll('[data-tscale]').forEach((btn) => {
      btn.addEventListener('click', () => sendAction({ type: 'set_view_config', text_scale: btn.dataset.tscale }));
    });
    document.getElementById('agent-format')?.addEventListener('change', (e) => {
      sendAction({ type: 'set_view_config', agent_format: e.target.value });
    });
    centerOverlayEl.querySelectorAll('[data-lang]').forEach((btn) => {
      btn.addEventListener('click', () => sendAction({ type: 'set_lang', code: btn.dataset.lang }));
    });
    document.getElementById('wiz-back')?.addEventListener('click', () => sendAction({ type: 'wizard_step', step: step - 1 }));
    document.getElementById('wiz-next')?.addEventListener('click', () => sendAction({ type: 'wizard_step', step: step + 1 }));
    document.getElementById('wiz-attract')?.addEventListener('click', () => sendAction({ type: 'back_to_attract' }));
    document.getElementById('wiz-start')?.addEventListener('click', () => sendAction({ type: 'start_game' }));
    return;
  }

  if (snap.screen === 'endgame' && snap.outcome) {
    const out = snap.outcome;
    const minScore = Math.min(...out.permadead);
    const rows = [0, 1, 2, 3].map((slot) => {
      const winner = out.permadead[slot] === minScore;
      return `
        <div class="slot-row" style="grid-template-columns: 1fr auto; ${winner ? 'border-color:var(--accent);' : ''}">
          <div class="slot-name">${dotHtml(snap, slot)}<span>${esc(stewardDisplayName(snap, slot))}</span></div>
          <span class="score-num">${out.permadead[slot]} perma-dead</span>
        </div>
      `;
    }).join('');

    centerOverlayEl.innerHTML = `
      <div class="card pointer">
        ${out.all_survivors
          ? `<h2 class="wild-banner">${esc(snap.strings.end_federation_held)}</h2><p class="subtitle">WILD — M-1 cooperative ending. All four stewards reached zero perma-dead.</p>`
          : `<h2 class="title-serif">Game complete</h2><p class="subtitle">${snap.turn} turns · lowest perma-dead wins.</p>`}
        <div class="slot-grid">${rows}</div>
        <div class="card-actions">
          <button id="end-attract">Attract</button>
          <div class="controls-row">
            <button id="end-setup">Setup</button>
            <button class="primary" id="end-again">${esc(snap.strings.end_new_game)}</button>
          </div>
        </div>
      </div>
    `;
    document.getElementById('end-attract')?.addEventListener('click', () => sendAction({ type: 'back_to_attract' }));
    document.getElementById('end-setup')?.addEventListener('click', () => sendAction({ type: 'open_setup' }));
    document.getElementById('end-again')?.addEventListener('click', () => sendAction({ type: 'play_again' }));
    return;
  }

  centerOverlayEl.innerHTML = '';
}

function renderAgentPanel(snap) {
  if (snap.screen === 'playing' && snap.board_view_json) {
    agentPanelEl.classList.remove('hidden');
    agentPanelEl.innerHTML = `
      <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;">
        <strong>BoardView (${esc(snap.current_pigment)})</strong>
        <button id="btn-copy-bv" style="padding:3px 8px;font-size:0.9em;">Copy JSON</button>
      </div>
      <pre>${esc(snap.board_view_json.slice(0, 1200))}${snap.board_view_json.length > 1200 ? '…' : ''}</pre>
    `;
    document.getElementById('btn-copy-bv')?.addEventListener('click', () => {
      navigator.clipboard?.writeText(snap.board_view_json);
    });
  } else {
    agentPanelEl.classList.add('hidden');
  }
}

// ── 7. Expose clean programmatic Agent API on window.CIRISGame ──
window.CIRISGame = {
  getState: () => lastSnap,
  getBoardView: () => lastSnap?.board_view_json ? JSON.parse(lastSnap.board_view_json) : null,
  submitMove: (i, j, k, dispersal = null) => sendAction({ type: 'agent_move', i, j, k, dispersal }),
  action: (obj) => sendAction(obj),
};

// ── 8. Main Animation Loop ──
let lastMs = performance.now();

function frame(nowMs) {
  const dt = Math.min(0.1, Math.max(0, (nowMs - lastMs) / 1000));
  lastMs = nowMs;

  const uiDirty = wasm.cg_tick(dt);
  if (uiDirty) syncUi();

  const mem = wasm.memory.buffer;
  const vpPtr = wasm.cg_camera_vp_ptr();
  const eyePtr = wasm.cg_camera_eye_ptr();
  const clearPtr = wasm.cg_clear_color_ptr();

  const vp = new Float32Array(mem, vpPtr, 16);
  const eye = new Float32Array(mem, eyePtr, 4);
  const bg = new Float32Array(mem, clearPtr, 4);

  const count = wasm.cg_batch_count();
  const batches = [];
  for (let i = 0; i < count; i++) {
    const kind = wasm.cg_batch_kind(i);
    const flags = wasm.cg_batch_flags(i);
    const ptr = wasm.cg_batch_ptr(i);
    const len = wasm.cg_batch_len(i);
    const offPtr = wasm.cg_batch_offset_ptr(i);
    const off = new Float32Array(mem, offPtr, 3);
    const batch = {
      kind,
      count: (len / INSTANCE_BYTES) | 0,
      bytes: new Uint8Array(mem, ptr, len),
      offset: [off[0], off[1], off[2]],
      params: PARAMS_NEUTRAL,
      screen: (flags & FLAG_SCREEN) !== 0,
      castShadow: (flags & FLAG_NO_SHADOW) === 0,
    };
    if ((flags & FLAG_ADDITIVE) !== 0) {
      batch.blend = 'add';
    }
    batches.push(batch);
  }

  const W = canvas.width;
  const H = canvas.height;
  const opts = {
    light: LIGHT_DIR,
    eye: [eye[0], eye[1], eye[2], 1],
    viewport: [0, 0, W, H],
    depthTest: true,
    phase: nowMs * 0.001,
  };

  if (backendKind === 'webgpu') {
    opts.target = gpuCtx.getCurrentTexture();
    opts.clear = [bg[0], bg[1], bg[2], 1.0];
    drawer.draw(batches, vp, opts);
  } else {
    gl.viewport(0, 0, W, H);
    gl.clearColor(bg[0], bg[1], bg[2], 1.0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    drawer.draw(batches, vp, opts);
  }

  requestAnimationFrame(frame);
}

// ── Boot ──
(async () => {
  resize();
  await Promise.all([initRenderer(), loadWasm()]);
  const { modeFlags, dailyDate } = parseLaunchParams();
  const dailyLen = dailyDate ? writeInBuf(dailyDate) : 0;
  wasm.cg_init(window.innerWidth, window.innerHeight, dpr, modeFlags, dailyLen);

  // Honor prefers-reduced-motion (CLAUDE.md locked list: auto-mute + reduced motion).
  if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) {
    sendAction({ type: 'set_view_config', reduced_motion: true, audio_mute: true });
  }

  // Optional URL view parameters (?theme=light, ?slice=2, ?blend=1, ?screen=setup|intro).
  const qs = new URLSearchParams(window.location.search);
  if (qs.get('theme') === 'light') sendAction({ type: 'toggle_theme' });
  if (qs.has('slice')) sendAction({ type: 'set_slicer', state: Number(qs.get('slice')) || 0 });
  if (qs.has('blend')) sendAction({ type: 'set_topo_blend', blend: parseFloat(qs.get('blend')) || 0 });
  if (qs.get('screen') === 'setup') sendAction({ type: 'open_setup' });
  if (qs.get('screen') === 'intro') sendAction({ type: 'open_intro' });

  syncUi(true);
  requestAnimationFrame(frame);
})();
