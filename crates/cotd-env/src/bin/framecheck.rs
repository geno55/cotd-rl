//! Diagnostic: replay explore's actions and report steps whose NMI lands in the same frame as the
//! previous step's, with the RAM mode flags at that point.
use cotd_env::Game;
use cotd_sim::load_rom;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rom = load_rom(&PathBuf::from(".game_data/rom/cotd.nes")).unwrap();
    let acts = std::fs::read(&args[1]).unwrap();
    let mut g = Game::power_on(&rom);
    g.sim.m.tracing = true;
    g.start(None);
    let mut last = g.sim.m.last_nmi_frame;
    let mut dup = 0;
    for (i, &a) in acts.iter().enumerate() {
        for p in cotd_env::action_pads(a as usize) {
            let info = g.sim.step(p);
            if let Some(f) = g.sim.fault() {
                println!("FAULT at action {} (frame {}): {}", i, info.frame, f);
                let t = &g.sim.m.trace;
                for e in &t[t.len().saturating_sub(25)..] { println!("  call f_{}_{:04X} bank {} cyc {}", e.0, e.1, e.2, e.3); }
                return;
            }
            if info.frame == last {
                dup += 1;
                if dup <= 12 {
                    let r = |x: usize| g.sim.m.ram[x];
                    println!(
                        "dup at action {} frame {} nmis {} pause {:02X} load {:02X} blank {:02X} stage {} screen {} indoor {} cyc {}",
                        i, info.frame, info.nmis, r(0xD8), r(0x0B), r(0x9C), r(0x0A), r(0x38), r(0x6F), info.nmi_cycle
                    );
                }
            }
            last = info.frame;
        }
    }
    println!("{} duplicate-frame steps of {}", dup, acts.len() * 4);
}
