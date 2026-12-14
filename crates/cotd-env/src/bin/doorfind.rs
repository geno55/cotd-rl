//! Diagnostic (teacher calibration only, never used by the agent): replay an actions file to a
//! state with an open door, then for a grid of player positions poke $0207/$0204 into a clone,
//! hold Up, and report positions where the game enters the room ($6F becomes 1).
use cotd_env::{pad, Game};
use cotd_sim::load_rom;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rom = load_rom(&PathBuf::from(".game_data/rom/cotd.nes")).unwrap();
    let acts = std::fs::read(&args[1]).unwrap();
    let mut g = Game::power_on(&rom);
    g.start(None);
    for &a in &acts {
        g.act(a as usize, None);
    }
    for _ in 0..90 {
        g.step(0, None);
    }
    println!("4D {} 4E {}", g.ram(0x4D), g.ram(0x4E));
    println!("weapons sel {} energy {:?} tokens {:02X}", g.ram(0x60), &g.sim.m.ram[0x441..0x445], g.ram(0x5A));
    println!("stage {} screen {} door {} scroll {:02X}", g.ram(0x0A), g.ram(0x38), g.ram(0x8C), g.ram(0x2D));
    // death probe: idle until a life is lost, report where play resumes
    {
        let mut t = g.clone();
        let l0 = t.ram(0x15);
        let mut k = 0;
        while t.ram(0x15) == l0 && k < 20000 { t.step(0, None); k += 1; }
        for _ in 0..600 { t.step(0, None); }
        println!("death probe: after {} frames lives {}->{} stage {} screen {} scroll {:02X} boss {} hp {} wave slot0 spawns {} hp {}", k, l0, t.ram(0x15), t.ram(0x0A), t.ram(0x38), t.ram(0x2D), t.ram(0x5B), t.ram(0x56), t.ram(0x390), t.ram(0x39A));
    }
    let t = g.clone();
    return;
    #[allow(unreachable_code)]
    let mut hits = Vec::new();
    for y in (0x60..=0xB0).step_by(2) {
        for x in (0x10..=0xE0).step_by(2) {
            let mut c = g.clone();
            // shift the whole player metasprite (sprites 1-18; sprite 0 is the status-bar split sprite); the terrain probe reads $020B/$021C
            let dx = (x as u8).wrapping_sub(c.ram(0x207));
            let dy = (y as u8).wrapping_sub(c.ram(0x204));
            for i in 0..18 {
                let o = 0x204 + 4 * i;
                if c.sim.m.ram[o] < 0xF0 {
                    c.sim.m.ram[o] = c.sim.m.ram[o].wrapping_add(dy);
                }
                c.sim.m.ram[o + 3] = c.sim.m.ram[o + 3].wrapping_add(dx);
            }
            for _ in 0..24 {
                c.step(pad::UP, None);
                if c.ram(0x6F) != 0 || c.ram(0x6E) != 0 {
                    break;
                }
            }
            if c.ram(0x6F) != 0 || c.ram(0x6E) != 0 {
                hits.push((x, y, c.ram(0x207), c.ram(0x204)));
            }
        }
    }
    println!("{} hits", hits.len());
    for h in hits.iter().take(40) {
        println!("  poke x{:02X} y{:02X} -> x{:02X} y{:02X}", h.0, h.1, h.2, h.3);
    }
}
