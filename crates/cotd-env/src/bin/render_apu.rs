//! Cycle-accurate NES NTSC APU renderer: turns Mesen 2's $4000..$4017 write log (`apu.bin`)
//! + PRG ROM DPCM sample data into a 44.1 kHz 16-bit PCM WAV synchronized to `sync.txt`.
use cotd_sim::load_rom;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

const NTSC_CPU_HZ: f64 = 1_789_772.727_272_727;
const SAMPLE_RATE: u32 = 44_100;

const LEN_TABLE: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14,
    12, 16, 24, 18, 48, 20, 96, 22, 192, 24, 72, 26, 16, 28, 32, 30,
];
const DUTY_TABLE: [[u8; 8]; 4] = [
    [0, 1, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 1, 0, 0, 0],
    [1, 0, 0, 1, 1, 1, 1, 1],
];
const TRI_TABLE: [u8; 32] = [
    15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0,
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];
const NOISE_PERIOD: [u16; 16] = [
    4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068,
];
const DMC_RATE: [u16; 16] = [
    428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54,
];

#[derive(Default)]
struct Envelope {
    start: bool,
    loop_flag: bool,
    const_vol: bool,
    volume: u8,
    divider: u8,
    decay: u8,
}
impl Envelope {
    fn clock(&mut self) {
        if !self.start {
            if self.divider == 0 {
                self.divider = self.volume;
                if self.decay > 0 {
                    self.decay -= 1;
                } else if self.loop_flag {
                    self.decay = 15;
                }
            } else {
                self.divider -= 1;
            }
        } else {
            self.start = false;
            self.decay = 15;
            self.divider = self.volume;
        }
    }
    #[inline]
    fn output(&self) -> u8 {
        if self.const_vol { self.volume } else { self.decay }
    }
}

struct Pulse {
    is_ch1: bool,
    enabled: bool,
    duty: u8,
    duty_pos: u8,
    len_halt: bool,
    len: u8,
    env: Envelope,
    timer_period: u16,
    timer: u16,
    sweep_en: bool,
    sweep_period: u8,
    sweep_neg: bool,
    sweep_shift: u8,
    sweep_reload: bool,
    sweep_div: u8,
}
impl Pulse {
    fn new(is_ch1: bool) -> Self {
        Self {
            is_ch1,
            enabled: false,
            duty: 0,
            duty_pos: 0,
            len_halt: false,
            len: 0,
            env: Envelope::default(),
            timer_period: 0,
            timer: 0,
            sweep_en: false,
            sweep_period: 0,
            sweep_neg: false,
            sweep_shift: 0,
            sweep_reload: false,
            sweep_div: 0,
        }
    }
    fn target_period(&self) -> i32 {
        let change = (self.timer_period >> self.sweep_shift) as i32;
        if self.sweep_neg {
            self.timer_period as i32 - change - if self.is_ch1 { 1 } else { 0 }
        } else {
            self.timer_period as i32 + change
        }
    }
    fn clock_sweep(&mut self) {
        let target = self.target_period();
        let muting = self.timer_period < 8 || target > 0x7FF;
        if self.sweep_div == 0 && self.sweep_en && self.sweep_shift > 0 && !muting && target >= 0 {
            self.timer_period = target as u16;
        }
        if self.sweep_div == 0 || self.sweep_reload {
            self.sweep_div = self.sweep_period;
            self.sweep_reload = false;
        } else {
            self.sweep_div -= 1;
        }
    }
    fn clock_length(&mut self) {
        if !self.len_halt && self.len > 0 {
            self.len -= 1;
        }
    }
    #[inline]
    fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.timer_period;
            self.duty_pos = (self.duty_pos + 1) & 7;
        } else {
            self.timer -= 1;
        }
    }
    #[inline]
    fn output(&self) -> u8 {
        if !self.enabled || self.len == 0 || self.timer_period < 8 || self.target_period() > 0x7FF {
            return 0;
        }
        if DUTY_TABLE[self.duty as usize][self.duty_pos as usize] != 0 {
            self.env.output()
        } else {
            0
        }
    }
}

struct Triangle {
    enabled: bool,
    ctrl: bool,
    len: u8,
    lin_reload_val: u8,
    lin_reload: bool,
    lin: u8,
    timer_period: u16,
    timer: u16,
    seq_pos: u8,
}
impl Triangle {
    fn new() -> Self {
        Self {
            enabled: false,
            ctrl: false,
            len: 0,
            lin_reload_val: 0,
            lin_reload: false,
            lin: 0,
            timer_period: 0,
            timer: 0,
            seq_pos: 0,
        }
    }
    fn clock_linear(&mut self) {
        if self.lin_reload {
            self.lin = self.lin_reload_val;
        } else if self.lin > 0 {
            self.lin -= 1;
        }
        if !self.ctrl {
            self.lin_reload = false;
        }
    }
    fn clock_length(&mut self) {
        if !self.ctrl && self.len > 0 {
            self.len -= 1;
        }
    }
    #[inline]
    fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.timer_period;
            if self.len > 0 && self.lin > 0 && self.timer_period >= 2 {
                self.seq_pos = (self.seq_pos + 1) & 31;
            }
        } else {
            self.timer -= 1;
        }
    }
    #[inline]
    fn output(&self) -> u8 {
        if !self.enabled { return 0; }
        TRI_TABLE[self.seq_pos as usize]
    }
}

struct Noise {
    enabled: bool,
    len_halt: bool,
    len: u8,
    env: Envelope,
    mode: bool,
    timer_period: u16,
    timer: u16,
    shift: u16,
}
impl Noise {
    fn new() -> Self {
        Self {
            enabled: false,
            len_halt: false,
            len: 0,
            env: Envelope::default(),
            mode: false,
            timer_period: NOISE_PERIOD[0],
            timer: 0,
            shift: 1,
        }
    }
    fn clock_length(&mut self) {
        if !self.len_halt && self.len > 0 {
            self.len -= 1;
        }
    }
    #[inline]
    fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.timer_period;
            let bit = if self.mode { (self.shift >> 6) & 1 } else { (self.shift >> 1) & 1 };
            let fb = (self.shift & 1) ^ bit;
            self.shift = (self.shift >> 1) | (fb << 14);
        } else {
            self.timer -= 1;
        }
    }
    #[inline]
    fn output(&self) -> u8 {
        if !self.enabled || self.len == 0 || (self.shift & 1) != 0 {
            0
        } else {
            self.env.output()
        }
    }
}

struct Dmc {
    loop_flag: bool,
    rate_period: u16,
    timer: u16,
    output: u8,
    sample_addr: u16,
    sample_len: u16,
    cur_addr: u16,
    bytes_left: u16,
    sample_buf: u8,
    buf_empty: bool,
    shift: u8,
    bits_left: u8,
    silence: bool,
}
impl Dmc {
    fn new() -> Self {
        Self {
            loop_flag: false,
            rate_period: DMC_RATE[0],
            timer: 0,
            output: 0,
            sample_addr: 0xC000,
            sample_len: 1,
            cur_addr: 0xC000,
            bytes_left: 0,
            sample_buf: 0,
            buf_empty: true,
            shift: 0,
            bits_left: 8,
            silence: true,
        }
    }
    fn refill(&mut self, prg1: &[u8; 0x8000]) {
        if self.buf_empty && self.bytes_left > 0 {
            let off = (self.cur_addr.wrapping_sub(0x8000)) as usize & 0x7FFF;
            self.sample_buf = prg1[off];
            self.buf_empty = false;
            self.cur_addr = if self.cur_addr == 0xFFFF { 0x8000 } else { self.cur_addr + 1 };
            self.bytes_left -= 1;
            if self.bytes_left == 0 && self.loop_flag {
                self.cur_addr = self.sample_addr;
                self.bytes_left = self.sample_len;
            }
        }
    }
    #[inline]
    fn clock(&mut self, prg1: &[u8; 0x8000]) {
        self.refill(prg1);
        if self.timer == 0 {
            self.timer = self.rate_period.saturating_sub(1);
            if !self.silence {
                if (self.shift & 1) != 0 {
                    if self.output <= 125 { self.output += 2; }
                } else if self.output >= 2 {
                    self.output -= 2;
                }
            }
            self.shift >>= 1;
            self.bits_left = self.bits_left.saturating_sub(1);
            if self.bits_left == 0 {
                self.bits_left = 8;
                if self.buf_empty {
                    self.silence = true;
                } else {
                    self.silence = false;
                    self.shift = self.sample_buf;
                    self.buf_empty = true;
                    self.refill(prg1);
                }
            }
        } else {
            self.timer -= 1;
        }
    }
}

struct Apu {
    p1: Pulse,
    p2: Pulse,
    tri: Triangle,
    noise: Noise,
    dmc: Dmc,
    mode5: bool,
    fc_cyc: u32,
    odd_cyc: bool,
    pulse_lut: [f32; 31],
    tnd_lut: [f32; 203],
}
impl Apu {
    fn new() -> Self {
        let mut pulse_lut = [0.0f32; 31];
        for i in 1..31 {
            pulse_lut[i] = 95.52 / (8128.0 / (i as f32) + 100.0);
        }
        let mut tnd_lut = [0.0f32; 203];
        for i in 1..203 {
            tnd_lut[i] = 163.67 / (24329.0 / (i as f32) + 100.0);
        }
        Self {
            p1: Pulse::new(true),
            p2: Pulse::new(false),
            tri: Triangle::new(),
            noise: Noise::new(),
            dmc: Dmc::new(),
            mode5: false,
            fc_cyc: 0,
            odd_cyc: false,
            pulse_lut,
            tnd_lut,
        }
    }
    fn clock_quarter(&mut self) {
        self.p1.env.clock();
        self.p2.env.clock();
        self.noise.env.clock();
        self.tri.clock_linear();
    }
    fn clock_half(&mut self) {
        self.p1.clock_length();
        self.p1.clock_sweep();
        self.p2.clock_length();
        self.p2.clock_sweep();
        self.tri.clock_length();
        self.noise.clock_length();
    }
    fn write(&mut self, reg: u8, val: u8, prg1: &[u8; 0x8000]) {
        match reg {
            0x00 | 0x04 => {
                let p = if reg == 0x00 { &mut self.p1 } else { &mut self.p2 };
                p.duty = (val >> 6) & 3;
                p.len_halt = (val & 0x20) != 0;
                p.env.loop_flag = p.len_halt;
                p.env.const_vol = (val & 0x10) != 0;
                p.env.volume = val & 0x0F;
            }
            0x01 | 0x05 => {
                let p = if reg == 0x01 { &mut self.p1 } else { &mut self.p2 };
                p.sweep_en = (val & 0x80) != 0;
                p.sweep_period = (val >> 4) & 7;
                p.sweep_neg = (val & 0x08) != 0;
                p.sweep_shift = val & 7;
                p.sweep_reload = true;
            }
            0x02 | 0x06 => {
                let p = if reg == 0x02 { &mut self.p1 } else { &mut self.p2 };
                p.timer_period = (p.timer_period & 0x0700) | (val as u16);
            }
            0x03 | 0x07 => {
                let p = if reg == 0x03 { &mut self.p1 } else { &mut self.p2 };
                p.timer_period = (p.timer_period & 0x00FF) | (((val & 7) as u16) << 8);
                if p.enabled {
                    p.len = LEN_TABLE[(val >> 3) as usize];
                }
                p.duty_pos = 0;
                p.env.start = true;
            }
            0x08 => {
                self.tri.ctrl = (val & 0x80) != 0;
                self.tri.lin_reload_val = val & 0x7F;
            }
            0x0A => {
                self.tri.timer_period = (self.tri.timer_period & 0x0700) | (val as u16);
            }
            0x0B => {
                self.tri.timer_period = (self.tri.timer_period & 0x00FF) | (((val & 7) as u16) << 8);
                if self.tri.enabled {
                    self.tri.len = LEN_TABLE[(val >> 3) as usize];
                }
                self.tri.lin_reload = true;
            }
            0x0C => {
                self.noise.len_halt = (val & 0x20) != 0;
                self.noise.env.loop_flag = self.noise.len_halt;
                self.noise.env.const_vol = (val & 0x10) != 0;
                self.noise.env.volume = val & 0x0F;
            }
            0x0E => {
                self.noise.mode = (val & 0x80) != 0;
                self.noise.timer_period = NOISE_PERIOD[(val & 0x0F) as usize];
            }
            0x0F => {
                if self.noise.enabled {
                    self.noise.len = LEN_TABLE[(val >> 3) as usize];
                }
                self.noise.env.start = true;
            }
            0x10 => {
                self.dmc.loop_flag = (val & 0x40) != 0;
                self.dmc.rate_period = DMC_RATE[(val & 0x0F) as usize];
            }
            0x11 => {
                self.dmc.output = val & 0x7F;
            }
            0x12 => {
                self.dmc.sample_addr = 0xC000 | ((val as u16) << 6);
            }
            0x13 => {
                self.dmc.sample_len = ((val as u16) << 4) | 1;
            }
            0x15 => {
                self.p1.enabled = (val & 1) != 0;
                if !self.p1.enabled { self.p1.len = 0; }
                self.p2.enabled = (val & 2) != 0;
                if !self.p2.enabled { self.p2.len = 0; }
                self.tri.enabled = (val & 4) != 0;
                if !self.tri.enabled { self.tri.len = 0; }
                self.noise.enabled = (val & 8) != 0;
                if !self.noise.enabled { self.noise.len = 0; }
                if (val & 16) == 0 {
                    self.dmc.bytes_left = 0;
                } else if self.dmc.bytes_left == 0 {
                    self.dmc.cur_addr = self.dmc.sample_addr;
                    self.dmc.bytes_left = self.dmc.sample_len;
                    self.dmc.refill(prg1);
                }
            }
            0x17 => {
                self.mode5 = (val & 0x80) != 0;
                self.fc_cyc = 0;
                if self.mode5 {
                    self.clock_quarter();
                    self.clock_half();
                }
            }
            _ => {}
        }
    }
    #[inline]
    fn step(&mut self, prg1: &[u8; 0x8000]) -> f32 {
        self.tri.clock_timer();
        self.dmc.clock(prg1);
        self.odd_cyc = !self.odd_cyc;
        if self.odd_cyc {
            self.p1.clock_timer();
            self.p2.clock_timer();
            self.noise.clock_timer();
        }
        self.fc_cyc += 1;
        if !self.mode5 {
            match self.fc_cyc {
                7457 => self.clock_quarter(),
                14913 => { self.clock_quarter(); self.clock_half(); }
                22371 => self.clock_quarter(),
                29829 => { self.clock_quarter(); self.clock_half(); self.fc_cyc = 0; }
                _ => {}
            }
        } else {
            match self.fc_cyc {
                7457 => self.clock_quarter(),
                14913 => { self.clock_quarter(); self.clock_half(); }
                22371 => self.clock_quarter(),
                37281 => { self.clock_quarter(); self.clock_half(); self.fc_cyc = 0; }
                _ => {}
            }
        }
        let p = (self.p1.output() + self.p2.output()) as usize;
        let tnd = (3 * self.tri.output() as usize) + (2 * self.noise.output() as usize) + (self.dmc.output as usize);
        self.pulse_lut[p] + self.tnd_lut[tnd.min(202)]
    }
}

fn parse_sync(path: &PathBuf) -> (u64, u64, u64) {
    let txt = std::fs::read_to_string(path).expect("read sync.txt");
    let mut start = 0u64;
    let mut end = 0u64;
    let mut frames = 0u64;
    for line in txt.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "start_cycle" => start = v.trim().parse().unwrap(),
                "end_cycle" => end = v.trim().parse().unwrap(),
                "frames" => frames = v.trim().parse().unwrap(),
                _ => {}
            }
        }
    }
    (start, end, frames)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: render_apu <apu.bin> <sync.txt> <out.wav>");
        std::process::exit(2);
    }
    let apu_bytes = std::fs::read(&args[1]).expect("read apu.bin");
    let (start_cyc, end_cyc, frames) = parse_sync(&PathBuf::from(&args[2]));
    let out_wav = PathBuf::from(&args[3]);

    let rom = load_rom(&PathBuf::from(".game_data/rom/cotd.nes")).expect("load rom");
    let prg1 = &rom.prg[1];

    // Parse 10-byte write records: <u64 cycle, u8 reg, u8 val>
    assert_eq!(apu_bytes.len() % 10, 0, "apu.bin length not multiple of 10");
    let mut writes: Vec<(u64, u8, u8)> = Vec::with_capacity(apu_bytes.len() / 10);
    for ch in apu_bytes.chunks_exact(10) {
        let c = u64::from_le_bytes(ch[0..8].try_into().unwrap());
        writes.push((c, ch[8], ch[9]));
    }

    let mut apu = Apu::new();
    let total_cycles = end_cyc.saturating_sub(start_cyc);
    let cyc_per_sample = NTSC_CPU_HZ / (SAMPLE_RATE as f64);
    let n_samples = (total_cycles as f64 / cyc_per_sample).round() as usize;

    // First-order NES output filters at 44.1 kHz
    let dt = 1.0 / (SAMPLE_RATE as f64);
    let hp90_a = (1.0 / (2.0 * std::f64::consts::PI * 90.0)) / ((1.0 / (2.0 * std::f64::consts::PI * 90.0)) + dt);
    let hp440_a = (1.0 / (2.0 * std::f64::consts::PI * 440.0)) / ((1.0 / (2.0 * std::f64::consts::PI * 440.0)) + dt);
    let lp14k_a = dt / ((1.0 / (2.0 * std::f64::consts::PI * 14000.0)) + dt);

    let mut hp90_prev_in = 0.0f64;
    let mut hp90_prev_out = 0.0f64;
    let mut hp440_prev_in = 0.0f64;
    let mut hp440_prev_out = 0.0f64;
    let mut lp_out = 0.0f64;

    let mut wi = 0usize;
    // Apply any writes before start_cyc
    while wi < writes.len() && writes[wi].0 < start_cyc {
        apu.write(writes[wi].1, writes[wi].2, prg1);
        wi += 1;
    }

    let mut pcm: Vec<i16> = Vec::with_capacity(n_samples);
    let mut cur_cyc = start_cyc;
    let mut next_sample_cyc = start_cyc as f64 + cyc_per_sample;
    let mut acc = 0.0f64;
    let mut acc_n = 0u32;

    while cur_cyc < end_cyc {
        while wi < writes.len() && writes[wi].0 <= cur_cyc {
            apu.write(writes[wi].1, writes[wi].2, prg1);
            wi += 1;
        }
        acc += apu.step(prg1) as f64;
        acc_n += 1;
        cur_cyc += 1;
        if (cur_cyc as f64) >= next_sample_cyc {
            let raw = acc / (acc_n as f64);
            acc = 0.0;
            acc_n = 0;
            next_sample_cyc += cyc_per_sample;

            // NES analog filter chain
            let y1 = hp90_a * (hp90_prev_out + raw - hp90_prev_in);
            hp90_prev_in = raw;
            hp90_prev_out = y1;

            let y2 = hp440_a * (hp440_prev_out + y1 - hp440_prev_in);
            hp440_prev_in = y1;
            hp440_prev_out = y2;

            lp_out += lp14k_a * (y2 - lp_out);

            let s = (lp_out * 38000.0).clamp(-32767.0, 32767.0) as i16;
            pcm.push(s);
        }
    }

    // Write 16-bit mono PCM WAV
    let data_bytes = (pcm.len() * 2) as u32;
    let mut f = BufWriter::new(std::fs::File::create(&out_wav).expect("create wav"));
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    f.write_all(&1u16.to_le_bytes()).unwrap(); // mono
    f.write_all(&SAMPLE_RATE.to_le_bytes()).unwrap();
    f.write_all(&(SAMPLE_RATE * 2).to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data_bytes.to_le_bytes()).unwrap();
    for s in &pcm {
        f.write_all(&s.to_le_bytes()).unwrap();
    }
    f.flush().unwrap();

    let dur = pcm.len() as f64 / SAMPLE_RATE as f64;
    let exact_fps = frames as f64 / dur;
    let rms = (pcm.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / pcm.len().max(1) as f64).sqrt();
    println!(
        "rendered {}: samples={} ({:.3}s), exact_fps={:.6}, writes={}, rms={:.1}",
        out_wav.display(),
        pcm.len(),
        dur,
        exact_fps,
        writes.len(),
        rms
    );
}
