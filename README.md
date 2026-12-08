# CIRISGame

CIRISGame is a quiet four-player 3D abstract strategy game that plays out inside a luminous crystal lattice of glass marbles. It is a playable model of a core idea from [CIRIS](https://ciris.ai): **when a structure grows too big and collapses, the collapse can *create*, not just destroy.**

Play in your browser: **<https://cirisai.github.io/CIRISGame/>**

## The idea in one line

**Don't let any of your groups grow to seven.**

## What kind of game is this?

CIRISGame is a **4-player, perfect-information, 3D spatial anti-percolation (bounded-cluster) abstract strategy game** with **generative collapse** and a **cooperative optimum**:

- **3D volumetric abstract** *(cousin of Qubic, Pylos, and 3D Go)* — played on a 5×5×5 lattice of 125 cells with no center.
- **Anti-growth / threshold avoidance** *(cousin of 6 nimmt! and inverted Critical Mass)* — instead of growing the biggest cluster, you must keep every same-color group under seven.
- **Non-capturing commons packing** *(cousin of Blokus and Symple)* — there is no enemy capture. You share a finite 125-cell space and can only be hurt by your *own* over-concentration.
- **Generative collapse** — a group that hits seven doesn't vanish; it smoulders for one turn and disperses into surviving live pairs plus permanent green substrate scars that reshape the board for everyone.
- **Lowest-penalty scoring with a shared win (WILD / M-1)** — fewest dead cells wins, or if *all four* stewards finish at **0**, everyone wins together (*"The federation held."*).

## How to play

Four players — the **stewards** — each own one locked pigment:

- **Sienna** (`#D97757`, clay-orange)
- **Lapis** (`#6A9BCC`, blue)
- **Verdigris** (`#788C5D`, green)
- **Kaolin** (`#E8E6DC`, off-white, rendered with a crisp Ink ring)

On your turn you place one marble of your color on any empty cell:

- **Marbles connect.** Face-adjacent marbles of your color join into a mesh linked by glowing dual-layer gas tubes.
- **Seven collapses.** The moment one of your meshes reaches **seven** cells, it enters smouldering `TempDead` for one turn.
- **Choose the wreckage.** On your next turn, you lay out which crater cells become permanent green-mist `PermaDead` scars (at least the locked dispersal floor, with Algorithm A as a one-click default) and place your next marble.
- **Lowest perma-dead wins** — or **all four at zero** triggers the cooperative **M-1 WILD** ending.

## The board & seeing it

- **5×5×5 simple-cubic lattice (125 cells)**: interior cells have 6 face neighbors, faces have 5, edges have 4, corners have 3. Every empty cell is always a legal move.
- **Layer Slicer (`L` or top-left `☰ Slice`)**: peel horizontal tiers (`0–4`) upward with subtle perimeter rails so interior cells are always easy to read and click.
- **Cube ↔ Pincushion blend (`C — P` slider)**: smoothly fan out the middle layer to open sightlines into the core.
- **Multi-axis hover reticle & foresight**: hovering an empty cell projects X/Y/Z guides to the lattice edges, streams plasma inward, previews bonds that would form, and signals if placing there reaches atari (`6`, Verdigris ring) or collapse (`7`, coral ring).
- **Cardinal jewel signets (`1`–`4`, `R` recenter)**: four faceted double-pyramid beacons mark the steward seats; the active steward wears a glowing orbital ring.
- **Dark cosmos & Light `ciris.ai` themes**: switch anytime with the `● ○` pill in the top bar.

## Players, modes & URL routes

Configure any mix of **Human**, **Computer** (`Easy`, `Medium`, `Hard`, `Brutal`), and **Agent** seats in the 3-step setup wizard (with 29 languages including RTL support for Arabic, Persian, and Urdu, and strictly-local optional nicknames):

- **Default**: live Attract screensaver with a **Play Now** button.
- **`#screensaver`** (or `?mode=screensaver`): clean kiosk ambient mode.
- **`#d=YYYY-MM-DD`** (or `?d=YYYY-MM-DD`): deterministic daily puzzle with 3–15 pre-placed substrate scars.
- **`?mode=agent`**: exposes live `BoardView` JSON + `window.CIRISGame` (`getBoardView()`, `submitMove(i, j, k, dispersal)`).

## Architecture & building locally

CIRISGame is pure Rust — a deterministic `no_std + alloc` rules core ([`ciris-game-engine-core`](./crates/ciris-game-engine-core)) paired with a zero-dependency [`holon-draw`](https://github.com/CIRISAI/CIRISHolon) presentation crate ([`ciris-game-engine`](./crates/ciris-game-engine)) compiling to a **~214 KB gzipped** `wasm32-unknown-unknown` module with plain `extern "C"` exports (no `wasm-bindgen`). The browser host ([`web/`](./web)) selects **WebGPU** (`draw-webgpu.js`) when available and falls back seamlessly to **WebGL2 / WebGL1** (`draw.js`).

```bash
# Run all tests (core + holon-draw scene/picking/closure)
cargo test --workspace

# Build the browser wasm32 module
rustup target add wasm32-unknown-unknown
cargo build -p ciris-game-engine --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/ciris_game_engine.wasm web/ciris_game_engine.wasm

# Serve locally and open http://127.0.0.1:8080
python3 -m http.server 8080 --directory web
```

## Why

The "collapse is generative" framing comes from CIRIS's coherence-collapse analysis. Read [`MISSION.md`](./MISSION.md) for the deeper story and [`docs/DESIGN_BRIEF.md`](./docs/DESIGN_BRIEF.md) for the design specification.

## License and ethical use

CIRISGame is licensed under the **GNU AGPL-3.0** (see `LICENSE`). This project is intended
for **ethical use cases only**, as understood by the
[CIRIS Constitution](https://github.com/CIRISAI/CIRISConstitution). We state precisely how
that intention binds, because pretending a copyright license can carry it would be false:

- **The code license is pure AGPL-3.0, with no added restrictions.** The AGPL grants its
  freedoms without discrimination by field of use, and its terms (§7, §10) do not permit
  bolting an ethics clause onto it; a license modified to do so would no longer be the AGPL
  and would be incompatible with the ecosystem this project belongs to. The AGPL's network
  copyleft is itself the structural safeguard we rely on most: anyone operating a modified
  CIRISGame as a service must offer its source to that service's users.
- **The name is where the ethics gate is enforceable.** "CIRISGame" and the CIRIS marks
  (CIRIS is a trademark of CIRIS L3C) may be used only by deployments consistent with the
  CIRIS Constitution. Forks are welcome under the AGPL; calling an unethical deployment by
  this project's name is not.
- **The community is governed by the Constitution.** Contribution, maintainer support,
  partnership, and any commercial licensing beyond the AGPL are extended only to
  Constitution-aligned uses, at the maintainers' discretion.

If your use case needs a grant the AGPL does not give, the ethical-use review IS the
licensing conversation: contact the maintainers.

The license identifier is `AGPL-3.0-or-later`.
