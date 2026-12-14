//! Diagnostic: idle from power-on through the attract demos and print the demo hero's position,
//! stage, and the walkability probe each second while a demo runs.
use cotd_env::Game;
use cotd_sim::load_rom;
use std::path::PathBuf;

fn main() {
    let rom = load_rom(&PathBuf::from(".game_data/rom/cotd.nes")).unwrap();
    let mut g = Game::power_on(&rom);
    let t = |g: &Game, a: usize| g.sim.m.prg[1][a - 0x8000];
    println!("9A23..: {:02X?}  9A29..: {:02X?}", (0..6).map(|i| t(&g, 0x9A23 + i)).collect::<Vec<_>>(), (0..6).map(|i| t(&g, 0x9A29 + i)).collect::<Vec<_>>());
    for f in 0..40_000u32 {
        g.step(0, None);
        if g.ram(0xD0) != 0 && f % 60 == 0 {
            println!(
                "f{} demo#{} stage {} scr {} boss {} x{:02X} y{:02X} 6D {:02X} 4C {} 13 {:02X} 17..1A {:02X?}",
                f, g.ram(0x707), g.ram(0x0A), g.ram(0x38), g.ram(0x5B), g.ram(0x207), g.ram(0x204), g.ram(0x6D), g.ram(0x4C), g.ram(0x13), &g.sim.m.ram[0x17..0x1B]
            );
        }
        if g.ram(0x707) >= 4 {
            break;
        }
    }
}
