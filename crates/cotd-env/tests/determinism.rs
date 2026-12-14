//! Determinism checks required before training (plan step 5). Need the local ROM in
//! .game_data/rom/cotd.nes (never committed); skipped with a message if it is absent.
use cotd_env::{action_pads, Game, CHARGE, N_ACTIONS, WEAPON_SWITCH};
use cotd_sim::{load_rom, Rom};
use rayon::prelude::*;
use std::path::PathBuf;

fn rom() -> Option<Rom> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.game_data/rom/cotd.nes");
    if !p.exists() {
        eprintln!("ROM not found at {}: skipping", p.display());
        return None;
    }
    Some(load_rom(&p).expect("rom"))
}

/// Deterministic pseudo-random action sequence (no weapon switch, which is a closed-loop macro).
fn actions(seed: u64, n: usize) -> Vec<usize> {
    let mut x = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % (N_ACTIONS as u64 - 1)) as usize
        })
        .collect()
}

fn started(rom: &Rom) -> Game {
    let mut g = Game::power_on(rom);
    assert!(g.start(None));
    g
}

fn run(mut g: Game, acts: &[usize]) -> Game {
    for &a in acts {
        g.act(a, None);
    }
    g
}

#[test]
fn act_equals_its_single_frames() {
    let Some(rom) = rom() else { return };
    let acts = actions(1, 3000);
    let a = run(started(&rom), &acts);
    let mut b = started(&rom);
    for &x in &acts {
        for p in action_pads(x) {
            b.step(p, None);
        }
    }
    assert_eq!(a.sim.m.ram, b.sim.m.ram);
    assert_eq!(a.sim.m.cyc, b.sim.m.cyc);
}

#[test]
fn clone_midway_continues_identically() {
    let Some(rom) = rom() else { return };
    let acts = actions(2, 4000);
    let whole = run(started(&rom), &acts);
    let half = run(started(&rom), &acts[..2000]);
    let resumed = run(half.clone(), &acts[2000..]);
    assert_eq!(whole.sim.m.ram, resumed.sim.m.ram);
    assert_eq!(whole.sim.m.cyc, resumed.sim.m.cyc);
}

#[test]
fn parallel_equals_sequential() {
    let Some(rom) = rom() else { return };
    let base = started(&rom);
    for n in [1usize, 3, 7, 16, 64] {
        let seqs: Vec<Vec<usize>> = (0..n).map(|i| actions(100 + i as u64, 600)).collect();
        let seq: Vec<[u8; 0x800]> = seqs.iter().map(|s| run(base.clone(), s).sim.m.ram).collect();
        let par: Vec<[u8; 0x800]> = seqs.par_iter().map(|s| run(base.clone(), s).sim.m.ram).collect();
        assert!(seq == par, "parallel != sequential for {} envs", n);
    }
}

#[test]
fn weapon_switch_never_leaves_the_game_paused() {
    let Some(rom) = rom() else { return };
    let mut g = started(&rom);
    for (k, &a) in actions(7, 3000).iter().enumerate() {
        g.act(if k % 37 == 0 { WEAPON_SWITCH } else if a == WEAPON_SWITCH { CHARGE } else { a }, None);
        if k % 37 == 0 {
            assert_eq!(g.ram(0xD8), 0, "paused after weapon switch at action {}", k);
        }
    }
}
