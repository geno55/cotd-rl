//! Diagnostic: replay an actions file (from explore) and print mode flags, player and slot state
//! at the end, then every 60 frames while holding `--then ACTION` for `--frames N`.
use cotd_env::Game;
use cotd_sim::load_rom;
use std::path::PathBuf;

fn show(g: &Game) {
    let r = |x: usize| g.ram(x);
    println!(
        "f{} stage {} scr {} scroll {:02X} lock {} door {} indoor {} boss {} bossHP {:02X} hp {} lives {} | load {:02X} blank {:02X} pause {} title {} menu {} demo {} C5 {} 8F {} 9D {:02X} 4D {} 4E {} 41 {:02X} | P x{:02X} y{:02X} | AB {} 6C {} | C6 {:02X} 96 {:02X} 0D {:02X} 0C {:02X} B3 {:02X} 02 {:02X} 4F {} 51 {} 67 {} 7A {} A0 {} 69 {}",
        g.frames, r(0x0A), r(0x38), r(0x2D), r(0x6A), r(0x8C), r(0x6F), r(0x5B), r(0x8E), r(0x56), r(0x15), r(0x0B), r(0x9C), r(0xD8),
        r(0x32), r(0x98), r(0xD0), r(0xC5), r(0x8F), r(0x9D), r(0x4D), r(0x4E), r(0x41), r(0x207), r(0x204), r(0xAB), r(0x6C), r(0xC6), r(0x96), r(0x0D), r(0x0C), r(0xB3), r(0x02), r(0x4F), r(0x51), r(0x67), r(0x7A), r(0xA0), r(0x69)
    );
    for x in 0..5 {
        println!(
            "   slot {}: spawns {} hp {} act {:02X} kind {:02X} y {:02X} x {:02X}",
            x, r(0x390 + x), r(0x39A + x), r(0x3B7 + x), r(0x3BB + x),
            if x < 4 { r(0x248 + 0x24 * x) } else { r(0x2D8) }, if x < 4 { r(0x24B + 0x24 * x) } else { r(0x2DB) }
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).map(|i| args[i + 1].clone());
    let rom = load_rom(&PathBuf::from(".game_data/rom/cotd.nes")).unwrap();
    let acts = std::fs::read(&args[1]).unwrap();
    let upto: usize = get("--upto").map(|s| s.parse().unwrap()).unwrap_or(acts.len());
    let mut g = Game::power_on(&rom);
    g.start(None);
    let watch: u8 = get("--watch-stage").map(|s| s.parse().unwrap()).unwrap_or(0);
    let mut seen = 0u32;
    for (i, &a) in acts[..upto.min(acts.len())].iter().enumerate() {
        g.act(a as usize, None);
        let near = get("--near").map(|s| s.parse::<usize>().unwrap());
        if let Some(n) = near { if i + 40 >= n && i <= n + 8 { println!("act {} a{} f{} 13 {:02X} 0B {:02X} 9C {:02X} 4D {} 4E {} 41 {:02X} x{:02X} y{:02X} AE {:02X} stage {}", i, a, g.frames, g.ram(0x13), g.ram(0x0B), g.ram(0x9C), g.ram(0x4D), g.ram(0x4E), g.ram(0x41), g.ram(0x207), g.ram(0x204), g.ram(0xAE), g.ram(0x0A)); } }
        if watch != 0 && g.ram(0x0A) == watch && seen < 60 && i % 4 == 0 {
            seen += 1;
            println!("act {} a{} f{} x{:02X} y{:02X} 4D {} 4E {} 41 {:02X} 7A {} 9C {:02X} | s0 act {:02X} x{:02X} y{:02X} | s1 act {:02X} x{:02X} y{:02X}", i, a, g.frames, g.ram(0x207), g.ram(0x204), g.ram(0x4D), g.ram(0x4E), g.ram(0x41), g.ram(0x7A), g.ram(0x9C), g.ram(0x3B7), g.ram(0x24B), g.ram(0x248), g.ram(0x3B8), g.ram(0x26F), g.ram(0x26C));
        }
    }
    if let Some(pk) = get("--poke") {
        for kv in pk.split(',') {
            let (a, v) = kv.split_once('=').unwrap();
            let a = usize::from_str_radix(a, 16).unwrap();
            g.sim.m.ram[a] = u8::from_str_radix(v, 16).unwrap();
        }
    }
    show(&g);
    println!("  6D {:02X} 70 {:02X} 9A23[stage] {:02X}", g.ram(0x6D), g.ram(0x70), g.sim.m.prg[1][0x1A23 + g.ram(0x0A) as usize]);
    let then: usize = get("--then").map(|s| s.parse().unwrap()).unwrap_or(0);
    let frames: u64 = get("--frames").map(|s| s.parse().unwrap()).unwrap_or(0);
    let f0 = g.frames;
    while g.frames < f0 + frames {
        g.act(then, None);
        if (g.frames - f0) % 120 == 0 {
            show(&g);
        }
    }
    if let Some(f) = g.sim.fault() {
        println!("FAULT {}", f);
    }
}
