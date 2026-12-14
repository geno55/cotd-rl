//! Game-level layer over `cotd-sim`: named RAM, the agent's action set, game-start housekeeping,
//! progress measurement, and Mesen movie export. Facts are from research/arch1-5/REPORT.md.

use cotd_sim::{Rom, Sim};

pub mod rl;

/// RAM addresses (bank-1 code citations in research/arch*/REPORT.md).
pub mod ram {
    pub const STAGE: usize = 0x0A; // 1..5, 6 = ending
    pub const SCREEN: usize = 0x38; // field screen 0..5
    pub const SCROLL: usize = 0x2D; // fine scroll within screen (also indoor scroll)
    pub const LOCK: usize = 0x6A; // 1 = wave active, scroll locked
    pub const DOOR: usize = 0x8C; // door open on screens 1 and 4
    pub const INDOOR: usize = 0x6F;
    pub const BOSS: usize = 0x5B;
    pub const BOSS_HP: usize = 0x8E; // starts $10, defeated below 0
    pub const BOSS_DEAD: usize = 0x8F;
    pub const HP: usize = 0x56; // max $10
    pub const LIVES: usize = 0x15;
    pub const SOFT_RESET: usize = 0x71;
    pub const TITLE: usize = 0x32;
    pub const MENU: usize = 0x98;
    pub const DEMO: usize = 0xD0;
    pub const PAUSE: usize = 0xD8;
    pub const LOAD: usize = 0x0B;
    pub const BLANK: usize = 0x9C; // post-load blank counter
    pub const INPUT: usize = 0xB3; // buttons the logic uses (A=$80 ... Right=$01)
    pub const PLAYER_X: usize = 0x0207;
    pub const PLAYER_Y: usize = 0x0204;
    pub const C6: usize = 0xC6; // gameplay frame counter (all AI timing)
    pub const SLOT_SPAWNS: usize = 0x0390;
    pub const SLOT_HP: usize = 0x039A;
    pub const SLOT_ACT: usize = 0x03B7;
    pub const SLOT_KIND: usize = 0x03BB;
    pub const SLOTS_PER_SCREEN: [u8; 6] = [3, 2, 3, 2, 4, 4];
}

/// Pad bits as the sim takes them (controller shift order).
pub mod pad {
    pub const A: u8 = 0x01;
    pub const B: u8 = 0x02;
    pub const SELECT: u8 = 0x04;
    pub const START: u8 = 0x08;
    pub const UP: u8 = 0x10;
    pub const DOWN: u8 = 0x20;
    pub const LEFT: u8 = 0x40;
    pub const RIGHT: u8 = 0x80;
}

/// Frames per agent decision.
pub const FRAME_SKIP: usize = 4;
pub const N_ACTIONS: usize = 18;
/// Action 16 holds A: with a weapon selected this charges it ($4E=5; weapon 4 also sets $69, no damage
/// taken) and releasing fires; longer holds cost more energy and hit harder (1:8B31).
pub const CHARGE: usize = 16;
/// Action 17: switch weapon. The game selects weapons only from the pause menu: Start pauses ($D8,
/// 1:85C5), each Select press edge moves $60 to the next weapon with energy (1:8646/8668), Start
/// unpauses. Run as one macro (normally 12 frames, closed loop on $D8) so the agent never sees a
/// paused state.
pub const WEAPON_SWITCH: usize = 17;
pub const WEAPON_SWITCH_PADS: [u8; 12] = {
    use pad::*;
    [START, START, 0, 0, SELECT, SELECT, 0, 0, START, START, 0, 0]
};
/// (held all frames, attack buttons pressed on the first 2 frames only). Attacks are latched by
/// the game until released, so a held attack would not repeat (arch3 §1).
pub const ACTIONS: [(u8, u8); WEAPON_SWITCH] = {
    use pad::*;
    [
        (0, 0),                      // 0 noop
        (UP, 0),                     // 1
        (DOWN, 0),                   // 2
        (LEFT, 0),                   // 3
        (RIGHT, 0),                  // 4
        (UP | LEFT, 0),              // 5
        (UP | RIGHT, 0),             // 6
        (DOWN | LEFT, 0),            // 7
        (DOWN | RIGHT, 0),           // 8
        (0, A),                      // 9  jab
        (DOWN, A),                   // 10 crouch punch
        (DOWN, B),                   // 11 sweep kick
        (B, 0),                      // 12 duck (held)
        (0, A | B),                  // 13 jump kick
        (RIGHT, A | B),              // 14 jump kick right
        (LEFT, A | B),               // 15 jump kick left
        (A, 0),                      // 16 hold A (charge weapon)
    ]
};

pub fn action_pads(a: usize) -> [u8; FRAME_SKIP] {
    let (hold, tap) = ACTIONS[a];
    [hold | tap, hold | tap, hold, hold]
}

/// A running game plus the Mesen movie of its inputs.
#[derive(Clone)]
pub struct Game {
    pub sim: Sim,
    /// Frame (sim frame_no) up to which the movie is filled.
    pub next_frame: u64,
    pub frames: u64,
}

impl Game {
    pub fn power_on(rom: &Rom) -> Self {
        Game { sim: Sim::new(rom), next_frame: 0, frames: 0 }
    }
    #[inline]
    pub fn ram(&self, a: usize) -> u8 {
        self.sim.m.ram[a]
    }
    /// One NMI step with `pad`; appends to `movie` if given.
    pub fn step(&mut self, pad: u8, movie: Option<&mut Vec<u8>>) {
        let info = self.sim.step(pad);
        if let Some(mv) = movie {
            let end = info.frame as usize + 1;
            if mv.len() < end {
                mv.resize(end, pad);
            }
            let start = self.next_frame as usize;
            for f in start..end {
                mv[f] = pad;
            }
        }
        self.next_frame = info.frame + 1;
        self.frames += 1;
    }
    pub fn act(&mut self, a: usize, mut movie: Option<&mut Vec<u8>>) {
        if a == WEAPON_SWITCH {
            // closed loop on the pause flag $D8: a Start press can be ignored (e.g. during a screen load),
            // and an open-loop macro would then leave the game paused for good
            let press = |g: &mut Game, p: u8, mv: &mut Option<&mut Vec<u8>>| {
                for q in [p, p, 0, 0] {
                    g.step(q, mv.as_deref_mut());
                }
            };
            for _ in 0..3 {
                if self.ram(0xD8) != 0 { break; }
                press(self, pad::START, &mut movie);
            }
            if self.ram(0xD8) != 0 {
                press(self, pad::SELECT, &mut movie);
            }
            for _ in 0..4 {
                if self.ram(0xD8) == 0 { break; }
                press(self, pad::START, &mut movie);
            }
            return;
        }
        for p in action_pads(a) {
            self.step(p, movie.as_deref_mut());
        }
    }
    /// Selected weapon ($60, 0 = bare hands) and its energy ($0440+n, 0-16).
    pub fn weapon(&self) -> (u8, u8) {
        let w = self.ram(0x60);
        (w, if w == 0 { 0 } else { self.ram(0x440 + w as usize) })
    }
    pub fn in_play(&self) -> bool {
        let s = self.ram(ram::STAGE);
        (1..=5).contains(&s) && self.ram(ram::TITLE) == 0 && self.ram(ram::MENU) == 0 && self.ram(ram::DEMO) == 0
    }
    pub fn won(&self) -> bool {
        self.ram(ram::STAGE) >= 6
    }
    pub fn game_over(&self) -> bool {
        self.ram(ram::SOFT_RESET) != 0 || self.ram(ram::LIVES) == 0
    }
    /// Title -> menu -> stage 1 (arch3 §5: the two 8-frame Start holds are needed). Returns false if
    /// gameplay did not start.
    pub fn start(&mut self, mut movie: Option<&mut Vec<u8>>) -> bool {
        let script: [(u32, u8); 7] = [(300, 0), (4, pad::START), (90, 0), (8, pad::START), (60, 0), (8, pad::START), (220, 0)];
        for (n, p) in script {
            for _ in 0..n {
                self.step(p, movie.as_deref_mut());
            }
        }
        for _ in 0..600 {
            if self.in_play() && self.ram(ram::BLANK) == 0 && self.ram(ram::LOAD) == 0 {
                return true;
            }
            self.step(0, movie.as_deref_mut());
        }
        false
    }
    /// Enemies of the current screen wave that are dead (each slot spawns twice).
    pub fn wave_kills(&self) -> u32 {
        let s = self.ram(ram::SCREEN).min(5) as usize;
        let n = ram::SLOTS_PER_SCREEN[s] as usize;
        let mut k = 0;
        for x in 0..n {
            let spawns = self.ram(ram::SLOT_SPAWNS + x) as u32;
            let alive = (self.ram(ram::SLOT_HP + x) > 0 || self.ram(ram::SLOT_ACT + x) != 0) as u32;
            k += spawns.saturating_sub(alive);
        }
        k
    }
    /// Monotone-ish progress through the game in "screen units" (stage = 200).
    pub fn progress(&self) -> f64 {
        let stage = self.ram(ram::STAGE).clamp(1, 6) as f64 - 1.0;
        if stage >= 5.0 {
            return 1000.0;
        }
        let sub = if self.ram(ram::BOSS) != 0 {
            let hp = self.ram(ram::BOSS_HP) as i8 as f64;
            let dead = self.ram(ram::BOSS_DEAD) != 0;
            // hits toward the boss's next knockdown: $03D5 of $03B3+1 (1:AE54)
            let hits = self.ram(0x3D5) as f64 / (self.ram(0x3B3) as f64 + 1.0);
            110.0 + (16.0 - hp.max(-1.0) + hits.min(1.0)) * 2.0 + if dead { 20.0 } else { 0.0 }
        } else {
            let screen = self.ram(ram::SCREEN).min(5) as f64;
            let scroll = self.ram(ram::SCROLL) as f64;
            let within = if self.ram(ram::INDOOR) != 0 {
                5.0 + scroll / 64.0
            } else if self.ram(ram::LOCK) == 0 {
                9.0 + scroll / 32.0
            } else if self.ram(ram::DOOR) != 0 {
                4.5
            } else {
                self.wave_kills() as f64 * 0.5
            };
            screen * 18.0 + within
        };
        stage * 200.0 + sub
    }
}

/// Teacher calibration only (never part of the agent's observation): locate the open door of the
/// current screen by moving the player's metasprite (sprites 1-18) over a grid in cloned states
/// and holding Up until the game enters the room. Returns the hit with the largest y (the lowest
/// lane, easiest to reach), x at the middle of that row's hits.
pub fn find_door(g: &Game) -> Option<(u8, u8)> {
    let mut base = g.clone();
    for _ in 0..90 {
        if base.ram(0x4D) == 0 {
            break;
        }
        base.step(0, None);
    }
    let mut hits: Vec<(u8, u8)> = Vec::new();
    for y in (0x60..=0xB0u32).step_by(4) {
        for x in (0x10..=0xE0u32).step_by(4) {
            let mut c = base.clone();
            let dx = (x as u8).wrapping_sub(c.ram(ram::PLAYER_X));
            let dy = (y as u8).wrapping_sub(c.ram(ram::PLAYER_Y));
            for i in 0..18 {
                let o = 0x204 + 4 * i;
                if c.sim.m.ram[o] < 0xF0 {
                    c.sim.m.ram[o] = c.sim.m.ram[o].wrapping_add(dy);
                }
                c.sim.m.ram[o + 3] = c.sim.m.ram[o + 3].wrapping_add(dx);
            }
            for _ in 0..24 {
                c.step(pad::UP, None);
                if c.ram(ram::INDOOR) != 0 || c.ram(0x6E) != 0 || c.sim.fault().is_some() {
                    break;
                }
            }
            if c.sim.fault().is_none() && (c.ram(ram::INDOOR) != 0 || c.ram(0x6E) != 0) {
                hits.push((x as u8, y as u8));
            }
        }
    }
    let ymax = hits.iter().map(|h| h.1).max()?;
    let row: Vec<u8> = hits.iter().filter(|h| h.1 == ymax).map(|h| h.0).collect();
    Some((row[row.len() / 2], ymax))
}

/// Scripted teacher (arch3 §6 core loop): line up on the nearest live enemy's depth line, close
/// to 14-20 px, and jump-kick toward it; walk right when the wave is cleared; enter an open door
/// with Up; walk right indoors with jump kicks over gaps. `noise` in [0,1) picks a random action.
pub fn scripted_action(g: &Game, r: u64, noise: f64, door: Option<(u8, u8)>) -> usize {
    let u = (r >> 11) as f64 / (1u64 << 53) as f64;
    if u < noise {
        return (r % N_ACTIONS as u64) as usize;
    }
    let px = g.ram(ram::PLAYER_X) as i32;
    let py = g.ram(ram::PLAYER_Y) as i32;
    // nearest active enemy (slots 0..3; slot 0 is the boss in the arena)
    let mut best: Option<(i32, i32, i32)> = None;
    for x in 0..4 {
        let hp = g.ram(ram::SLOT_HP + x);
        let act = g.ram(ram::SLOT_ACT + x);
        let ey = g.ram(0x248 + 0x24 * x) as i32;
        let ex = g.ram(0x24B + 0x24 * x) as i32;
        let alive = (hp > 0 && act != 5) || (g.ram(ram::BOSS) != 0 && x == 0 && g.ram(ram::BOSS_DEAD) == 0);
        if !alive || ey >= 0xF0 {
            continue;
        }
        let d = (ex - px).abs() + 2 * (ey - py).abs();
        if best.map_or(true, |b| d < b.0) {
            best = Some((d, ex, ey));
        }
    }
    // boss beaten: its weapon drop is a hidden container at ($47, $93) (1:FE23) needing 5 hits; it
    // is collected on opening, and lost when the next stage loads (~350 frames)
    if g.ram(0x8F) != 0 && g.ram(0x394) != 0 && g.ram(0x39E) != 0 {
        let (tx, ty) = (0x47, 0x93);
        let h = if px < tx - 3 { pad::RIGHT } else if px > tx + 3 { pad::LEFT } else { 0 };
        let v = if py < ty - 2 { pad::DOWN } else if py > ty + 2 { pad::UP } else { 0 };
        return if h | v != 0 { dir_action(h | v) } else { 13 };
    }
    // boss fight with a strong weapon (4, else 3): select it, charge in range, release after ~80
    // frames on average (each charged shot of weapon 4 did ~1.2 knockdowns on the stage-5 boss)
    let fighting_boss = g.ram(ram::BOSS) != 0 && g.ram(ram::BOSS_DEAD) == 0;
    let want = [4u8, 3].into_iter().find(|&w| g.ram(0x440 + w as usize) > 0);
    if fighting_boss {
        if let Some(w) = want {
            let charging = g.ram(0x4D) != 0 && g.ram(0x4E) == 5;
            if charging {
                return if (r >> 7) % 20 == 0 { 0 } else { CHARGE };
            }
            if g.ram(0x60) != w && g.ram(0x4D) == 0 {
                return WEAPON_SWITCH;
            }
            if let Some((_, ex, ey)) = best {
                let (dx, dy) = (ex - px, ey - py - 5);
                if dx.abs() < 64 && dy.abs() <= 4 && g.ram(0x4D) == 0 {
                    return CHARGE;
                }
            }
        }
    }
    // outside boss fights fight bare-handed: with a weapon selected, A taps do nothing
    if !fighting_boss && g.ram(0x60) != 0 && g.ram(0x4D) == 0 && g.ram(0x8F) == 0 {
        return WEAPON_SWITCH;
    }
    let wave = g.ram(ram::LOCK) != 0 || g.ram(ram::BOSS) != 0;
    if let (Some((_, ex, ey)), true) = (best, wave) {
        let dx = ex - px;
        let dy = ey - py - 5;
        let vert = if dy > 2 { pad::DOWN } else if dy < -2 { pad::UP } else { 0 };
        let adx = dx.abs();
        let horiz = if adx > 20 {
            if dx > 0 { pad::RIGHT } else { pad::LEFT }
        } else if adx < 12 {
            if dx > 0 { pad::LEFT } else { pad::RIGHT }
        } else {
            0
        };
        if vert == 0 && horiz == 0 {
            // in range on the same line: jump kick toward the enemy (also turns to face it)
            return if dx > 0 { 14 } else { 15 };
        }
        return dir_action(horiz | vert);
    }
    if g.ram(ram::DOOR) != 0 && g.ram(ram::INDOOR) == 0 && g.ram(ram::LOCK) != 0 {
        // the door is entered with Up when the tile under the player is the stage's door tile
        // ($98C7[$0A]); go to the located door (find_door): x first on the current lane, then up
        if let Some((tx, ty)) = door {
            let (tx, ty) = (tx as i32, ty as i32);
            let h = if px < tx - 2 { pad::RIGHT } else if px > tx + 2 { pad::LEFT } else { 0 };
            let v = if h != 0 && py < ty { pad::DOWN } else if h == 0 || py > ty + 8 { pad::UP } else { 0 };
            return dir_action(h | v);
        }
        let h = if (g.frames / 512) % 2 == 0 { pad::RIGHT } else { pad::LEFT };
        return dir_action(h | pad::UP);
    }
    if g.ram(ram::INDOOR) != 0 {
        return if r % 3 == 0 { 14 } else { 4 };
    }
    4
}

fn dir_action(p: u8) -> usize {
    use pad::*;
    match p {
        0 => 0,
        UP => 1,
        DOWN => 2,
        LEFT => 3,
        RIGHT => 4,
        x if x == UP | LEFT => 5,
        x if x == UP | RIGHT => 6,
        x if x == DOWN | LEFT => 7,
        x if x == DOWN | RIGHT => 8,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn action_table_shape() {
        assert_eq!(action_pads(13), [pad::A | pad::B, pad::A | pad::B, 0, 0]);
        assert_eq!(action_pads(12), [pad::B; 4]);
        assert_eq!(action_pads(CHARGE), [pad::A; 4]);
    }
}
