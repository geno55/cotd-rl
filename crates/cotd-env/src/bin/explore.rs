//! Receding-horizon random search in the Rust sim: from power-on, repeatedly try many random
//! action sequences from the committed state (in parallel), keep the one that makes the most
//! progress without losing a life, and commit its first half. Writes the Mesen input movie
//! (one pad byte per frame, oracle/record.lua BOT=movie) and the action list.
//!
//! usage: explore [--rom R] [--out DIR] [--seed S] [--cands N] [--horizon L] [--max-frames F]
//!                [--stop-stage K]
//! Used to produce parity coverage of later stages (forced replay), not for training.
use cotd_env::{Game, N_ACTIONS};
use cotd_sim::load_rom;
use rayon::prelude::*;
use std::path::PathBuf;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn random_plan(rng: &mut Rng, len: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(len);
    while v.len() < len {
        let r = rng.below(100);
        let a = if r < 45 {
            1 + rng.below(8) // move
        } else if r < 72 {
            13 + rng.below(3) // jump kicks
        } else if r < 85 {
            9 + rng.below(4) // jab, crouch punch, sweep, duck
        } else if r < 92 {
            cotd_env::CHARGE as u64
        } else if r < 94 {
            cotd_env::WEAPON_SWITCH as u64
        } else {
            0
        };
        let rep = if a == cotd_env::CHARGE as u64 { 5 + rng.below(26) as usize } else if a == cotd_env::WEAPON_SWITCH as u64 { 1 } else { 1 + rng.below(4) as usize };
        for _ in 0..rep {
            v.push(a as u8);
        }
    }
    v.truncate(len);
    v
}

fn score(g: &Game, lives0: u8) -> f64 {
    let lost = lives0.saturating_sub(g.ram(cotd_env::ram::LIVES)) as f64;
    // $7A = 4 is the grabbed state; a stage that ends during a grab leaves the player pinned for good
    let grabbed = (g.ram(0x7A) >= 4) as u8 as f64;
    // a death respawns one screen back with HP refilled (measured: stage 5 screen 5 -> 4) but resets a
    // boss to full HP, so lives are kept for the final boss: a life is worth 300 progress points and a
    // plan that loses one is committed only if every rewind fails; game over is never acceptable. HP is worth
    // 0.3 progress points each, so the search keeps enough to finish a screen or a boss. HP wraps to
    // $FF during the death animation, before $15 drops: read it signed and clamp.
    let over = g.game_over() as u8 as f64;
    // weapons 3 and 4 are what wins the stage-5 boss: 16 energy = 4.8 progress points
    let energy = (g.ram(0x443) as f64 + g.ram(0x444) as f64) * 300.0 + (g.ram(0x441) as f64 + g.ram(0x442) as f64) * 30.0;
    g.progress() * 1000.0 + (g.ram(cotd_env::ram::HP) as i8).clamp(0, 16) as f64 * 300.0 - lost * 3e5 - grabbed * 5e5 - over * 1e9 + energy
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).map(|i| args[i + 1].clone());
    let rom = load_rom(&PathBuf::from(get("--rom").unwrap_or(".game_data/rom/cotd.nes".into()))).expect("rom");
    let out = PathBuf::from(get("--out").unwrap_or("out/explore".into()));
    let seed: u64 = get("--seed").map(|s| s.parse().unwrap()).unwrap_or(1);
    let cands: usize = get("--cands").map(|s| s.parse().unwrap()).unwrap_or(256);
    let mut horizon: usize = get("--horizon").map(|s| s.parse().unwrap()).unwrap_or(32);
    let max_frames: u64 = get("--max-frames").map(|s| s.parse().unwrap()).unwrap_or(80_000);
    let stop_stage: u8 = get("--stop-stage").map(|s| s.parse().unwrap()).unwrap_or(6);
    std::fs::create_dir_all(&out).unwrap();
    rayon::ThreadPoolBuilder::new().stack_size(64 << 20).build_global().unwrap();

    let mut movie: Vec<u8> = Vec::new();
    let mut g = Game::power_on(&rom);
    assert!(g.start(Some(&mut movie)), "game did not start");
    eprintln!("gameplay starts at frame {} (stage {})", g.frames, g.ram(0x0A));
    let mut actions: Vec<u8> = Vec::new();
    // --prefix ACTIONS [--prefix-boss S]: replay a previous run's actions (up to the arena of stage S's
    // boss) and search on from there. --poke-hp H is a diagnostic shortcut (sets HP and 3 lives): the
    // result is then not a real trajectory and is written with a POKED marker file.
    if let Some(pf) = get("--prefix") {
        let boss: Option<u8> = get("--prefix-boss").map(|s| s.parse().unwrap());
        for &a in &std::fs::read(pf).unwrap() {
            g.act(a as usize, Some(&mut movie));
            actions.push(a);
            if let Some(s) = boss {
                if g.ram(0x0A) == s && g.ram(0x5B) != 0 {
                    break;
                }
            }
        }
        if let Some(h) = get("--poke-hp") {
            g.sim.m.ram[0x56] = h.parse().unwrap();
            g.sim.m.ram[0x15] = 3;
            std::fs::write(out.join("POKED"), format!("HP poked to {} at action {}
", h, actions.len())).unwrap();
        }
        eprintln!("prefix: {} actions, stage {} boss {} hp {} lives {}", actions.len(), g.ram(0x0A), g.ram(0x5B), g.ram(0x56), g.ram(0x15));
    }
    let mut best_prog = g.progress();
    let mut stale = 0;
    let t0 = std::time::Instant::now();
    let mut sim_frames: u64 = 0;
    let mut iter = 0u64;
    // committed states for backtracking: (game, movie len, actions len)
    let mut history: Vec<(Game, usize, usize)> = Vec::new();
    let mut fails = 0u32;
    let mut stalls = 0u32;
    // trajectory at the best progress reached; written out instead of a rewound end state
    let mut best_traj: (Vec<u8>, Vec<u8>) = (movie.clone(), Vec::new());
    let mut door: Option<(u8, u8)> = None;
    let mut door_key: Option<(u8, u8)> = None;
    let mut backtracks = 0u64;
    while g.sim.fault().is_none() && g.frames < max_frames && !g.won() && g.ram(0x0A) < stop_stage && !g.game_over() {
        iter += 1;
        let lives0 = g.ram(cotd_env::ram::LIVES);
        // teacher calibration: locate an open door once per (stage, screen)
        let key = (g.ram(0x0A), g.ram(0x38));
        if g.ram(0x8C) != 0 && g.ram(0x6F) == 0 && door_key != Some(key) {
            door = cotd_env::find_door(&g);
            door_key = Some(key);
            eprintln!("door at {:02X?} (stage {} screen {})", door, key.0, key.1);
        }
        if g.ram(0x8C) == 0 {
            door = None;
            door_key = None;
        }
        let door = door;
        let base = &g;
        let results: Vec<(f64, Vec<u8>)> = (0..cands)
            .into_par_iter()
            .map(|i| {
                let mut rng = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) ^ (iter << 20) ^ (i as u64 + 1) * 0xD1B54A32D192ED03);
                let mut c = base.clone();
                let mut plan = Vec::with_capacity(horizon);
                // even candidates: scripted teacher with noise; odd: random plans
                let random = if i % 2 == 1 { random_plan(&mut rng, horizon) } else { Vec::new() };
                let noise = [0.05, 0.15, 0.3, 0.5][(i / 2) % 4];
                let mut softlock = false;
                for k in 0..horizon {
                    let mut a = if i % 2 == 1 { random[k] } else { cotd_env::scripted_action(&c, rng.next(), noise, door) as u8 };
                    // random weapon switches only during boss fights (search heuristic, not an env rule)
                    if i % 2 == 1 && a as usize == cotd_env::WEAPON_SWITCH && (c.ram(0x5B) == 0 || c.ram(0x8F) != 0) {
                        a = 0;
                    }
                    plan.push(a);
                    let screen0 = c.ram(0x13);
                    let kick0 = c.ram(0x4D) != 0 && c.ram(0x4E) != 6;
                    c.act(a as usize, None);
                    // a screen load during a move (jump kick, sweep...) leaves the player unable to walk in the
                    // new stage (real-game softlock, confirmed in Mesen); the room drop-in ($4E=6) is fine
                    let kick1 = c.ram(0x4D) != 0 && c.ram(0x4E) != 6;
                    if c.ram(0x13) != screen0 && (kick0 || kick1) {
                        softlock = true;
                        break;
                    }
                    if c.won() || c.game_over() || c.sim.fault().is_some() {
                        break;
                    }
                }
                while plan.len() < horizon {
                    plan.push(0);
                }
                let s = if c.sim.fault().is_some() || softlock { -1e12 } else { score(&c, lives0) };
                (s, plan)
            })
            .collect();
        sim_frames += (cands * horizon * cotd_env::FRAME_SKIP) as u64;
        let (bs, bplan) = results.into_iter().max_by(|a, b| a.0.partial_cmp(&b.0).unwrap()).unwrap();
        let best_lost = { let mut c = g.clone(); for &a in &bplan[..(horizon / 2).max(1)] { c.act(a as usize, None); } c.ram(cotd_env::ram::LIVES) < g.ram(cotd_env::ram::LIVES) || c.game_over() };
        if (bs < -1e6 || best_lost) && fails < 8 && !history.is_empty() {
            // every candidate soft-locked, faulted or reached game over: rewind 2^fails segments and retry
            fails += 1;
            backtracks += 1;
            let n = (1usize << fails).min(history.len());
            let (hg, ml, al) = history[history.len() - n].clone();
            history.truncate(history.len() - n);
            g = hg;
            movie.truncate(ml);
            actions.truncate(al);
            continue;
        }
        if bs >= -1e6 && !best_lost {
            fails = 0;
        }
        history.push((g.clone(), movie.len(), actions.len()));
        let commit = (horizon / 2).max(1);
        for &a in &bplan[..commit] {
            g.act(a as usize, Some(&mut movie));
            actions.push(a);
        }
        if let Some(f) = g.sim.fault() {
            eprintln!("SIM FAULT on committed path at frame {}: {}", g.frames, f);
            break;
        }
        let p = g.progress();
        if p > best_prog + 1e-9 {
            best_prog = p;
            best_traj = (movie.clone(), actions.clone());
            stale = 0;
            stalls = 0;
            horizon = horizon.max(32).min(32);
        } else {
            stale += 1;
            if stale >= 120 {
                // stuck (e.g. stage 5 screen 4: an enemy parked above the walkable lane): rewind
                // 25 * 2^stalls committed segments so the fight plays out differently
                if stalls >= 6 || history.is_empty() {
                    eprintln!("no progress after {} stall rewinds, stopping", stalls);
                    break;
                }
                let n = (25usize << stalls).min(history.len());
                stalls += 1;
                backtracks += 1;
                eprintln!("stall at frame {} (prog {:.1}): rewinding {} segments", g.frames, p, n);
                let (hg, ml, al) = history[history.len() - n].clone();
                history.truncate(history.len() - n);
                g = hg;
                movie.truncate(ml);
                actions.truncate(al);
                stale = 0;
                horizon = 32;
                continue;
            }
            if stale % 30 == 0 && horizon < 256 {
                horizon *= 2;
            }
        }
        if iter % 25 == 0 {
            eprintln!(
                "iter {} frames {} stage {} screen {} prog {:.1} hp {} lives {} best-score {:.0} horizon {} backtracks {} ({:.0} sim fps)",
                iter, g.frames, g.ram(0x0A), g.ram(0x38), p, g.ram(0x56), g.ram(0x15), bs, horizon, backtracks,
                sim_frames as f64 / t0.elapsed().as_secs_f64()
            );
        }
    }
    // a few idle frames so the recording covers the end state
    for _ in 0..60 {
        if g.sim.fault().is_some() {
            break;
        }
        g.step(0, Some(&mut movie));
    }
    if g.progress() + 1e-9 < best_prog {
        eprintln!("end state progress {:.1} < best {:.1}: writing the best trajectory", g.progress(), best_prog);
        let (bm, ba) = best_traj;
        movie = bm;
        actions = ba;
        g = Game::power_on(&rom);
        g.start(None);
        for &a in &actions {
            g.act(a as usize, None);
        }
        for _ in 0..60 {
            g.step(0, Some(&mut movie));
        }
    }
    std::fs::write(out.join("movie.bin"), &movie).unwrap();
    std::fs::write(out.join("actions.bin"), &actions).unwrap();
    eprintln!(
        "done: frames {} stage {} won {} game_over {} progress {:.1} lives {} ({:.1}s, {} movie frames)",
        g.frames, g.ram(0x0A), g.won(), g.game_over(), g.progress(), g.ram(0x15), t0.elapsed().as_secs_f64(), movie.len()
    );
    let _ = N_ACTIONS;
}
