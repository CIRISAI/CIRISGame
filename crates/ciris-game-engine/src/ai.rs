//! Deterministic multi-difficulty AI player (`Easy`, `Medium`, `Hard`, `Brutal`).
//!
//! Uses a seeded `ChaCha8Rng` separate from `GameState`'s internal RNG so every
//! game replays bit-identically. Handles endgame rebuild-only turns cleanly when
//! `empty_count() == 0` so every game closes.

use std::collections::BTreeSet;

use ciris_game_engine_core::{
    Board, CellState, Coord, Difficulty, GameState, Move, Steward, ATARI_SIZE, COLLAPSE_THRESHOLD,
};
use rand_chacha::ChaCha8Rng;
use rand_core::RngCore;

/// Choose and return the next move for the current steward at `difficulty`.
/// Always returns a legal `Move`, including an endgame rebuild-only turn when
/// the board has zero empty cells left.
pub fn choose_move(gs: &GameState, difficulty: Difficulty, rng: &mut ChaCha8Rng) -> Move {
    let legal = gs.current_legal_moves();
    if legal.is_empty() {
        // Endgame saturation with a pending crater: placement coord is ignored.
        return Move::place(Coord::new(0, 0, 0));
    }

    let steward = gs.current_steward();
    match difficulty {
        Difficulty::Easy => choose_easy(&gs.board, steward, &legal, rng),
        Difficulty::Medium => choose_scored(&gs.board, steward, &legal, rng, 1),
        Difficulty::Hard => choose_scored(&gs.board, steward, &legal, rng, 2),
        Difficulty::Brutal => choose_scored(&gs.board, steward, &legal, rng, 3),
    }
}

/// Easy: uniformly random among non-collapsing legal moves; falls back to any
/// legal move if every cell collapses.
fn choose_easy(board: &Board, steward: Steward, legal: &[Coord], rng: &mut ChaCha8Rng) -> Move {
    let safe: Vec<Coord> = legal
        .iter()
        .copied()
        .filter(|&c| {
            board
                .index(c)
                .is_some_and(|idx| placed_mesh_size(board, steward, idx) < COLLAPSE_THRESHOLD)
        })
        .collect();
    let pool = if safe.is_empty() { legal } else { &safe };
    let pick = (rng.next_u32() as usize) % pool.len();
    Move::place(pool[pick])
}

/// Heuristic scorer for Medium / Hard / Brutal:
/// - Strongly avoids self-collapse (`|M| >= 7`), preferring smaller collapse size if forced.
/// - Avoids entering atari (`|M| == 6`) unless necessary.
/// - Rewards blocking/splitting opponent meshes near atari (occupying cells adjacent
///   to large opponent meshes denies them safe expansion).
/// - Rewards balanced mid-size meshes (size 2..=4) and slight center/interior presence.
fn choose_scored(
    board: &Board,
    steward: Steward,
    legal: &[Coord],
    rng: &mut ChaCha8Rng,
    level: u8,
) -> Move {
    let mut best_score = i32::MIN;
    let mut best: Vec<Coord> = Vec::new();
    let half = (board.n as i32 - 1) / 2;

    for &c in legal {
        let Some(idx) = board.index(c) else {
            continue;
        };
        let mesh_size = placed_mesh_size(board, steward, idx);
        let mut score: i32 = 0;

        if mesh_size >= COLLAPSE_THRESHOLD {
            // Heavy penalty for collapsing; if forced, prefer smaller collapse (less perma-dead).
            score -= 10_000 + (mesh_size as i32) * 200;
        } else if mesh_size == ATARI_SIZE {
            // Entering atari is risky.
            score -= if level >= 2 { 450 } else { 220 };
        } else {
            // Healthy mesh sizes (1..=5); prefer 2..=4 to keep flexibility.
            score += match mesh_size {
                1 => 20,
                2 => 55,
                3 => 70,
                4 => 45,
                5 => -40,
                _ => 0,
            };
        }

        // Count adjacent enemy meshes & open liberties for tactical blocking.
        let mut enemy_pressure = 0i32;
        let mut empty_nbs = 0i32;
        for nb in board.neighbors(idx) {
            match board.get(nb) {
                CellState::Empty => empty_nbs += 1,
                CellState::Live(other) if other != steward => {
                    let opp_sz = board.mesh_containing(nb).len() as i32;
                    if opp_sz >= 5 {
                        enemy_pressure += 40 * (level as i32);
                    } else if opp_sz >= 3 {
                        enemy_pressure += 15 * (level as i32);
                    }
                }
                _ => {}
            }
        }
        score += enemy_pressure;

        // Higher levels value breathing room (empty neighbors) and interior position.
        if level >= 2 {
            score += empty_nbs * 12;
            let dist =
                (c.i as i32 - half).abs() + (c.j as i32 - half).abs() + (c.k as i32 - half).abs();
            score -= dist * 6;
        }

        // Medium adds small noise so it plays varied, human-like moves.
        if level == 1 {
            score += (rng.next_u32() % 45) as i32;
        } else if level == 2 {
            score += (rng.next_u32() % 12) as i32;
        }

        if score > best_score {
            best_score = score;
            best.clear();
            best.push(c);
        } else if score == best_score {
            best.push(c);
        }
    }

    let pick = (rng.next_u32() as usize) % best.len();
    Move::place(best[pick])
}

/// Size the same-steward mesh would have if `steward` placed a live cell at `idx`.
pub fn placed_mesh_size(board: &Board, steward: Steward, idx: usize) -> usize {
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    seen.insert(idx);
    for nb in board.neighbors(idx) {
        if board.get(nb) == CellState::Live(steward) && !seen.contains(&nb) {
            for c in board.mesh_containing(nb) {
                seen.insert(c);
            }
        }
    }
    seen.len()
}
