//! Export a bit-exact Mesen 2 frame-by-frame controller movie (`movie.bin`)
//! from an agent action log (`actions.bin`) and power-on seed.
use cotd_env::{ram, Game};
use cotd_sim::load_rom;
use std::path::PathBuf;

fn splitmix(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: export_movie <seed> <actions.bin> <out_movie.bin> [trail_frames]");
        std::process::exit(2);
    }
    let seed: u64 = args[1].parse().expect("seed");
    let acts = std::fs::read(&args[2]).expect("read actions.bin");
    let out_path = PathBuf::from(&args[3]);
    let trail_frames: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(480);

    let rom = load_rom(&PathBuf::from(".game_data/rom/cotd.nes")).expect("load rom");
    let mut g = Game::power_on(&rom);
    let mut movie = Vec::<u8>::with_capacity(acts.len() * 4 + 2000);

    for _ in 0..(seed % 61) {
        g.step(0, Some(&mut movie));
    }
    assert!(g.start(Some(&mut movie)), "game did not start");

    let mut rng = seed ^ 0xC07D_0000_0000_0000;
    let noop = (splitmix(&mut rng) % 31) as usize;
    for _ in 0..noop {
        g.act(0, Some(&mut movie));
    }
    let start_frames = g.frames;

    for &a in &acts {
        g.act(a as usize, Some(&mut movie));
        if g.sim.fault().is_some() {
            eprintln!("SIM FAULT: {:?}", g.sim.fault());
            std::process::exit(1);
        }
    }
    let play_frames = g.frames - start_frames;
    let won = g.won();
    let stage = g.ram(ram::STAGE);
    let lives = g.ram(ram::LIVES);

    // Let the ending play out cleanly for ~8 seconds so the viewer sees the victory screen
    for _ in 0..trail_frames {
        g.step(0, Some(&mut movie));
    }

    std::fs::write(&out_path, &movie).expect("write movie.bin");
    println!(
        "exported {}: total_frames={} (play_frames={}, start_noop={}), won={}, stage={}, lives={}",
        out_path.display(),
        movie.len(),
        play_frames,
        noop,
        won,
        stage,
        lives
    );
    assert!(won, "exported movie did not reach ending!");
}
