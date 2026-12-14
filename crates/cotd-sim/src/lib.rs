//! Exact headless simulation of Challenge of the Dragon (Sachen) game logic.
//!
//! The game's routines are Rust functions generated from the disassembly (see `tools/gen_rust.py`;
//! the generated file lives in the gitignored `.game_data/gen/` because it is derived from the
//! user's ROM). This crate adds the machine model (`machine.rs`) and the frame stepping below.
//! PRG bytes are loaded from the user's ROM at run time and used only as data tables.
//!
//! NMI model: every generated instruction is preceded by `if c.cyc >= c.nmi_at { c.poll_nmi() }`,
//! so NMIs interrupt game code (including the NMI handler itself, which the game relies on during
//! long loads) at the same instruction boundaries as on the console.

pub mod machine;
#[allow(clippy::all, non_snake_case)]
mod game {
    include!(concat!(env!("COTD_GEN_DIR"), "/game.rs"));
}

use machine::Machine;
use std::sync::Arc;

/// Deepest NMI nesting simulated (the game nests NMIs while waiting for a missed sprite-0 hit).
pub const MAX_NMI_DEPTH: u32 = 24;

/// SHA-256 of the ROM this simulation was built from.
pub const ROM_SHA256: &str = "2c914f942bad9bffeacadf077e92e73784648357cfdb5c83a9f28c375b3a7e35";

/// PRG and CHR loaded from the user's ROM; used only as data.
pub struct Rom {
    pub prg: Arc<[[u8; 0x8000]; 2]>,
    pub chr: Arc<Vec<u8>>,
}

/// Load the two 32K PRG banks and the 128K CHR from an iNES file.
pub fn load_rom(path: &std::path::Path) -> std::io::Result<Rom> {
    let b = std::fs::read(path)?;
    if b.len() < 16 + 0x10000 + 0x20000 || &b[0..4] != b"NES\x1a" {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "not the expected iNES ROM"));
    }
    let mut prg = [[0u8; 0x8000]; 2];
    prg[0].copy_from_slice(&b[16..16 + 0x8000]);
    prg[1].copy_from_slice(&b[16 + 0x8000..16 + 0x10000]);
    Ok(Rom { prg: Arc::new(prg), chr: Arc::new(b[16 + 0x10000..16 + 0x30000].to_vec()) })
}
impl Machine {
    /// Called when cyc >= nmi_at: take a pending NMI, or the vblank NMI if enabled, and schedule
    /// the next check.
    pub fn poll_nmi(&mut self) {
        if self.fault.is_some() {
            self.nmi_at = u64::MAX;
            return;
        }
        if self.nmi_pending {
            self.nmi_pending = false;
            self.take_nmi();
            return;
        }
        // we are at or past a vblank start
        self.sync_frame();
        let (line, _) = self.beam();
        let in_vbl = line >= machine::VBL_LINE;
        if in_vbl && self.nmi_frame != self.frame_no && self.ppuctrl & 0x80 != 0 {
            self.nmi_frame = self.frame_no;
            self.take_nmi();
        } else {
            if in_vbl {
                self.nmi_frame = self.frame_no; // NMI was disabled at this vblank: no NMI this frame
            }
            self.schedule_nmi();
        }
    }

    /// Set nmi_at to the cycle of the next vblank start.
    pub fn schedule_nmi(&mut self) {
        let d = self.next_vbl_dot();
        self.nmi_at = (d + 2) / 3;
    }

    /// Take an NMI now: push PC and P, run the handler, return.
    pub fn take_nmi(&mut self) {
        if self.nmi_depth >= MAX_NMI_DEPTH {
            // ~3+ stack bytes per level: past this the 6502 stack wraps and the game crashes or resets
            // (arch1: ending credits). Not modelled; the caller sees a fault.
            self.set_fault(format!("NMI nesting deeper than {}", MAX_NMI_DEPTH));
            self.nmi_at = u64::MAX;
            return;
        }
        self.cyc += 7;
        self.push16(0x8175);
        let p = self.get_p(false);
        self.push(p);
        self.fi = true;
        let was_main = self.in_main;
        self.in_main = false;
        self.nmi_depth += 1;
        self.nmi_count += 1;
        self.pad_reads = 0;
        self.last_nmi_cycle = self.cyc;
        self.sync_frame();
        self.last_nmi_frame = self.frame_no;
        self.schedule_nmi();
        if let Some(hook) = self.on_nmi_entry {
            hook(self);
        }
        game::NMI(self);
        self.last_rti_cycle = self.cyc;
        self.nmi_depth -= 1;
        self.in_main = was_main;
        if self.nmi_pending {
            self.nmi_at = self.cyc;
        }
    }
}

/// Result of one step.
#[derive(Debug, Clone, Copy, Default)]
pub struct StepInfo {
    /// NMIs taken during the step (normally 1; more when NMIs nest during loads).
    pub nmis: u32,
    /// CPU cycle at which the most recent NMI handler started.
    pub nmi_cycle: u64,
    /// Frame (Machine::frame_no) of the most recent NMI. Mesen's frame number is this + 1, and a
    /// Mesen input movie (one pad byte per frame) holds this step's pad at index frame.
    pub frame: u64,
}

#[derive(Clone)]
pub struct Sim {
    pub m: Machine,
}

impl Sim {
    /// Power on and run the main thread until it idles (NMIs during init are taken as they come).
    pub fn new(rom: &Rom) -> Self {
        let mut m = Machine::new(rom.prg.clone(), rom.chr.clone());
        m.cyc = 7; // reset sequence
        m.bank = 0;
        m.in_main = true;
        m.schedule_nmi();
        game::POWER_ON_RESET(&mut m);
        Sim { m }
    }

    /// Run the idle main thread until the next top-level NMI has been handled, with `pad` as
    /// player 1's buttons (bit 0 A, 1 B, 2 Select, 3 Start, 4 Up, 5 Down, 6 Left, 7 Right).
    pub fn step(&mut self, pad: u8) -> StepInfo {
        let m = &mut self.m;
        m.pad[0] = pad;
        let n0 = m.nmi_count;
        let mut guard = 0;
        while m.nmi_count == n0 && m.fault.is_none() {
            // main thread idle loop: LDA $71 / BEQ; nonzero soft-resets (JMP $80BF)
            if m.ram[0x71] != 0 {
                m.in_main = true;
                m.cyc += 3 + 2 + 3;
                game::SOFT_RESET(m);
                continue;
            }
            if m.cyc < m.nmi_at {
                m.cyc = m.nmi_at + m.idle_phase();
            }
            m.poll_nmi();
            guard += 1;
            if guard > 1000 {
                m.set_fault("no NMI for 1000 vblanks".into());
            }
        }
        StepInfo { nmis: (m.nmi_count - n0) as u32, nmi_cycle: m.last_nmi_cycle, frame: m.last_nmi_frame }
    }

    pub fn fault(&self) -> Option<&str> {
        self.m.fault.as_deref()
    }
}
