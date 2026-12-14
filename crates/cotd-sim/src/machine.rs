//! Hand-written runtime for the generated game routines: CPU registers, the 2 KB RAM, the bus,
//! and just enough of the PPU, controller and mapper for the game logic to run exactly.
//!
//! No 6502 code is interpreted here. The game's routines are Rust functions generated from the
//! disassembly (`tools/gen_rust.py`); they call the helpers below for flags, stack and bus access.
//! The PRG bytes loaded from the user's ROM are used only as data (tables read by the routines).

/// CPU cycles in one NTSC frame is 89342 / 3 dots (89341 on odd frames with rendering on).
pub const DOTS_PER_LINE: u64 = 341;
pub const LINES: u64 = 262;
/// Scanline on which the vblank flag is set (dot 1).
pub const VBL_LINE: u64 = 241;
/// Pre-render line: vblank and sprite-0 flags are cleared (dot 1).
pub const PRE_LINE: u64 = 261;

#[derive(Clone)]
pub struct Machine {
    pub ram: [u8; 0x800],
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub fc: bool,
    pub fz: bool,
    pub fi: bool,
    pub fd: bool,
    pub fv: bool,
    pub fn_: bool,
    /// CPU cycles since power-on.
    pub cyc: u64,
    /// Selected 32K PRG bank (mapper 147 register bit 2).
    pub bank: u8,
    /// Last value written to the mapper register ($4102 and mirrors).
    pub mapper: u8,
    // --- PPU timing -------------------------------------------------------------------------
    /// PPU dot (since power-on) at which the current frame started (dot 0 of line 0).
    pub frame_dot0: u64,
    /// Frame counter for odd-frame dot skipping.
    pub frame_no: u64,
    pub ppuctrl: u8,
    pub ppumask: u8,
    /// Vblank flag as the CPU would read it from $2002 (set at 241/1, cleared by a read or 261/1).
    pub vbl_flag: bool,
    /// Frame (frame_no) in which the vblank flag was last cleared by a $2002 read.
    pub vbl_read_frame: u64,
    pub nmi_pending: bool,
    /// Frame (frame_no) whose vblank NMI has been taken.
    pub nmi_frame: u64,
    /// Generated code calls poll_nmi() before any instruction once cyc >= nmi_at.
    pub nmi_at: u64,
    // --- input ------------------------------------------------------------------------------
    pub pad: [u8; 2],
    pub pad_shift: [u8; 2],
    pub pad_strobe: bool,
    /// Count of $4016 reads during the current NMI (diagnostics).
    pub pad_reads: u32,
    // --- control ----------------------------------------------------------------------------
    /// Return address popped by the last RTS (checked by the generated JSR sites).
    pub ret_addr: u16,
    /// True while running main-thread code (NMIs may interrupt it).
    pub in_main: bool,
    pub nmi_depth: u32,
    pub prg: std::sync::Arc<[[u8; 0x8000]; 2]>,
    pub oam_page: u8,
    // --- PPU memory (only what sprite-0 hits depend on) ---------------------------------------
    /// CHR ROM (128K), used as data for sprite-0 hit pixels.
    pub chr: std::sync::Arc<Vec<u8>>,
    /// 2K nametable RAM (vertical mirroring).
    pub vram: [u8; 0x800],
    pub pal: [u8; 32],
    pub oam: [u8; 256],
    pub oam_addr: u8,
    /// PPU v, t, fine x, write toggle, PPUDATA read buffer.
    pub vt: u16,
    pub tt: u16,
    pub fine_x: u8,
    pub wlatch: bool,
    pub rbuf: u8,
    /// Scroll (t, fine x) latched at the start of the current frame: what the visible lines use.
    pub rt: u16,
    pub rfx: u8,
    /// Bumped on any change that can move the sprite-0 hit; the cached hit is valid while equal.
    pub ppu_gen: u64,
    pub spr0_key: u64,
    pub spr0_hit: Option<(u64, u64)>,
    pub fault: Option<String>,
    pub nmi_count: u64,
    /// CPU cycle at which the most recent NMI handler started (first handler instruction).
    pub last_nmi_cycle: u64,
    /// frame_no at the most recent NMI entry.
    pub last_nmi_frame: u64,
    /// CPU cycle after the most recent NMI handler's RTI.
    pub last_rti_cycle: u64,
    /// Called at each NMI handler entry (oracle comparison, tracing).
    pub on_nmi_entry: Option<fn(&mut Machine)>,
    /// When set, every routine entry is appended to `trace` (bank, address, bank at entry, cycle).
    pub tracing: bool,
    pub trace: Vec<(u8, u16, u8, u64)>,
}

pub const PAD_A: u8 = 0x01;
pub const PAD_B: u8 = 0x02;
pub const PAD_SELECT: u8 = 0x04;
pub const PAD_START: u8 = 0x08;
pub const PAD_UP: u8 = 0x10;
pub const PAD_DOWN: u8 = 0x20;
pub const PAD_LEFT: u8 = 0x40;
pub const PAD_RIGHT: u8 = 0x80;

impl Machine {
    pub fn new(prg: std::sync::Arc<[[u8; 0x8000]; 2]>, chr: std::sync::Arc<Vec<u8>>) -> Self {
        Machine {
            ram: [0; 0x800],
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            fc: false,
            fz: false,
            fi: true,
            fd: false,
            fv: false,
            fn_: false,
            cyc: 0,
            bank: 0,
            mapper: 0,
            frame_dot0: 0,
            frame_no: 0,
            ppuctrl: 0,
            ppumask: 0,
            vbl_flag: false,
            vbl_read_frame: u64::MAX,
            nmi_pending: false,
            nmi_frame: u64::MAX,
            nmi_at: u64::MAX,
            pad: [0; 2],
            pad_shift: [0; 2],
            pad_strobe: false,
            pad_reads: 0,
            ret_addr: 0,
            in_main: true,
            nmi_depth: 0,
            prg,
            oam_page: 2,
            chr,
            vram: [0; 0x800],
            pal: [0; 32],
            oam: [0; 256],
            oam_addr: 0,
            vt: 0,
            tt: 0,
            fine_x: 0,
            wlatch: false,
            rbuf: 0,
            rt: 0,
            rfx: 0,
            ppu_gen: 1,
            spr0_key: 0,
            spr0_hit: None,
            fault: None,
            nmi_count: 0,
            last_nmi_cycle: 0,
            last_nmi_frame: 0,
            last_rti_cycle: 0,
            on_nmi_entry: None,
            tracing: false,
            trace: Vec::new(),
        }
    }

    // ---- flags --------------------------------------------------------------------------------
    #[inline(always)]
    pub fn nz(&mut self, v: u8) {
        self.fz = v == 0;
        self.fn_ = v & 0x80 != 0;
    }
    #[inline(always)]
    pub fn adc(&mut self, v: u8) {
        let s = self.a as u16 + v as u16 + self.fc as u16;
        let r = s as u8;
        self.fv = (!(self.a ^ v) & (self.a ^ r) & 0x80) != 0;
        self.fc = s > 0xFF;
        self.a = r;
        self.nz(r);
    }
    #[inline(always)]
    pub fn sbc(&mut self, v: u8) {
        self.adc(!v);
    }
    #[inline(always)]
    pub fn cmp(&mut self, r: u8, v: u8) {
        self.fc = r >= v;
        self.nz(r.wrapping_sub(v));
    }
    #[inline(always)]
    pub fn bit(&mut self, v: u8) {
        self.fz = self.a & v == 0;
        self.fn_ = v & 0x80 != 0;
        self.fv = v & 0x40 != 0;
    }
    #[inline(always)]
    pub fn asl(&mut self, v: u8) -> u8 {
        self.fc = v & 0x80 != 0;
        let r = v << 1;
        self.nz(r);
        r
    }
    #[inline(always)]
    pub fn lsr(&mut self, v: u8) -> u8 {
        self.fc = v & 1 != 0;
        let r = v >> 1;
        self.nz(r);
        r
    }
    #[inline(always)]
    pub fn rol(&mut self, v: u8) -> u8 {
        let r = (v << 1) | self.fc as u8;
        self.fc = v & 0x80 != 0;
        self.nz(r);
        r
    }
    #[inline(always)]
    pub fn ror(&mut self, v: u8) -> u8 {
        let r = (v >> 1) | ((self.fc as u8) << 7);
        self.fc = v & 1 != 0;
        self.nz(r);
        r
    }
    pub fn get_p(&self, brk: bool) -> u8 {
        (self.fn_ as u8) << 7
            | (self.fv as u8) << 6
            | 0x20
            | (brk as u8) << 4
            | (self.fd as u8) << 3
            | (self.fi as u8) << 2
            | (self.fz as u8) << 1
            | self.fc as u8
    }
    pub fn set_p(&mut self, p: u8) {
        self.fn_ = p & 0x80 != 0;
        self.fv = p & 0x40 != 0;
        self.fd = p & 0x08 != 0;
        self.fi = p & 0x04 != 0;
        self.fz = p & 0x02 != 0;
        self.fc = p & 0x01 != 0;
    }

    // ---- stack ------------------------------------------------------------------------------
    #[inline(always)]
    pub fn push(&mut self, v: u8) {
        self.ram[0x100 | self.sp as usize] = v;
        self.sp = self.sp.wrapping_sub(1);
    }
    #[inline(always)]
    pub fn pop(&mut self) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        self.ram[0x100 | self.sp as usize]
    }
    #[inline(always)]
    pub fn push16(&mut self, v: u16) {
        self.push((v >> 8) as u8);
        self.push(v as u8);
    }
    #[inline(always)]
    pub fn pop16(&mut self) -> u16 {
        let lo = self.pop() as u16;
        let hi = self.pop() as u16;
        hi << 8 | lo
    }

    // ---- PPU timing ---------------------------------------------------------------------------
    #[inline(always)]
    pub fn dot(&self) -> u64 {
        self.cyc * 3
    }
    fn frame_len(&self) -> u64 {
        // odd frames are one dot shorter when rendering is enabled
        let base = DOTS_PER_LINE * LINES;
        if self.frame_no & 1 == 1 && self.ppumask & 0x18 != 0 {
            base - 1
        } else {
            base
        }
    }
    /// Advance frame bookkeeping so that frame_dot0 <= dot() < frame_dot0 + frame_len.
    pub fn sync_frame(&mut self) {
        loop {
            let len = self.frame_len();
            if self.dot() < self.frame_dot0 + len {
                break;
            }
            self.frame_dot0 += len;
            self.frame_no += 1;
            // pre-render line: v <- t when rendering
            if self.ppumask & 0x18 != 0 {
                self.rt = self.tt;
                self.rfx = self.fine_x;
            }
            self.ppu_gen += 1;
        }
    }
    /// (scanline, dot) of the current CPU cycle.
    pub fn beam(&mut self) -> (u64, u64) {
        self.sync_frame();
        let d = self.dot() - self.frame_dot0;
        (d / DOTS_PER_LINE, d % DOTS_PER_LINE)
    }
    /// PPU dot index (absolute) of the next vblank start (line 241, dot 1) strictly after now.
    pub fn next_vbl_dot(&mut self) -> u64 {
        self.sync_frame();
        let t = self.frame_dot0 + VBL_LINE * DOTS_PER_LINE + 1;
        if t > self.dot() {
            t
        } else {
            let len = self.frame_len();
            // the next frame's length depends on its parity; the vblank point is before the skip
            self.frame_dot0 + len + VBL_LINE * DOTS_PER_LINE + 1
        }
    }
    fn vbl_set_now(&mut self) -> bool {
        // vblank flag as seen now: set from 241/1 until 261/1 unless cleared by a read this frame
        let (line, dot) = self.beam();
        let inside = (line > VBL_LINE || (line == VBL_LINE && dot >= 1)) && (line < PRE_LINE || (line == PRE_LINE && dot < 1));
        inside && self.vbl_read_frame != self.frame_no
    }
    fn spr0_set_now(&mut self) -> bool {
        let (line, dot) = self.beam();
        match self.spr0_pos() {
            Some((l, d)) => (line > l || (line == l && dot >= d)) && line < PRE_LINE,
            None => false,
        }
    }
    /// (scanline, dot) at which sprite 0 hits in the current frame, from OAM, CHR, nametables and
    /// the frame's scroll: the first opaque sprite-0 pixel over an opaque background pixel.
    pub fn spr0_pos(&mut self) -> Option<(u64, u64)> {
        if self.spr0_key == self.ppu_gen {
            return self.spr0_hit;
        }
        self.spr0_key = self.ppu_gen;
        self.spr0_hit = self.compute_spr0();
        self.spr0_hit
    }
    fn chr_byte(&self, a: u16) -> u8 {
        let bank = ((self.mapper >> 3) & 0x0F) as usize;
        self.chr[(bank * 0x2000 + (a as usize & 0x1FFF)) % self.chr.len()]
    }
    fn bg_opaque(&self, px: u64, py: u64) -> bool {
        let t = self.rt as u64;
        let x = (((t >> 10) & 1) * 256 + (t & 31) * 8 + self.rfx as u64 + px) % 512;
        let y = (((t >> 11) & 1) * 240 + ((t >> 5) & 31) * 8 + ((t >> 12) & 7) + py) % 480;
        let (ntx, nty, lx, ly) = (x / 256, y / 240, x % 256, y % 240);
        let nt = 0x400 * (ntx + 2 * nty) + (ly / 8) * 32 + lx / 8;
        let tile = self.vram[(nt & 0x7FF) as usize] as u16;
        let base = ((self.ppuctrl as u16 & 0x10) << 8) + tile * 16 + (ly % 8) as u16;
        let bit = 7 - (lx % 8) as u8;
        ((self.chr_byte(base) >> bit) & 1) | ((self.chr_byte(base + 8) >> bit) & 1) != 0
    }
    fn compute_spr0(&self) -> Option<(u64, u64)> {
        if self.ppumask & 0x18 != 0x18 {
            return None;
        }
        let (y, tile, attr, x) = (self.oam[0] as u64, self.oam[1] as u16, self.oam[2], self.oam[3] as u64);
        if y >= 239 {
            return None;
        }
        let tall = self.ppuctrl & 0x20 != 0;
        let h = if tall { 16 } else { 8 };
        for r in 0..h {
            let line = y + 1 + r;
            if line >= 240 {
                break;
            }
            let rr = if attr & 0x80 != 0 { h - 1 - r } else { r } as u16;
            let addr = if tall {
                (tile & 1) * 0x1000 + (tile & 0xFE) * 16 + if rr >= 8 { 16 + rr - 8 } else { rr }
            } else {
                ((self.ppuctrl as u16 & 0x08) << 9) + tile * 16 + rr
            };
            let (lo, hi) = (self.chr_byte(addr), self.chr_byte(addr + 8));
            for c in 0..8u64 {
                let px = x + c;
                if px >= 255 {
                    break;
                }
                if px < 8 && self.ppumask & 0x06 != 0x06 {
                    continue;
                }
                let bit = if attr & 0x40 != 0 { c } else { 7 - c } as u8;
                if ((lo >> bit) & 1) | ((hi >> bit) & 1) != 0 && self.bg_opaque(px, line) {
                    return Some((line, px + 2));
                }
            }
        }
        None
    }
    /// Read of $2002.
    pub fn read_2002(&mut self) -> u8 {
        let v = self.vbl_set_now();
        let s = self.spr0_set_now();
        if v {
            self.vbl_read_frame = self.frame_no;
        }
        (v as u8) << 7 | (s as u8) << 6
    }

    // ---- bus --------------------------------------------------------------------------------
    #[inline(always)]
    pub fn rom(&self, a: u16) -> u8 {
        self.prg[self.bank as usize][(a & 0x7FFF) as usize]
    }
    pub fn rd(&mut self, a: u16) -> u8 {
        match a {
            0x0000..=0x1FFF => self.ram[(a & 0x7FF) as usize],
            0x2000..=0x3FFF => match a & 7 {
                2 => {
                    self.wlatch = false;
                    self.read_2002()
                }
                4 => self.oam[self.oam_addr as usize],
                7 => {
                    let a = self.vt & 0x3FFF;
                    self.vt = self.vt.wrapping_add(if self.ppuctrl & 4 != 0 { 32 } else { 1 });
                    if a >= 0x3F00 {
                        self.pal[(a & 0x1F) as usize]
                    } else {
                        let r = self.rbuf;
                        self.rbuf = if a < 0x2000 { self.chr_byte(a) } else { self.vram[(a & 0x7FF) as usize] };
                        r
                    }
                }
                _ => 0,
            },
            0x4016 | 0x4017 => {
                let p = (a - 0x4016) as usize;
                self.pad_reads += 1;
                if self.pad_strobe {
                    return 0x40 | (self.pad[p] & 1);
                }
                let v = self.pad_shift[p] & 1;
                self.pad_shift[p] = (self.pad_shift[p] >> 1) | 0x80;
                0x40 | v
            }
            0x4000..=0x7FFF => 0,
            _ => self.rom(a),
        }
    }
    pub fn wr(&mut self, a: u16, v: u8) {
        match a {
            0x0000..=0x1FFF => self.ram[(a & 0x7FF) as usize] = v,
            0x2000..=0x3FFF => match a & 7 {
                0 => {
                    self.sync_frame();
                    let was = self.ppuctrl & 0x80;
                    self.ppuctrl = v;
                    self.tt = (self.tt & !0x0C00) | ((v as u16 & 3) << 10);
                    self.ppu_gen += 1;
                    // enabling NMI while the vblank flag is set fires an NMI at once
                    if was == 0 && v & 0x80 != 0 && self.vbl_set_now() {
                        // taken after the next instruction
                        self.nmi_pending = true;
                        self.nmi_at = self.cyc + 1;
                    }
                }
                1 => {
                    self.sync_frame();
                    self.ppumask = v;
                    self.ppu_gen += 1;
                }
                3 => self.oam_addr = v,
                4 => {
                    self.oam[self.oam_addr as usize] = v;
                    self.oam_addr = self.oam_addr.wrapping_add(1);
                    self.ppu_gen += 1;
                }
                5 => {
                    self.sync_frame();
                    if !self.wlatch {
                        self.tt = (self.tt & !0x001F) | (v as u16 >> 3);
                        self.fine_x = v & 7;
                    } else {
                        self.tt = (self.tt & !0x73E0) | ((v as u16 & 7) << 12) | ((v as u16 & 0xF8) << 2);
                    }
                    self.wlatch = !self.wlatch;
                }
                6 => {
                    self.sync_frame();
                    if !self.wlatch {
                        self.tt = (self.tt & 0x00FF) | ((v as u16 & 0x3F) << 8);
                    } else {
                        self.tt = (self.tt & 0xFF00) | v as u16;
                        self.vt = self.tt;
                    }
                    self.wlatch = !self.wlatch;
                }
                7 => {
                    let a = self.vt & 0x3FFF;
                    self.vt = self.vt.wrapping_add(if self.ppuctrl & 4 != 0 { 32 } else { 1 });
                    if a >= 0x3F00 {
                        let i = (a & 0x1F) as usize;
                        self.pal[i] = v;
                        if i & 3 == 0 {
                            self.pal[i ^ 0x10] = v;
                        }
                    } else if a >= 0x2000 {
                        self.vram[(a & 0x7FF) as usize] = v;
                        self.ppu_gen += 1;
                    }
                }
                _ => {}
            },
            0x4014 => {
                self.oam_page = v;
                self.cyc += 513 + (self.cyc & 1);
                let base = (v as usize) << 8;
                for i in 0..256 {
                    self.oam[(self.oam_addr as usize + i) & 0xFF] = self.ram[(base + i) & 0x7FF];
                }
                self.ppu_gen += 1;
            }
            0x4016 => {
                let s = v & 1 != 0;
                if s || self.pad_strobe {
                    self.pad_shift = self.pad;
                }
                self.pad_strobe = s;
            }
            0x4100..=0x5FFF => {
                if a & 0x4103 == 0x4102 {
                    if (self.mapper ^ v) & 0x78 != 0 {
                        self.ppu_gen += 1;
                    }
                    self.mapper = v;
                    self.bank = (v >> 2) & 1;
                }
            }
            _ => {}
        }
    }
    /// A spin loop on $2002: `LDA $2002 [/ AND #m] / Bxx self`. Reads happen after `read_cyc` cycles
    /// of each iteration, then `mid_cyc` more, then the branch (3 taken, 2 not taken). Returns the
    /// last value read. Whole stretches with no PPU event are skipped in one step.
    pub fn spin2002(&mut self, mask: u8, exit_nonzero: bool, read_cyc: u64, mid_cyc: u64) -> u8 {
        let iter = read_cyc + mid_cyc + 3;
        let mut guard = 0u32;
        loop {
            if self.cyc >= self.nmi_at {
                self.poll_nmi();
            }
            self.cyc += read_cyc;
            let v = self.read_2002();
            let read_dot = self.dot();
            self.cyc += mid_cyc;
            if ((v & mask) != 0) == exit_nonzero {
                self.cyc += 2;
                return v;
            }
            self.cyc += 3;
            // skip ahead to just before the next PPU event that could change the result
            // events after the read: the result can only change at one of them
            let ev = self.next_event_dot(read_dot).min(self.nmi_at.saturating_mul(3));
            let next_read = (self.cyc + read_cyc) * 3;
            if ev > next_read {
                let n = (ev - next_read) / (iter * 3);
                if n > 1 {
                    self.cyc += (n - 1) * iter;
                }
            }
            guard += 1;
            if guard > 200_000 {
                self.set_fault(format!("spin2002 mask {:02X} never exits (ppumask {:02X})", mask, self.ppumask));
                return v;
            }
        }
    }
    fn next_event_dot(&mut self, after: u64) -> u64 {
        self.sync_frame();
        let f0 = self.frame_dot0;
        let mut cands = vec![
            f0 + VBL_LINE * DOTS_PER_LINE + 1,
            f0 + PRE_LINE * DOTS_PER_LINE + 1,
            f0 + self.frame_len(),
        ];
        if let Some((l, d)) = self.spr0_pos() {
            cands.push(f0 + l * DOTS_PER_LINE + d);
        }
        cands.into_iter().filter(|&d| d > after).min().unwrap_or(self.dot() + DOTS_PER_LINE)
    }

    /// True when an NMI should be taken now (main-thread code polls this before each instruction).
    pub fn nmi_due(&mut self) -> bool {
        if self.nmi_pending {
            return true;
        }
        if self.ppuctrl & 0x80 == 0 {
            return false;
        }
        let (line, dot) = self.beam();
        let after_vbl = line > VBL_LINE || (line == VBL_LINE && dot >= 1);
        after_vbl && self.nmi_frame != self.frame_no
    }

    /// Extra cycles until the idle loop reaches an instruction boundary after an NMI is raised.
    pub fn idle_phase(&self) -> u64 {
        0
    }

    #[cold]
    pub fn trace_call(&mut self, b: u8, a: u16) {
        let (bank, cyc) = (self.bank, self.cyc);
        self.trace.push((b, a, bank, cyc));
        if self.trace.len() > 400_000 {
            self.trace.drain(..200_000);
        }
    }

    pub fn set_fault(&mut self, msg: String) {
        if self.fault.is_none() {
            self.fault = Some(format!("{} [cyc {} nmi #{} depth {} main {} sp {:02X}]", msg, self.cyc, self.nmi_count,
                                      self.nmi_depth, self.in_main, self.sp));
        }
    }
}
