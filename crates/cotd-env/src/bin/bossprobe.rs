//! Diagnostic (teacher calibration only): replay an actions file until the boss arena of a stage is
//! active ($5B != 0), then run fixed tactics for N actions each from that state and report boss
//! knockdowns + hits dealt and player HP / lives lost.
//! usage: bossprobe ACTIONS [--stage S] [--n 1500]
use cotd_env::{pad, Game};
use cotd_sim::load_rom;
use std::path::PathBuf;

fn boss_score(g: &Game) -> f64 {
    let hp = g.ram(0x8E) as i8 as f64;
    16.0 - hp + g.ram(0x3D5) as f64 / (g.ram(0x3B3) as f64 + 1.0)
}

fn toward_fn(g: &Game) -> (u8, u8, i32, i32) {
    let (px, py) = (g.ram(0x207) as i32, g.ram(0x204) as i32);
    let (bx, by) = (g.ram(0x24B) as i32, g.ram(0x248) as i32);
    let h = if bx > px { pad::RIGHT } else { pad::LEFT };
    let v = if by > py + 2 { pad::DOWN } else if by < py - 2 { pad::UP } else { 0 };
    (h, v, bx - px, by - py)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).map(|i| args[i + 1].clone());
    let stage: u8 = get("--stage").map(|s| s.parse().unwrap()).unwrap_or(5);
    let n: usize = get("--n").map(|s| s.parse().unwrap()).unwrap_or(1500);
    let rom = load_rom(&PathBuf::from(".game_data/rom/cotd.nes")).unwrap();
    let acts = std::fs::read(&args[1]).unwrap();
    let mut g = Game::power_on(&rom);
    g.start(None);
    let mut found = false;
    for &a in &acts {
        g.act(a as usize, None);
        if g.ram(0x0A) == stage && g.ram(0x5B) != 0 {
            found = true;
            break;
        }
    }
    assert!(found, "boss of stage {} not reached", stage);
    println!("at arena entry: weapon sel {} energy {:?} hp {} lives {}", g.ram(0x60), &g.sim.m.ram[0x441..0x445], g.ram(0x56), g.ram(0x15));
    if args.iter().any(|a| a == "--entry-only") {
        let mut t = g.clone();
        let rest: Vec<u8> = acts[acts.iter().len().min(0)..].to_vec();
        let _ = rest;
        let mut k = 0usize; let mut n_sw = 0; let mut n_ch = 0;
        let start = acts.len() - acts.len(); let _ = start;
        // replay the remainder of the trajectory and count weapon actions in the fight
        let mut idx = 0usize; let mut g2 = Game::power_on(&rom); g2.start(None);
        while idx < acts.len() && !(g2.ram(0x0A) == stage && g2.ram(0x5B) != 0) { g2.act(acts[idx] as usize, None); idx += 1; }
        let e0 = g2.sim.m.ram[0x444] as i32 + g2.sim.m.ram[0x443] as i32;
        while idx < acts.len() && g2.ram(0x0A) == stage { let a = acts[idx] as usize; if a == cotd_env::WEAPON_SWITCH { n_sw += 1; } if a == cotd_env::CHARGE { n_ch += 1; } g2.act(a, None); idx += 1; k += 1; }
        println!("fight: {} actions ({} frames), {} switches, {} charge actions, W3+W4 energy used {}, end hp {} lives {} stage {}", k, k * 4, n_sw, n_ch, e0 - (g2.sim.m.ram[0x444] as i32 + g2.sim.m.ram[0x443] as i32), g2.ram(0x56) as i8, g2.ram(0x15), g2.ram(0x0A));
        t.step(0, None);
        return;
    }
    if let Some(h) = get("--hp") {
        g.sim.m.ram[0x56] = h.parse().unwrap(); // diagnostic poke only
        g.sim.m.ram[0x15] = 3;
    }
    for _ in 0..60 {
        g.step(0, None);
    }
    println!(
        "arena: frame {} P ({:02X},{:02X}) hp {} lives {} | boss ({:02X},{:02X}) HP {} thr {} act {:02X}",
        g.frames, g.ram(0x207), g.ram(0x204), g.ram(0x56), g.ram(0x15), g.ram(0x24B), g.ram(0x248), g.ram(0x8E), g.ram(0x3B3), g.ram(0x3B7)
    );
    let toward = toward_fn;
    if args.iter().any(|a| a == "--drop") {
        // sweep the boss (stage 1 tactic) and print slot 4 after it dies
        let mut t = g.clone();
        let mut k = 0;
        while t.ram(0x8F) == 0 && k < 20000 { let (h, v, dx, _) = toward(&t); let p = if dx.abs() > 28 || v != 0 { h | v } else if k % 10 < 3 { pad::DOWN | pad::B } else { 0 }; t.step(p, None); k += 1; }
        let tx: i32 = get("--tx").map(|v| i32::from_str_radix(&v, 16).unwrap()).unwrap_or(0x47);
        let ty: i32 = get("--ty").map(|v| i32::from_str_radix(&v, 16).unwrap()).unwrap_or(0x93);
        for j in 0..400 {
            let (px, py) = (t.ram(0x207) as i32, t.ram(0x204) as i32);
            let h = if px < tx - 3 { pad::RIGHT } else if px > tx + 3 { pad::LEFT } else { 0 };
            let v = if py < ty - 2 { pad::DOWN } else if py > ty + 2 { pad::UP } else { 0 };
            let p = if t.ram(0x2D8) < 0xF0 { let (ix, iy) = (t.ram(0x2DB) as i32, t.ram(0x2D8) as i32); (if px < ix { pad::RIGHT } else { pad::LEFT }) | (if py < iy { pad::DOWN } else if py > iy + 4 { pad::UP } else { 0 }) } else if h | v != 0 { h | v } else if j % 16 < 3 { pad::A | pad::B } else { 0 };
            t.step(p, None); if j % 20 == 0 { println!("  +{} 8F {} C5 {} slot4 spawns {} hp {} act {:02X} kind {:02X} item {:02X} y {:02X} x {:02X} | 0A {} 0B {} weapons {:?}", j, t.ram(0x8F), t.ram(0xC5), t.ram(0x394), t.ram(0x39E), t.ram(0x3BB), t.ram(0x3BF), t.ram(0x3C4), t.ram(0x2D8), t.ram(0x2DB), t.ram(0x0A), t.ram(0x0B), &t.sim.m.ram[0x441..0x445]); } }
        return;
    }
    if args.iter().any(|a| a == "--weapons") {
        for w in 1..=4 {
            g.sim.m.ram[0x440 + w] = 16; // diagnostic poke only
        }
        let mut t = g.clone();
        for k in 0..6 {
            t.act(cotd_env::WEAPON_SWITCH, None);
            println!("switch {}: weapon {:?} paused {:02X} P ({:02X},{:02X})", k, t.weapon(), t.ram(0xD8), t.ram(0x207), t.ram(0x204));
        }
        {
            let mut t = g.clone();
            while t.weapon().0 != 4 { t.act(cotd_env::WEAPON_SWITCH, None); }
            for k in 0..140 { let pd = if k < 110 { pad::A } else { 0 }; t.step(pd, None); if k % 6 == 0 || k > 108 && k < 118 { println!("  k{} pad {:02X} 68 {:02X} 4D {} 4E {} 41 {:02X} 69 {:02X} 50 {:02X} 5E {:02X} energy {}", k, pd, t.ram(0x68), t.ram(0x4D), t.ram(0x4E), t.ram(0x41), t.ram(0x69), t.ram(0x50), t.ram(0x5E), t.weapon().1); } }
        }
        for w in 4..=4u8 {
            for hold in [2usize, 40, 80, 130] {
                let mut t = g.clone();
                while t.weapon().0 != w { t.act(cotd_env::WEAPON_SWITCH, None); }
                let (s0, hp0) = (boss_score(&t), t.ram(0x56));
                let mut k = 0usize;
                let mut uses = 0;
                while k < 6000 && t.ram(0x0A) == stage && !t.game_over() {
                    let (h, v, dx, _) = toward(&t);
                    if dx.abs() > 60 || v != 0 { t.step(h | v, None); k += 1; continue; }
                    for _ in 0..4 { t.step(h, None); k += 1; }
                    for _ in 0..hold { t.step(pad::A, None); k += 1; }
                    for _ in 0..20 { t.step(0, None); k += 1; }
                    uses += 1;
                    if t.weapon().1 == 0 { break; }
                }
                println!("weapon {} hold {:3}: uses {:2} boss dmg {:5.2} | energy left {} | P hp {}->{} lives {} stage {}", w, hold, uses, boss_score(&t) - s0, t.weapon().1, hp0, (t.ram(0x56) as i8), t.ram(0x15), t.ram(0x0A));
            }
        }
        return;
    }
    // tactics: (name, closure choosing a pad per frame from state)
    type Tac = Box<dyn Fn(&Game, usize) -> u8>;
    let _toward_unused = 0;
    let toward = toward_fn;
    #[allow(unused)]
    let toward2 = |g: &Game| -> (u8, u8, i32, i32) {
        let (px, py) = (g.ram(0x207) as i32, g.ram(0x204) as i32);
        let (bx, by) = (g.ram(0x24B) as i32, g.ram(0x248) as i32);
        let h = if bx > px { pad::RIGHT } else { pad::LEFT };
        let v = if by > py + 2 { pad::DOWN } else if by < py - 2 { pad::UP } else { 0 };
        (h, v, bx - px, by - py)
    };
    let tactics: Vec<(&str, Tac)> = vec![
        ("jumpkick-close", Box::new(move |g, t| {
            let (h, v, dx, _) = toward(g);
            if dx.abs() > 40 || v != 0 { h | v } else if t % 16 < 4 { pad::A | pad::B | h } else { 0 }
        })),
        ("jumpkick-far", Box::new(move |g, t| {
            let (h, v, dx, _) = toward(g);
            if v != 0 { v } else if dx.abs() > 70 { h } else if t % 16 < 4 { pad::A | pad::B | h } else { 0 }
        })),
        ("jab", Box::new(move |g, t| {
            let (h, v, dx, _) = toward(g);
            if dx.abs() > 24 || v != 0 { h | v } else if t % 8 < 2 { pad::A } else { 0 }
        })),
        ("punch", Box::new(move |g, t| {
            let (h, v, dx, _) = toward(g);
            if dx.abs() > 24 || v != 0 { h | v } else if t % 8 < 2 { pad::B } else { 0 }
        })),
        ("sweep", Box::new(move |g, t| {
            let (h, v, dx, _) = toward(g);
            if dx.abs() > 28 || v != 0 { h | v } else if t % 10 < 3 { pad::DOWN | pad::B } else { 0 }
        })),
        ("downkick", Box::new(move |g, t| {
            let (h, v, dx, _) = toward(g);
            if dx.abs() > 28 || v != 0 { h | v } else if t % 10 < 3 { pad::DOWN | pad::A } else { 0 }
        })),
        ("lane-offset-jk", Box::new(move |g, t| {
            // stand one lane off the boss and jump kick when x is in range
            let (h, _, dx, dy) = toward(g);
            let v = if dy > -10 { pad::UP } else if dy < -16 { pad::DOWN } else { 0 };
            if dx.abs() > 36 { h | v } else if t % 16 < 4 { pad::A | pad::B | h } else { v }
        })),
    ];
    for (name, tac) in &tactics {
        let mut t = g.clone();
        let (s0, hp0, l0) = (boss_score(&t), t.ram(0x56), t.ram(0x15));
        let mut first_hit = None;
        for k in 0..n * 4 {
            let p = tac(&t, k);
            t.step(p, None);
            if first_hit.is_none() && boss_score(&t) > s0 + 1e-9 {
                first_hit = Some(k);
            }
            if t.game_over() || t.ram(0x0A) != stage {
                break;
            }
        }
        println!(
            "{:16} boss dmg {:5.2} (HP {} hits {}) first hit {:?} | player hp {}->{} lives {}->{} stage {} won {}",
            name, boss_score(&t) - s0, t.ram(0x8E) as i8, t.ram(0x3D5), first_hit, hp0, t.ram(0x56), l0, t.ram(0x15), t.ram(0x0A), t.won()
        );
    }
}
