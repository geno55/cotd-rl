//! Diagnostic: replay an action log and locate the open door (find_door) at many states per
//! (stage, screen), to check that door positions are fixed per screen.
use cotd_env::{find_door, ram, Game};
use cotd_sim::load_rom;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let actions = std::fs::read(args.get(1).map(|s| s.as_str()).unwrap_or("out/explore7_s1/actions_chain.bin")).unwrap();
    let rom = load_rom(&PathBuf::from(".game_data/rom/cotd.nes")).unwrap();
    let mut g = Game::power_on(&rom);
    assert!(g.start(None));
    let mut last = 0usize;
    for (i, &a) in actions.iter().enumerate() {
        if g.ram(ram::DOOR) != 0 && g.ram(ram::INDOOR) == 0 && g.ram(ram::LOCK) != 0 && i >= last + 200 && g.ram(0x4D) == 0 {
            let d = find_door(&g);
            println!(
                "action {:6} stage {} screen {} scroll {:3} px {:3} py {:3} door {:?}",
                i, g.ram(ram::STAGE), g.ram(ram::SCREEN), g.ram(ram::SCROLL), g.ram(ram::PLAYER_X), g.ram(ram::PLAYER_Y), d
            );
            last = i;
        }
        g.act(a as usize, None);
    }
}
