//! RL environment over `Game`: structured observation (with exact local terrain/pit grid),
//! dense HWM-monotonic positive-EV reward, stall truncation, seeded power-on starts,
//! a stratified/weighted start-state pool replayed from an action log, and a threaded VecEnv.

use crate::{ram, scripted_action, Game, CHARGE, N_ACTIONS, WEAPON_SWITCH};
use cotd_sim::Rom;
use rayon::prelude::*;

/// Bump whenever the observation layout or its meaning changes (Python hashes this string).
pub const OBS_SCHEMA: &str =
    "cotd-obs-v4 g89(wx,exit,0D,prev_act) s5x16(stag,atk,rdy) haz/mplat3x3 terr9x5+mplat ext20(c6mod64,s2plat11,0C,68,mplat2x3)";
pub const N_SLOTS: usize = 5;
pub const SLOT_F: usize = 16;
pub const G_DIM: usize = 89;
pub const HAZ_DIM: usize = 9;
pub const TERR_W: usize = 9;
pub const TERR_H: usize = 5;
pub const TERR_DIM: usize = TERR_W * TERR_H;
pub const EXT_DIM: usize = 20;
pub const OBS_DIM: usize = G_DIM + N_SLOTS * SLOT_F + HAZ_DIM + TERR_DIM + EXT_DIM;

/// Per-episode summary, written when an episode ends (index constants below).
pub const INFO_DIM: usize = 17;
pub mod info {
    pub const RETURN: usize = 0;
    pub const STEPS: usize = 1;
    pub const PROGRESS: usize = 2; // high-water Game::progress (1000 = ending)
    pub const STAGE: usize = 3;
    pub const DEATHS: usize = 4;
    pub const WON: usize = 5;
    pub const FAULT: usize = 6;
    pub const START_KIND: usize = 7; // 0 power-on, 1 pool
    pub const START_PROGRESS: usize = 8;
    pub const SEED: usize = 9; // low 24 bits exact in f32
    pub const FRAMES: usize = 10;
    pub const PAUSED_STEPS: usize = 11; // agent steps that ended paused (must be 0)
    pub const OFFPLAY_STEPS: usize = 12; // agent steps that ended outside stages 1-5 gameplay
    pub const TRUNCATED: usize = 13;
    pub const GAME_OVER: usize = 14;
    pub const HP_LOST: usize = 15;
    pub const POOL_IDX: usize = 16; // -1 for power-on, else pool index
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Truncate after this many agent steps without new progress.
    pub stall_steps: u32,
    /// Probability that an automatic reset starts from the start-state pool (0 = power-on only).
    pub pool_prob: f32,
    /// Probability of repeating the previous action (training only).
    pub sticky_prob: f32,
    /// No-op actions taken after a start, uniform in 0..=max_noop (seeded).
    pub max_noop: u32,
    pub w_progress: f32,
    pub w_stage: f32,
    pub w_win: f32,
    pub w_life: f32,
    pub w_hp: f32,
    pub w_energy: f32,
    /// Paid on approaching an open door: closeness high-water per room (0..1).
    pub w_door: f32,
    /// Paid once per episode for entering each door room (stage, screen).
    pub w_room: f32,
    /// Paid for crossing indoor room world_x (px + scroll from 64..455) above HWM.
    pub w_indoor: f32,
    /// Paid once per episode for exiting each door room cleanly (lock=0, indoor=0).
    pub w_room_exit: f32,
    /// Scale for per-hit / knockdown / kill HWM combat shaping on outdoor screens & bosses.
    pub w_combat: f32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            stall_steps: 6000,
            pool_prob: 0.0,
            sticky_prob: 0.0,
            max_noop: 30,
            w_progress: 0.04,
            w_stage: 2.0,
            w_win: 25.0,
            w_life: 1.0,
            w_hp: 0.015,
            w_energy: 0.20,
            w_door: 0.4,
            w_room: 0.8,
            w_indoor: 4.5,
            w_room_exit: 2.0,
            w_combat: 1.0,
        }
    }
}

/// Open-door targets (player sprite x, y to stand on, then Up) for screens 1 and 4 of stages 1-5.
pub const DOORS: [[(u8, u8); 2]; 5] = [
    [(176, 136), (112, 136)],
    [(192, 168), (176, 168)],
    [(192, 152), (176, 152)],
    [(144, 136), (112, 136)],
    [(192, 136), (64, 136)],
];

pub fn door_target(g: &Game) -> Option<(u8, u8)> {
    let (st, sc) = (g.ram(ram::STAGE), g.ram(ram::SCREEN));
    if g.ram(ram::DOOR) == 0 || g.ram(ram::INDOOR) != 0 || g.ram(ram::LOCK) == 0 || !(1..=5).contains(&st) {
        return None;
    }
    match sc {
        1 => Some(DOORS[st as usize - 1][0]),
        4 => Some(DOORS[st as usize - 1][1]),
        _ => None,
    }
}

/// Closeness to the actual door entry point `(t.0, t.1 - 22)`: x error weighs double.
fn door_closeness(g: &Game, t: (u8, u8)) -> f64 {
    let dx = (t.0 as i32 - g.ram(ram::PLAYER_X) as i32).abs();
    let dy = (t.1 as i32 - 22 - g.ram(ram::PLAYER_Y) as i32).abs();
    1.0 - ((2 * dx + dy).min(256) as f64) / 256.0
}

/// Read exact metatile walkability/platform/pit classification from the game's own PRG tables
/// (0:F152 + 1:9A6D): +1.0 walkable/platform, 0.0 wall/solid, -1.0 pit/air.
fn terrain_at(g: &Game, sx: i32, sy: i32) -> f32 {
    if sy < 0 || sy >= 240 {
        return -1.0;
    }
    let indoor = g.ram(ram::INDOOR) != 0;
    let scroll = g.ram(ram::SCROLL) as i32;
    let screen = if indoor { 0 } else { g.ram(ram::SCREEN).min(5) as i32 };
    let wx = sx + scroll + screen * 256;
    if wx < 0 {
        return 0.0;
    }
    let col = (wx >> 4) as usize;
    let row = (sy >> 4) as usize;
    let tbl = (g.ram(0x19) as usize) | ((g.ram(0x1A) as usize) << 8);
    if tbl < 0x8000 || tbl + 2 * col + 1 >= 0x10000 {
        return 0.0;
    }
    let prg0 = &g.sim.m.prg[0];
    let prg1 = &g.sim.m.prg[1];
    let p_off = tbl - 0x8000 + 2 * col;
    let col_ptr = (prg0[p_off] as usize) | ((prg0[p_off + 1] as usize) << 8);
    if col_ptr < 0x8000 || col_ptr + row >= 0x10000 {
        return 0.0;
    }
    let tile = prg0[col_ptr - 0x8000 + row];
    let st = g.ram(ram::STAGE).min(5) as usize;
    if indoor {
        // 1:9A6D: check $FF-terminated walkable platform tile list at $9A2F[stage*2]
        let lo = prg1[0x1A2F + 2 * st] as usize;
        let hi = prg1[0x1A30 + 2 * st] as usize;
        let ptr = lo | (hi << 8);
        if ptr >= 0x8000 {
            let base = ptr - 0x8000;
            for k in 0..32 {
                if base + k >= prg1.len() {
                    break;
                }
                let v = prg1[base + k];
                if v == 0xFF {
                    break;
                }
                if v == tile {
                    return 1.0;
                }
            }
        }
        return -1.0;
    }
    if g.ram(ram::BOSS) != 0 {
        // Stage 3 boss arena pit tiles at $9A5A ($FF terminated)
        if st == 3 {
            let base = 0x1A5A;
            for k in 0..16 {
                let v = prg1[base + k];
                if v == 0xFF {
                    break;
                }
                if v == tile {
                    return -1.0;
                }
            }
        }
        let thr = prg1[0x1A29 + st];
        return if tile < thr { 1.0 } else { 0.0 };
    }
    // Outdoor stage 4 pit tiles at $9A61 ($FF terminated)
    if st == 4 {
        let base = 0x1A61;
        for k in 0..16 {
            let v = prg1[base + k];
            if v == 0xFF {
                break;
            }
            if v == tile {
                return -1.0;
            }
        }
    }
    let thr = prg1[0x1A23 + st];
    if tile < thr { 1.0 } else { 0.0 }
}

fn splitmix(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A start state: the game plus the progress it had (used as the initial high-water mark).
#[derive(Clone)]
pub struct Start {
    pub g: Game,
    pub progress: f64,
    /// Index into the action log it was replayed to (snapshots are re-derivable from power-on).
    pub action_index: usize,
}

fn quiet(g: &Game) -> bool {
    g.in_play()
        && g.ram(ram::LOAD) == 0
        && g.ram(ram::BLANK) == 0
        && g.ram(0x4D) == 0
        && g.ram(ram::PAUSE) == 0
}

/// Replay `actions` from power-on and build the start-state pool.
/// - If `every > 0`: take one quiet state every `every` actions (legacy uniform-in-time sampling).
/// - If `every == 0`: build a **stratified segment pool** capturing every outdoor screen entry,
///   open-door entry, indoor room entry/mid/exit, post-indoor scroll, boss entry/mid, and
///   post-boss weapon-drop state across all 5 stages (balanced, zero stall-segment bloat).
pub fn build_pool(rom: &Rom, actions: &[u8], every: usize) -> Vec<Start> {
    let mut g = Game::power_on(rom);
    assert!(g.start(None), "game did not start");
    let mut pool = Vec::new();
    if every > 0 {
        let mut next = 0;
        for (i, &a) in actions.iter().enumerate() {
            if i >= next && quiet(&g) && !g.won() {
                pool.push(Start { g: g.clone(), progress: g.progress(), action_index: i });
                next = i + every;
            }
            g.act(a as usize, None);
        }
        return pool;
    }
    // Stratified segment pool keyed by (stage, screen, sub_phase)
    let mut seen = std::collections::HashSet::<(u8, u8, u8)>::new();
    for (i, &a) in actions.iter().enumerate() {
        if quiet(&g) && !g.won() {
            let st = g.ram(ram::STAGE);
            let sc = g.ram(ram::SCREEN);
            let boss = g.ram(ram::BOSS) != 0;
            let bdead = g.ram(ram::BOSS_DEAD) != 0;
            let indoor = g.ram(ram::INDOOR) != 0;
            let lock = g.ram(ram::LOCK) != 0;
            let door = g.ram(ram::DOOR) != 0;
            let scr = g.ram(ram::SCROLL);
            let phase: Option<u8> = if boss {
                if bdead && g.ram(0x394) != 0 && g.ram(0x39E) != 0 {
                    Some(22) // post-boss weapon container drop
                } else if !bdead {
                    let bhp = g.ram(ram::BOSS_HP) as i8;
                    if st == 5 {
                        // Stage 5 final boss: dense stepping stones all the way to the final W3 kill shot
                        let stag = g.ram(0x3D5);
                        if bhp >= 15 {
                            Some(20)
                        } else if (11..=13).contains(&bhp) {
                            Some(21)
                        } else if (6..=8).contains(&bhp) {
                            Some(23)
                        } else if bhp == 3 {
                            Some(24)
                        } else if bhp == 2 {
                            Some(25)
                        } else if bhp == 1 {
                            Some(26)
                        } else if bhp == 0 && stag >= 6 {
                            Some(29)
                        } else if bhp == 0 && stag >= 3 {
                            Some(28)
                        } else if bhp == 0 {
                            Some(27)
                        } else {
                            None
                        }
                    } else if bhp >= 15 {
                        Some(20) // boss start
                    } else if bhp <= 9 && bhp >= 5 {
                        Some(21) // boss mid
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else if indoor {
                let px = g.ram(ram::PLAYER_X);
                let py = g.ram(ram::PLAYER_Y);
                if px < 240 && py < 190 && g.ram(0x4E) != 6 {
                    // Dense stepping-stone snapshots (every 35 px in Stage 2 moving-platform rooms, 50 px elsewhere)
                    let wx = px as u32 + scr as u32;
                    let step = if st == 2 { 35 } else { 50 };
                    let bucket = (wx / step).min(12) as u8;
                    Some(30 + bucket)
                } else {
                    None
                }
            } else if lock && door {
                Some(5) // open door ready to enter
            } else if lock {
                if g.wave_kills() == 0 {
                    Some(1) // wave start
                } else if g.wave_kills() >= 2 {
                    Some(2) // mid wave
                } else {
                    None
                }
            } else if scr < 40 {
                Some(15) // unlocked scroll right
            } else {
                None
            };
            if let Some(ph) = phase {
                let key = (st, if boss { 9 } else { sc }, ph);
                if seen.insert(key) {
                    pool.push(Start { g: g.clone(), progress: g.progress(), action_index: i });
                }
            }
        }
        g.act(a as usize, None);
    }
    pool
}

#[derive(Clone)]
pub struct Env {
    pub g: Game,
    rng: u64,
    pub seed: u64,
    hw: f64,
    hp: i32,
    lives: u8,
    stage: u8,
    max_stage: u8,
    energy34: u32,
    steps: u32,
    since: u32,
    prev_action: u8,
    ret: f32,
    deaths: u32,
    hp_lost: u32,
    paused_steps: u32,
    offplay_steps: u32,
    start_kind: u8,
    pool_idx: i32,
    start_progress: f64,
    start_frames: u64,
    // HWM shaping trackers (per-episode, zero-farmable)
    door_best: [f64; 12],
    rooms_entered: u16,
    rooms_exited: u16,
    was_indoor: bool,
    was_room_idx: usize,
    room_wx_best: [u32; 12],
    out_wx_best: [u32; 32],
    // Combat HWM per (stage, screen)
    combat_screen_key: (u8, u8),
    prev_slot_spawns: [u8; 4],
    prev_slot_hp: [u8; 4],
    prev_slot_stag: [u8; 4],
    prev_wave_kills: u32,
    was_locked: bool,
    waves_cleared: u32,
    screen_combat_cur: f64,
    screen_combat_hw: [f64; 32],
    // Boss HWM per stage (1..=5)
    boss_dmg_hw: [f64; 6],
    boss_dead_paid: u8,
    prev_drop_hp: u8,
    drop_paid: [u8; 6],
    drop_close_best: [f64; 6],
    s5_w_sel_paid: u8,
    prev_charge_gauge: u8,
    live_cap_mask: u8,
}

impl Env {
    fn snapshot_counters(&mut self) {
        let g = &self.g;
        self.hp = (g.ram(ram::HP) as i8).clamp(0, 16) as i32;
        self.lives = g.ram(ram::LIVES);
        self.stage = g.ram(ram::STAGE);
        self.energy34 = g.ram(0x443) as u32 + g.ram(0x444) as u32;
        for x in 0..4 {
            self.prev_slot_spawns[x] = g.ram(ram::SLOT_SPAWNS + x);
            self.prev_slot_hp[x] = g.ram(ram::SLOT_HP + x);
            self.prev_slot_stag[x] = g.ram(0x3D5 + x);
        }
        self.prev_wave_kills = g.wave_kills();
        self.prev_drop_hp = if g.ram(0x8F) != 0 && g.ram(0x394) != 0 {
            g.ram(0x39E)
        } else {
            0
        };
        self.prev_charge_gauge = g.ram(0x0D);
    }

    fn room_idx(g: &Game) -> usize {
        let st = g.ram(ram::STAGE).clamp(1, 5) as usize - 1;
        st * 2 + (g.ram(ram::SCREEN) >= 3) as usize
    }

    fn screen_idx(g: &Game) -> usize {
        let st = g.ram(ram::STAGE).clamp(1, 5) as usize - 1;
        let sc = g.ram(ram::SCREEN).min(5) as usize;
        st * 6 + sc
    }

    fn boss_dmg_now(g: &Game) -> f64 {
        if g.ram(ram::BOSS) == 0 {
            return 0.0;
        }
        if g.ram(ram::BOSS_DEAD) != 0 {
            return 17.0;
        }
        let bhp = (g.ram(ram::BOSS_HP) as i8).clamp(-1, 16) as f64;
        let thr = (g.ram(0x3B3) as f64 + 1.0).max(1.0);
        let hits = (g.ram(0x3D5) as f64 / thr).min(0.99);
        (16.0 - bhp + hits).clamp(0.0, 17.0)
    }

    fn begin(g: Game, seed: u64, kind: u8, pool_idx: i32, cfg: &Config) -> Env {
        let mut e = Env {
            g,
            rng: seed ^ 0xC07D_0000_0000_0000,
            seed,
            hw: 0.0,
            hp: 0,
            lives: 0,
            stage: 0,
            max_stage: 1,
            energy34: 0,
            steps: 0,
            since: 0,
            prev_action: 0,
            ret: 0.0,
            deaths: 0,
            hp_lost: 0,
            paused_steps: 0,
            offplay_steps: 0,
            start_kind: kind,
            pool_idx,
            start_progress: 0.0,
            start_frames: 0,
            door_best: [0.0; 12],
            rooms_entered: 0,
            rooms_exited: 0,
            was_indoor: false,
            was_room_idx: 0,
            room_wx_best: [64; 12],
            out_wx_best: [64; 32],
            combat_screen_key: (0, 0),
            prev_slot_spawns: [0; 4],
            prev_slot_hp: [0; 4],
            prev_slot_stag: [0; 4],
            prev_wave_kills: 0,
            was_locked: false,
            waves_cleared: 0,
            screen_combat_cur: 0.0,
            screen_combat_hw: [0.0; 32],
            boss_dmg_hw: [0.0; 6],
            boss_dead_paid: 0,
            prev_drop_hp: 0,
            drop_paid: [0; 6],
            drop_close_best: [0.0; 6],
            s5_w_sel_paid: 0,
            prev_charge_gauge: 0,
            live_cap_mask: 0,
        };
        if kind == 0 && cfg.max_noop > 0 {
            let noop = (splitmix(&mut e.rng) % (cfg.max_noop as u64 + 1)) as usize;
            for _ in 0..noop {
                e.g.act(0, None);
            }
        }
        e.hw = e.g.progress();
        e.start_progress = e.hw;
        e.start_frames = e.g.frames;
        e.max_stage = e.g.ram(ram::STAGE).clamp(1, 6);
        e.was_indoor = e.g.ram(ram::INDOOR) != 0;
        e.was_room_idx = Self::room_idx(&e.g);
        if e.was_indoor {
            let ri = e.was_room_idx;
            let wx = e.g.ram(ram::PLAYER_X) as u32 + e.g.ram(ram::SCROLL) as u32;
            e.room_wx_best[ri] = wx.max(64);
            e.rooms_entered |= 1u16 << ri;
        }
        if let Some(t) = door_target(&e.g) {
            let ri = Self::room_idx(&e.g);
            e.door_best[ri] = door_closeness(&e.g, t);
        }
        if e.g.ram(ram::INDOOR) == 0 && e.g.ram(ram::BOSS) == 0 && e.g.ram(ram::LOCK) == 0 {
            let si = Self::screen_idx(&e.g);
            let wx = e.g.ram(ram::PLAYER_X) as u32 + e.g.ram(ram::SCROLL) as u32;
            e.out_wx_best[si] = wx.max(64);
        }
        if e.g.ram(ram::BOSS) != 0 {
            let st = e.g.ram(ram::STAGE).clamp(1, 5) as usize;
            e.boss_dmg_hw[st] = Self::boss_dmg_now(&e.g);
            if e.g.ram(ram::BOSS_DEAD) != 0 {
                e.boss_dead_paid |= 1u8 << st;
            }
        }
        e.combat_screen_key = (e.g.ram(ram::STAGE), e.g.ram(ram::SCREEN));
        e.was_locked = e.g.ram(ram::LOCK) != 0 && e.g.ram(ram::DOOR) == 0 && e.g.ram(ram::BOSS) == 0 && e.g.ram(ram::INDOOR) == 0;
        // Pre-mark all earlier screens & rooms as already cleared so dying in an indoor pit
        // (which restarts the stage at screen 0) can NEVER re-farm earlier outdoor combat/door rewards!
        {
            let cur_st = e.g.ram(ram::STAGE).clamp(1, 5) as usize;
            let cur_sc = e.g.ram(ram::SCREEN).min(5) as usize;
            let cur_in = e.g.ram(ram::INDOOR) != 0;
            let cur_boss = e.g.ram(ram::BOSS) != 0;
            let cur_door = e.g.ram(ram::DOOR) != 0;
            let cur_lock = e.g.ram(ram::LOCK) != 0;
            let cur_si = (cur_st - 1) * 6 + cur_sc;
            // All screens strictly before cur_si (or all screens of cur_st if in boss arena)
            let pre_end = if cur_boss { cur_st * 6 } else if cur_in || cur_door || !cur_lock { cur_si + 1 } else { cur_si };
            for si in 0..pre_end.min(30) {
                e.screen_combat_hw[si] = 12.0;
                e.waves_cleared |= 1u32 << si;
                if si < cur_si || cur_boss || cur_in {
                    e.out_wx_best[si] = 512;
                }
            }
            // All earlier rooms (and current room's door/entry if already indoor)
            for st_i in 1..=cur_st {
                for &(r_sc, r_off) in &[(1usize, 0usize), (4usize, 1usize)] {
                    let ri = (st_i - 1) * 2 + r_off;
                    let past_stage = st_i < cur_st || cur_boss;
                    let past_room = past_stage || (st_i == cur_st && (cur_sc > r_sc || (cur_sc == r_sc && !cur_in && !cur_door && !cur_lock)));
                    let in_this_room = st_i == cur_st && cur_sc == r_sc && cur_in;
                    if past_room {
                        e.door_best[ri] = 1.0;
                        e.rooms_entered |= 1u16 << ri;
                        e.room_wx_best[ri] = 512;
                        e.rooms_exited |= 1u16 << ri;
                    } else if in_this_room {
                        e.door_best[ri] = 1.0;
                        e.rooms_entered |= 1u16 << ri;
                    }
                }
            }
        }
        e.snapshot_counters();
        e
    }

    pub fn power_on(base: &Game, seed: u64, cfg: &Config) -> Env {
        let mut g = base.clone();
        for _ in 0..(seed % 61) {
            g.step(0, None);
        }
        assert!(g.start(None), "game did not start");
        Env::begin(g, seed, 0, -1, cfg)
    }

    pub fn from_pool(s: &Start, pool_idx: usize, seed: u64, cfg: &Config) -> Env {
        let mut e = Env::begin(s.g.clone(), seed, 1, pool_idx as i32, cfg);
        e.start_progress = s.progress.max(e.start_progress);
        e.hw = e.start_progress;
        e
    }

    pub fn mask(&self, out: &mut [u8]) {
        for m in out.iter_mut() {
            *m = 1;
        }
        let g = &self.g;
        let any_weapon = (0x441..=0x444).any(|a| g.ram(a) > 0);
        if !any_weapon && g.ram(0x60) == 0 {
            out[WEAPON_SWITCH] = 0;
        }
    }

    /// One agent step. Returns (reward, terminated, truncated).
    pub fn step(&mut self, mut a: usize, cfg: &Config) -> (f32, bool, bool) {
        let u = (splitmix(&mut self.rng) >> 11) as f64 / (1u64 << 53) as f64;
        if u < cfg.sticky_prob as f64 {
            a = self.prev_action as usize;
        }
        self.prev_action = a as u8;
        self.g.act(a, None);
        self.steps += 1;
        let g = &self.g;
        if g.sim.fault().is_some() {
            return (0.0, false, true);
        }
        let mut r = 0.0f64;
        let mut made_progress = false;

        if g.ram(ram::PAUSE) != 0 {
            self.paused_steps += 1;
        }
        if !g.in_play() && !g.won() && !g.game_over() {
            self.offplay_steps += 1;
        }

        // 1. Canonical high-water progress
        let p = g.progress();
        if p > self.hw + 1e-9 {
            r += (p - self.hw) * cfg.w_progress as f64;
            self.hw = p;
            made_progress = true;
        }

        // 2. Stage advance (HWM)
        let stage = g.ram(ram::STAGE);
        if stage > self.max_stage && stage <= 6 {
            r += cfg.w_stage as f64 * (stage - self.max_stage) as f64;
            self.max_stage = stage;
            made_progress = true;
        }

        // 3. Lives and HP
        let lives = g.ram(ram::LIVES);
        if lives < self.lives {
            r -= cfg.w_life as f64 * (self.lives - lives) as f64;
            self.deaths += (self.lives - lives) as u32;
        }
        let hp = (g.ram(ram::HP) as i8).clamp(0, 16) as i32;
        if hp < self.hp && lives == self.lives {
            r -= cfg.w_hp as f64 * (self.hp - hp) as f64;
            self.hp_lost += (self.hp - hp) as u32;
        }

        // 4. Outdoor combat dense HWM shaping (hits, knockdowns, kills — non-farmable across deaths)
        let indoor = g.ram(ram::INDOOR) != 0;
        let boss = g.ram(ram::BOSS) != 0;
        let sc_key = (stage, g.ram(ram::SCREEN));
        if sc_key != self.combat_screen_key || lives < self.lives {
            self.combat_screen_key = sc_key;
            self.screen_combat_cur = 0.0;
        } else if !indoor && !boss && g.ram(ram::LOCK) != 0 && g.ram(ram::DOOR) == 0 && (1..=5).contains(&stage) {
            let mut delta = 0.0f64;
            for x in 0..4 {
                let sp = g.ram(ram::SLOT_SPAWNS + x);
                let shp = g.ram(ram::SLOT_HP + x);
                let stag = g.ram(0x3D5 + x);
                if sp == self.prev_slot_spawns[x] && sp > 0 {
                    if shp < self.prev_slot_hp[x] {
                        delta += 0.10 * (self.prev_slot_hp[x] - shp) as f64;
                    } else if shp == self.prev_slot_hp[x] && shp > 0 && stag > self.prev_slot_stag[x] {
                        delta += 0.025 * (stag - self.prev_slot_stag[x]) as f64;
                    }
                }
            }
            let wk = g.wave_kills();
            if wk > self.prev_wave_kills {
                delta += 0.20 * (wk - self.prev_wave_kills) as f64;
            }
            if delta > 0.0 {
                let si = Self::screen_idx(g);
                self.screen_combat_cur = (self.screen_combat_cur + delta).min(12.0);
                if self.screen_combat_cur > self.screen_combat_hw[si] {
                    r += cfg.w_combat as f64 * (self.screen_combat_cur - self.screen_combat_hw[si]);
                    self.screen_combat_hw[si] = self.screen_combat_cur;
                    made_progress = true;
                }
            }
        }
        // Wave-clear bonus (paid once per screen when outdoor wave lock drops or door opens)
        let locked_wave = !indoor && !boss && g.ram(ram::LOCK) != 0 && g.ram(ram::DOOR) == 0 && (1..=5).contains(&stage);
        if self.was_locked && !locked_wave && !indoor && !boss && lives == self.lives && sc_key == self.combat_screen_key {
            let si = Self::screen_idx(g);
            let bit = 1u32 << si;
            if self.waves_cleared & bit == 0 {
                self.waves_cleared |= bit;
                r += cfg.w_combat as f64 * 0.6;
                made_progress = true;
            }
        }
        self.was_locked = locked_wave;

        // 5. Boss combat dense HWM shaping + Stage 5 W4/W3 charge guidance + post-boss drop collection
        if boss && (1..=5).contains(&stage) {
            let st_i = stage as usize;
            let bd = Self::boss_dmg_now(g);
            if bd > self.boss_dmg_hw[st_i] + 1e-6 {
                let mult = if stage == 5 { 0.80 } else { 0.25 };
                r += cfg.w_combat as f64 * mult * (bd - self.boss_dmg_hw[st_i]);
                self.boss_dmg_hw[st_i] = bd;
                made_progress = true;
            }
            if stage == 5 && g.ram(ram::BOSS_DEAD) == 0 {
                let w = g.ram(0x60);
                let e4 = g.ram(0x444);
                let e3 = g.ram(0x443);
                // One-time bonus for selecting W4 (or W3 once W4 is spent)
                if e4 > 0 && w == 4 && (self.s5_w_sel_paid & 1) == 0 {
                    self.s5_w_sel_paid |= 1;
                    r += 0.50;
                } else if e4 == 0 && e3 > 0 && w == 3 && (self.s5_w_sel_paid & 2) == 0 {
                    self.s5_w_sel_paid |= 2;
                    r += 0.50;
                }
            }
            if g.ram(ram::BOSS_DEAD) != 0 {
                let bit = 1u8 << st_i;
                if self.boss_dead_paid & bit == 0 {
                    self.boss_dead_paid |= bit;
                    r += cfg.w_combat as f64 * 2.0;
                    made_progress = true;
                }
                if g.ram(0x394) != 0 && (stage == 3 || stage == 4) {
                    let px = g.ram(ram::PLAYER_X) as i32;
                    let py = g.ram(ram::PLAYER_Y) as i32;
                    let dc = 1.0 - (((0x47 - px).abs() + (0x93 - py).abs()).min(256) as f64) / 256.0;
                    if dc > self.drop_close_best[st_i] {
                        r += 0.80 * (dc - self.drop_close_best[st_i]);
                        self.drop_close_best[st_i] = dc;
                    }
                    let dhp = g.ram(0x39E);
                    if self.prev_drop_hp > 0 && dhp < self.prev_drop_hp && self.drop_paid[st_i] < 5 {
                        let hits = (self.prev_drop_hp - dhp).min(5 - self.drop_paid[st_i]);
                        self.drop_paid[st_i] += hits;
                        r += cfg.w_combat as f64 * 0.40 * hits as f64;
                        made_progress = true;
                    }
                }
            }
        }

        // 6. Door approach (HWM per room)
        if let Some(t) = door_target(g) {
            let ri = Self::room_idx(g);
            let c = door_closeness(g, t);
            if c > self.door_best[ri] {
                r += cfg.w_door as f64 * (c - self.door_best[ri]);
                self.door_best[ri] = c;
                if c > self.door_best[ri] - 0.001 {
                    // keep stall alive only when meaningfully advancing
                }
            }
        }

        // 7. Indoor room entry, continuous world_x (px + scroll) traversal, and clean exit
        let ri = Self::room_idx(g);
        if indoor && !self.was_indoor {
            let bit = 1u16 << ri;
            if self.rooms_entered & bit == 0 {
                self.rooms_entered |= bit;
                r += cfg.w_room as f64;
                made_progress = true;
            }
            self.room_wx_best[ri] = self.room_wx_best[ri].max(64);
        }
        if indoor {
            let px = g.ram(ram::PLAYER_X);
            let py = g.ram(ram::PLAYER_Y);
            // Ignore hidden/transition/falling sprite positions (no wx reward for leaping into abyss)
            if px < 240 && py < 192 && g.ram(0x4E) != 6 {
                let wx = px as u32 + g.ram(ram::SCROLL) as u32;
                if wx > self.room_wx_best[ri] {
                    let dw = wx - self.room_wx_best[ri];
                    r += cfg.w_indoor as f64 * dw as f64 / 390.0;
                    self.room_wx_best[ri] = wx;
                    made_progress = true;
                }
            }
        }
        if !indoor && self.was_indoor && !boss && g.ram(ram::LOCK) == 0 && g.ram(ram::DOOR) == 0 && lives == self.lives {
            let bit = 1u16 << self.was_room_idx;
            if self.rooms_exited & bit == 0 {
                self.rooms_exited |= bit;
                r += cfg.w_room_exit as f64;
                made_progress = true;
            }
        }
        self.was_indoor = indoor;
        self.was_room_idx = ri;

        // 8. Outdoor unlocked horizontal advance (px + scroll from 64..416) so walking right pays immediately
        if !indoor && !boss && g.ram(ram::LOCK) == 0 && (1..=5).contains(&stage) {
            let px = g.ram(ram::PLAYER_X);
            if px < 240 {
                let si = Self::screen_idx(g);
                let wx = px as u32 + g.ram(ram::SCROLL) as u32;
                if wx > self.out_wx_best[si] {
                    let dw = wx - self.out_wx_best[si];
                    r += 0.25 * dw as f64 / 352.0;
                    self.out_wx_best[si] = wx;
                    made_progress = true;
                }
            }
        }

        // 9. Weapon 3 & 4 energy pickup (and penalize wasting W3/W4 before Stage 5 boss)
        let e34 = g.ram(0x443) as u32 + g.ram(0x444) as u32;
        if e34 > self.energy34 {
            r += cfg.w_energy as f64 * (e34 - self.energy34) as f64;
            made_progress = true;
        } else if e34 < self.energy34 && !(stage == 5 && boss) {
            r -= cfg.w_energy as f64 * 1.2 * (self.energy34 - e34) as f64;
        }

        // 10. Win / Game Over / Stall (anti-cowardice: stalling & game-over both carry -3.0 so passive stalling is strictly dominated)
        let won = g.won();
        if won {
            r += cfg.w_win as f64;
            made_progress = true;
        }
        if made_progress {
            self.since = 0;
        } else {
            self.since += 1;
            if self.since > 250 {
                r -= 0.001;
            }
        }
        let over = g.game_over();
        let term = won || over;
        let trunc = !term && self.since >= cfg.stall_steps;
        if over {
            r -= 3.0;
        } else if trunc {
            r -= 3.0;
        }
        self.snapshot_counters();
        let r = r as f32;
        self.ret += r;
        (r, term, trunc)
    }

    pub fn write_info(&self, trunc: bool, out: &mut [f32]) {
        let g = &self.g;
        out[info::RETURN] = self.ret;
        out[info::STEPS] = self.steps as f32;
        out[info::PROGRESS] = self.hw as f32;
        out[info::STAGE] = g.ram(ram::STAGE) as f32;
        out[info::DEATHS] = self.deaths as f32;
        out[info::WON] = g.won() as u8 as f32;
        out[info::FAULT] = g.sim.fault().is_some() as u8 as f32;
        out[info::START_KIND] = self.start_kind as f32;
        out[info::START_PROGRESS] = self.start_progress as f32;
        out[info::SEED] = (self.seed & 0xFF_FFFF) as f32;
        out[info::FRAMES] = (g.frames - self.start_frames) as f32;
        out[info::PAUSED_STEPS] = self.paused_steps as f32;
        out[info::OFFPLAY_STEPS] = self.offplay_steps as f32;
        out[info::TRUNCATED] = trunc as u8 as f32;
        out[info::GAME_OVER] = g.game_over() as u8 as f32;
        out[info::HP_LOST] = self.hp_lost as f32;
        out[info::POOL_IDX] = self.pool_idx as f32;
    }

    /// Scripted teacher's action (baseline and diagnostics; never part of the observation).
    pub fn teacher(&mut self, noise: f64) -> usize {
        let r = splitmix(&mut self.rng);
        scripted_action(&self.g, r, noise, door_target(&self.g))
    }

    pub fn write_obs(&self, cfg: &Config, o: &mut [f32]) {
        debug_assert_eq!(o.len(), OBS_DIM);
        for v in o.iter_mut() {
            *v = 0.0;
        }
        let g = &self.g;
        let b = |a: usize| g.ram(a) as f32;
        let stage = g.ram(ram::STAGE);
        if (1..=5).contains(&stage) {
            o[stage as usize - 1] = 1.0;
        }
        o[5 + (g.ram(ram::SCREEN).min(5) as usize)] = 1.0;
        let scroll = b(ram::SCROLL);
        o[11] = scroll / 256.0;
        o[12] = (g.ram(ram::LOCK) != 0) as u8 as f32;
        o[13] = (g.ram(ram::DOOR) != 0) as u8 as f32;
        let indoor = g.ram(ram::INDOOR) != 0;
        o[14] = indoor as u8 as f32;
        let boss = g.ram(ram::BOSS) != 0;
        o[15] = boss as u8 as f32;
        o[16] = (g.ram(ram::BOSS_DEAD) != 0) as u8 as f32;
        o[17] = (g.ram(ram::BOSS_HP) as i8) as f32 / 16.0;
        o[18] = (b(0x3D5) / (b(0x3B3) + 1.0)).min(1.0);
        o[19] = (g.ram(ram::HP) as i8).clamp(0, 16) as f32 / 16.0;
        o[20] = b(ram::LIVES) / 6.0;
        o[21 + (g.ram(0x60).min(4) as usize)] = 1.0;
        for w in 0..4 {
            o[26 + w] = b(0x441 + w) / 16.0;
        }
        o[30] = (g.ram(0x4D) != 0) as u8 as f32;
        o[31 + (g.ram(0x4E).min(9) as usize)] = 1.0;
        o[41] = (g.ram(0x69) != 0) as u8 as f32;
        o[42] = (g.ram(0xA0) != 0) as u8 as f32;
        o[43] = b(0x7A) / 5.0;
        let px = g.ram(ram::PLAYER_X) as f32;
        let py = g.ram(ram::PLAYER_Y) as f32;
        o[44] = px / 256.0;
        o[45] = py / 256.0;
        o[46] = (px + scroll) / 512.0;
        o[47] = ((g.ram(0xAE) as i32 - g.ram(ram::PLAYER_Y) as i32).clamp(-64, 64) as f32) / 64.0;
        o[48] = (g.ram(0x3F) != 0) as u8 as f32;
        o[49] = (b(0x41) / 20.0).min(2.0);
        o[50] = (b(0x9D) / 64.0).min(2.0);
        o[51] = (b(0x0D) / 60.0).min(2.0);
        o[52] = (g.ram(ram::LOAD) != 0 || g.ram(ram::BLANK) != 0) as u8 as f32;
        o[53] = (g.ram(0x6E) != 0) as u8 as f32;
        o[54] = (g.ram(0x70) != 0) as u8 as f32;
        o[55] = b(0xAB) / 2.0;
        o[56] = (self.since as f32 / cfg.stall_steps.max(1) as f32).min(1.0);
        let c6 = g.ram(ram::C6);
        for k in 0..6 {
            o[57 + k] = ((c6 >> k) & 1) as f32;
        }
        let drop = g.ram(0x8F) != 0 && g.ram(0x394) != 0 && g.ram(0x39E) != 0;
        o[63] = drop as u8 as f32;
        if drop {
            o[64] = (0x47 as f32 - px) / 128.0;
            o[65] = (0x93 as f32 - py) / 128.0;
        }
        if let Some((tx, ty)) = door_target(g) {
            o[66] = (tx as f32 - px) / 128.0;
            o[67] = ((ty as f32 - 22.0) - py) / 128.0;
        }
        if indoor {
            o[68] = (g.ram(ram::SCROLL) >= 254) as u8 as f32;
            o[69] = (195.0 - px) / 128.0;
            o[70] = (148.0 - py) / 128.0;
        }
        let pa = (self.prev_action as usize).min(N_ACTIONS - 1);
        o[71 + pa] = 1.0;

        // 5 object slots x 16 features
        for x in 0..N_SLOTS {
            let s = &mut o[G_DIM + x * SLOT_F..G_DIM + (x + 1) * SLOT_F];
            let hp = g.ram(ram::SLOT_HP + x);
            let act = g.ram(ram::SLOT_ACT + x);
            let ey = g.ram(0x248 + 0x24 * x);
            let ex = g.ram(0x24B + 0x24 * x);
            let active = (hp > 0 && act != 5)
                || (boss && x == 0 && g.ram(ram::BOSS_DEAD) == 0)
                || (x == 4 && (g.ram(0x394) != 0 && (hp > 0 || ey < 0xF0)));
            s[0] = active as u8 as f32;
            s[1] = hp as f32 / 8.0;
            s[2] = (b(0x3D5 + x) / (b(0x3B3 + x) + 1.0)).min(1.0);
            s[3] = act as f32 / 38.0;
            s[4] = (act == 0) as u8 as f32;
            s[5] = (act == 4) as u8 as f32;
            s[6] = (act == 5) as u8 as f32;
            s[7] = (0x17..=0x24).contains(&act) as u8 as f32;
            s[8] = g.ram(ram::SLOT_KIND + x) as f32 / 12.0;
            s[9] = g.ram(ram::SLOT_SPAWNS + x) as f32 / 2.0;
            if active && ey < 0xF0 {
                s[10] = (ex as f32 - px) / 128.0;
                s[11] = (ey as f32 - py) / 128.0;
            }
            s[12] = (g.ram(0x39F + x) != 0) as u8 as f32;
            s[13] = (ey < 0xF0) as u8 as f32;
            s[14] = ((c6 & g.ram(0x3AF + x)) == 0) as u8 as f32;
            s[15] = if x == 4 {
                g.ram(0x3C0 + x) as f32 / 8.0
            } else {
                (g.ram(0x3AB + x) as f32 / 64.0).min(2.0)
            };
        }

        // Boss hazard sprites (when boss) OR nearest 5 indoor moving platforms/hazards (3 here + 2 in ext)
        let haz_base = G_DIM + N_SLOTS * SLOT_F;
        let mut indoor_cands: [(i32, f32, f32); 16] = [(i32::MAX, 0.0, 0.0); 16];
        let mut indoor_nc = 0usize;
        if boss {
            for (i, &oy) in [0x26Cusize, 0x290, 0x2B4].iter().enumerate() {
                let hy = g.ram(oy);
                let hx = g.ram(oy + 3);
                let vis = hy < 0xF0;
                o[haz_base + 3 * i] = vis as u8 as f32;
                if vis {
                    o[haz_base + 3 * i + 1] = (hx as f32 - px) / 128.0;
                    o[haz_base + 3 * i + 2] = (hy as f32 - py) / 128.0;
                }
            }
        } else if indoor {
            // Collect left-half moving platform / indoor sprite anchors (tiles 197 on st2, or any non-pot <225)
            for si in 19..64 {
                let base = 0x200 + 4 * si;
                let sy = g.ram(base);
                let tile = g.ram(base + 1);
                let sx = g.ram(base + 3);
                let keep = if stage == 2 { tile == 197 } else { tile < 225 && (si % 2 == 1) };
                if sy < 0xF0 && keep && indoor_nc < indoor_cands.len() {
                    let dx = sx as i32 - px as i32;
                    let dy = sy as i32 - (py as i32 + 24);
                    // Prefer platforms slightly ahead or underneath the player
                    let dist = if dx < -24 { 200 + dx.abs() } else { dx.abs() + dy.abs() };
                    indoor_cands[indoor_nc] = (dist, dx as f32 / 128.0, dy as f32 / 128.0);
                    indoor_nc += 1;
                }
            }
            indoor_cands[..indoor_nc].sort_by_key(|c| c.0);
            for i in 0..3.min(indoor_nc) {
                o[haz_base + 3 * i] = 1.0;
                o[haz_base + 3 * i + 1] = indoor_cands[i].1;
                o[haz_base + 3 * i + 2] = indoor_cands[i].2;
            }
        }

        // 9x5 local walkability/platform/pit grid around player feet (+ Stage 2 OAM moving platforms!)
        let terr_base = haz_base + HAZ_DIM;
        let ipx = g.ram(ram::PLAYER_X) as i32 + 8;
        let ipy = g.ram(ram::PLAYER_Y) as i32 + 24;
        let dxs = [-32, -16, 0, 16, 32, 48, 64, 80, 96];
        let dys = [-32, -16, 0, 16, 32];
        let mut ti = 0;
        for &dy in &dys {
            for &dx in &dxs {
                o[terr_base + ti] = terrain_at(g, ipx + dx, ipy + dy);
                ti += 1;
            }
        }
        if indoor && stage == 2 {
            for si in 19..64 {
                let base = 0x200 + 4 * si;
                let sy = g.ram(base);
                let tile = g.ram(base + 1);
                if sy < 0xF0 && (tile == 197 || tile == 198) {
                    let sx = g.ram(base + 3) as i32 + 4;
                    let gy = sy as i32;
                    for (ri, &dy) in dys.iter().enumerate() {
                        if (gy - (ipy + dy)).abs() <= 10 {
                            for (ci, &dx) in dxs.iter().enumerate() {
                                if (sx - (ipx + dx)).abs() <= 10 {
                                    o[terr_base + ri * TERR_W + ci] = 1.0;
                                }
                            }
                        }
                    }
                }
            }
        }

        // v4 extension (20 floats): c6%64 tick countdown, 11 Stage 2 platform phases ($0445..$044F),
        // weapon charge seconds ($0C) & power ($68), plus 2 more nearest indoor moving platforms.
        let ext_base = terr_base + TERR_DIM;
        o[ext_base] = (c6 & 63) as f32 / 64.0;
        if indoor && stage == 2 {
            for k in 0..11 {
                o[ext_base + 1 + k] = g.ram(0x445 + k) as f32 / 5.0;
            }
        }
        o[ext_base + 12] = (g.ram(0x0C) as f32 / 3.0).min(1.0);
        o[ext_base + 13] = (g.ram(0x68) as f32 / 40.0).min(1.0);
        if indoor {
            for i in 0..2 {
                let ci = 3 + i;
                if ci < indoor_nc {
                    o[ext_base + 14 + 3 * i] = 1.0;
                    o[ext_base + 14 + 3 * i + 1] = indoor_cands[ci].1;
                    o[ext_base + 14 + 3 * i + 2] = indoor_cands[ci].2;
                }
            }
        }
    }
}

fn sample_pool_idx(cdf: &[f64], lo: usize, hi: usize, u: f64) -> usize {
    if hi <= lo + 1 {
        return lo;
    }
    let c0 = if lo == 0 { 0.0 } else { cdf[lo - 1] };
    let c1 = cdf[hi - 1];
    let span = c1 - c0;
    if span <= 1e-12 {
        return lo + ((u * (hi - lo) as f64) as usize).min(hi - lo - 1);
    }
    let target = c0 + u * span;
    let slice = &cdf[lo..hi];
    let pos = slice.partition_point(|&v| v < target);
    lo + pos.min(hi - lo - 1)
}

/// Start an episode for `seed`: from `pool` with probability `cfg.pool_prob`, else power-on.
pub fn make_env(
    base: &Game,
    pool: &[Start],
    cdf: &[f64],
    lo: usize,
    hi: usize,
    cfg: &Config,
    seed: u64,
) -> Env {
    let mut r = seed ^ 0x5EED;
    let u = (splitmix(&mut r) >> 11) as f64 / (1u64 << 53) as f64;
    if u < cfg.pool_prob as f64 && hi > lo {
        let u2 = (splitmix(&mut r) >> 11) as f64 / (1u64 << 53) as f64;
        let k = sample_pool_idx(cdf, lo, hi, u2);
        Env::from_pool(&pool[k], k, seed, cfg)
    } else {
        Env::power_on(base, seed, cfg)
    }
}

/// Vectorized environment with automatic resets and optional deterministic on-policy Stage-5 buffer.
pub struct VecEnv {
    pub envs: Vec<Env>,
    pub cfg: Config,
    base: Game,
    pool: Vec<Start>,
    pool_cdf: Vec<f64>,
    pool_lo: usize,
    pool_hi: usize,
    live_s5: [Vec<Start>; 3],
    live_cur: [usize; 3],
    live_s5_prob: f32,
    next_seed: Vec<u64>,
    threads: rayon::ThreadPool,
}

const LIVE_S5_CAP: usize = 256;

#[allow(clippy::too_many_arguments)]
fn make_env_live(
    base: &Game,
    pool: &[Start],
    cdf: &[f64],
    lo: usize,
    hi: usize,
    live_s5: &[Vec<Start>; 3],
    live_prob: f32,
    cfg: &Config,
    seed: u64,
) -> Env {
    if live_prob > 0.0 {
        let mut r = seed ^ 0x11CE_5555;
        let u = (splitmix(&mut r) >> 11) as f64 / (1u64 << 53) as f64;
        if u < live_prob as f64 {
            let mut non_empty = [0usize; 3];
            let mut nb = 0usize;
            for b in 0..3 {
                if !live_s5[b].is_empty() {
                    non_empty[nb] = b;
                    nb += 1;
                }
            }
            if nb > 0 {
                let bi = non_empty[(splitmix(&mut r) as usize) % nb];
                let buf = &live_s5[bi];
                let si = (splitmix(&mut r) as usize) % buf.len();
                return Env::from_pool(&buf[si], 1000 + bi, seed, cfg);
            }
        }
    }
    make_env(base, pool, cdf, lo, hi, cfg, seed)
}

impl VecEnv {
    pub fn new(rom: &Rom, n: usize, cfg: Config, pool: Vec<Start>, threads: usize) -> VecEnv {
        let threads = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .stack_size(64 << 20)
            .build()
            .expect("thread pool");
        let base = Game::power_on(rom);
        let np = pool.len();
        let pool_cdf: Vec<f64> = (1..=np).map(|i| i as f64).collect();
        let mut v = VecEnv {
            envs: Vec::new(),
            cfg,
            base,
            pool,
            pool_cdf,
            pool_lo: 0,
            pool_hi: np,
            live_s5: [Vec::new(), Vec::new(), Vec::new()],
            live_cur: [0; 3],
            live_s5_prob: 0.0,
            next_seed: vec![0; n],
            threads,
        };
        let seeds: Vec<u64> = (0..n as u64).collect();
        v.reset(&seeds);
        v
    }

    pub fn set_live_s5_prob(&mut self, p: f32) {
        self.live_s5_prob = p.clamp(0.0, 0.95);
    }

    pub fn n(&self) -> usize {
        self.next_seed.len()
    }

    pub fn pool_len(&self) -> usize {
        self.pool.len()
    }

    pub fn set_pool_range(&mut self, lo: usize, hi: usize) {
        self.pool_lo = lo.min(self.pool.len());
        self.pool_hi = hi.clamp(self.pool_lo, self.pool.len());
    }

    pub fn set_pool_weights(&mut self, w: &[f32]) {
        assert_eq!(w.len(), self.pool.len());
        let mut acc = 0.0f64;
        self.pool_cdf.clear();
        for &wi in w {
            acc += (wi.max(0.0)) as f64;
            self.pool_cdf.push(acc);
        }
    }

    pub fn pool_progress(&self, i: usize) -> f64 {
        self.pool[i].progress
    }

    pub fn reset(&mut self, seeds: &[u64]) {
        let n = seeds.len();
        let (base, pool, cdf, lo, hi, cfg) = (
            &self.base,
            &self.pool,
            &self.pool_cdf,
            self.pool_lo,
            self.pool_hi,
            &self.cfg,
        );
        let envs: Vec<Env> = self
            .threads
            .install(|| seeds.par_iter().map(|&s| make_env(base, pool, cdf, lo, hi, cfg, s)).collect());
        self.envs = envs;
        self.next_seed = seeds.iter().map(|&s| s + n as u64).collect();
    }

    pub fn write_obs(&self, obs: &mut [f32], mask: &mut [u8]) {
        let cfg = &self.cfg;
        let envs = &self.envs;
        self.threads.install(|| {
            obs.par_chunks_mut(OBS_DIM)
                .zip(mask.par_chunks_mut(N_ACTIONS))
                .zip(envs.par_iter())
                .for_each(|((o, m), e)| {
                    e.write_obs(cfg, o);
                    e.mask(m);
                });
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        actions: &[u8],
        obs: &mut [f32],
        rew: &mut [f32],
        term: &mut [u8],
        trunc: &mut [u8],
        mask: &mut [u8],
        info: &mut [f32],
    ) {
        let n = self.n();
        let cfg = self.cfg;
        let base = &self.base;
        let pool = &self.pool;
        let cdf = &self.pool_cdf;
        let (lo, hi) = (self.pool_lo, self.pool_hi);
        let live_s5 = &self.live_s5;
        let live_prob = self.live_s5_prob;
        let next_seed = &mut self.next_seed;
        let envs = &mut self.envs;
        self.threads.install(|| {
            envs.par_iter_mut()
                .zip(next_seed.par_iter_mut())
                .zip(obs.par_chunks_mut(OBS_DIM))
                .zip(mask.par_chunks_mut(N_ACTIONS))
                .zip(info.par_chunks_mut(INFO_DIM))
                .zip(rew.par_iter_mut().zip(term.par_iter_mut()).zip(trunc.par_iter_mut()))
                .zip(actions.par_iter())
                .for_each(|((((((e, ns), o), m), inf), ((r, t), tr)), &a)| {
                    let (rr, te, tu) = e.step((a as usize).min(N_ACTIONS - 1), &cfg);
                    *r = rr;
                    *t = te as u8;
                    *tr = tu as u8;
                    if te || tu {
                        e.write_info(tu, inf);
                        *e = make_env_live(base, pool, cdf, lo, hi, live_s5, live_prob, &cfg, *ns);
                        *ns += n as u64;
                    }
                    e.write_obs(&cfg, o);
                    e.mask(m);
                });
        });
        // Deterministic sequential capture into the 3 balanced live Stage-5 ring buffers
        if self.live_s5_prob > 0.0 {
            for e in &mut self.envs {
                if e.g.ram(ram::STAGE) != 5 || !quiet(&e.g) || e.g.won() {
                    continue;
                }
                let boss = e.g.ram(ram::BOSS) != 0;
                let indoor = e.g.ram(ram::INDOOR) != 0;
                let mut push_b: Option<usize> = None;
                if !boss && !indoor && e.g.ram(ram::SCREEN) == 5 && e.start_kind == 0 && (e.live_cap_mask & 1) == 0 {
                    e.live_cap_mask |= 1;
                    push_b = Some(0);
                } else if boss && e.g.ram(ram::BOSS_DEAD) == 0 {
                    let bhp = e.g.ram(ram::BOSS_HP) as i8;
                    let e4 = e.g.ram(0x444);
                    let e3 = e.g.ram(0x443);
                    if bhp >= 15 && e4 >= 12 && e.start_kind == 0 && (e.live_cap_mask & 2) == 0 {
                        e.live_cap_mask |= 2;
                        push_b = Some(1);
                    } else if (0..=2).contains(&bhp) && e4 == 0 && e3 >= 4 && (e.live_cap_mask & 4) == 0 {
                        e.live_cap_mask |= 4;
                        push_b = Some(2);
                    }
                }
                if let Some(b) = push_b {
                    let st = Start { g: e.g.clone(), progress: e.g.progress(), action_index: 0 };
                    let buf = &mut self.live_s5[b];
                    if buf.len() < LIVE_S5_CAP {
                        buf.push(st);
                    } else {
                        let cur = self.live_cur[b] % LIVE_S5_CAP;
                        buf[cur] = st;
                        self.live_cur[b] = cur + 1;
                    }
                }
            }
        }
    }

    pub fn teacher(&mut self, noise: f64, out: &mut [u8]) {
        let envs = &mut self.envs;
        self.threads.install(|| {
            envs.par_iter_mut().zip(out.par_iter_mut()).for_each(|(e, a)| *a = e.teacher(noise) as u8);
        });
    }
}

const _: usize = CHARGE;
