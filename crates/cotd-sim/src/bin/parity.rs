//! Replay an oracle recording (oracle/record.lua) through the Rust sim and compare RAM at every
//! NMI handler entry, nested NMIs included.
//!
//! usage: parity --rec out/record_X/rec.bin [--rom .game_data/rom/cotd.nes] [--mask FILE]
//!               [--max-report 20] [--cycles] [--trace] [--movie FILE (chunked recordings)]
//!
//! At each NMI entry the sim's RAM is compared with the oracle record of the same NMI, and the
//! oracle's pad byte for that NMI is applied. The first mismatching record is printed with every
//! differing address. `--cycles` also reports NMI entry cycle differences (sim minus oracle,
//! relative to the first NMI) larger than 6. Exit code: 0 all records match, 1 mismatch, 2 sim fault.
use cotd_sim::machine::Machine;
use cotd_sim::{load_rom, Sim};
use std::cell::RefCell;
use std::path::PathBuf;

const HDR: usize = 4 + 4 + 8 + 1 + 1 + 8;
const REC: usize = HDR + 2048;

struct Check {
    rec: Vec<u8>,
    n: usize,
    k: usize,
    mask: Vec<bool>,
    cycles: bool,
    max_report: usize,
    cyc_reports: usize,
    cyc0: Option<(u64, u64)>,
    mismatch: bool,
    verbose_from: usize,
    /// chunked recordings (record.lua START): NMIs before the first record take their pad from the
    /// movie (index = sim frame_no at NMI entry) and are not compared
    movie: Vec<u8>,
    skip: u64,
    entries: u64,
}

thread_local! {
    static CHECK: RefCell<Option<Check>> = const { RefCell::new(None) };
}

fn on_entry(m: &mut Machine) {
    CHECK.with(|c| {
        let mut g = c.borrow_mut();
        let ck = g.as_mut().unwrap();
        if ck.k >= ck.n || ck.mismatch {
            return;
        }
        ck.entries += 1;
        let mpad = ck.movie.get(m.frame_no as usize).copied().unwrap_or(0);
        if ck.skip > 0 && ck.k == 0 && ck.entries <= ck.skip {
            // old chunked recordings (START=n): align on the NMI index
            m.pad[0] = mpad;
            return;
        }
        if ck.skip == 0 && !ck.movie.is_empty() && ck.k == 0 {
            // align on the first record's frame (record.lua movie runs store the sim frame_no)
            // ppu.frameCount is already incremented at NMI entry: record frame = sim frame_no + 1
            let f0 = u32::from_le_bytes(ck.rec[4..8].try_into().unwrap()) as u64 - 1;
            if m.frame_no < f0 {
                m.pad[0] = mpad;
                return;
            }
            println!("first compared NMI: sim frame_no {} (entry {}), record frame {} index {}", m.frame_no, ck.entries, f0, ck.skip);
        }
        let k = ck.k;
        let r = &ck.rec[k * REC..(k + 1) * REC];
        let frame = u32::from_le_bytes(r[4..8].try_into().unwrap());
        let cyc_o = u64::from_le_bytes(r[8..16].try_into().unwrap());
        let pad = r[16];
        let ram_o = &r[HDR..HDR + 2048];
        let diffs: Vec<usize> = (0..0x800).filter(|&a| !ck.mask[a] && m.ram[a] != ram_o[a]).collect();
        if !diffs.is_empty() {
            let rti_o = u64::from_le_bytes(r[18..26].try_into().unwrap());
            println!("at mismatch: oracle entry {} prevRTI {} | sim entry {} prevRTI {}", cyc_o, rti_o, m.cyc, m.last_rti_cycle);
            let sp0 = m.spr0_pos();
            let bm = m.beam();
            println!("  sim ppu: mask {:02X} ctrl {:02X} tt {:04X} rt {:04X} fx {} oam0 {:02X?} mapper {:02X} spr0 {:?} beam {:?} frame {}", m.ppumask, m.ppuctrl, m.tt, m.rt, m.rfx, &m.oam[0..4], m.mapper, sp0, bm, m.frame_no);
            println!("MISMATCH at NMI record {} (oracle frame {}, sim depth {}), {} bytes differ:", k, frame, m.nmi_depth, diffs.len());
            for &a in diffs.iter().take(ck.max_report) {
                println!("  ${:03X}: sim {:02X} oracle {:02X}", a, m.ram[a], ram_o[a]);
            }
            let pads: Vec<String> = (k.saturating_sub(8)..=k).map(|j| format!("{:02X}", ck.rec[j * REC + 16])).collect();
            println!("  pads k-8..k: {}", pads.join(" "));
            ck.mismatch = true;
            m.set_fault(format!("parity mismatch at record {}", k));
            return;
        }
        if ck.cycles {
            let (o0, s0) = *ck.cyc0.get_or_insert((cyc_o, m.cyc));
            let d = (m.cyc - s0) as i64 - (cyc_o - o0) as i64;
            if d.abs() > 6 && ck.cyc_reports < ck.max_report {
                println!("cycles: record {} (frame {}, depth {}) sim-oracle {}", k, frame, m.nmi_depth, d);
                ck.cyc_reports += 1;
            }
        }
        if k >= ck.verbose_from {
            let sp0 = m.spr0_pos();
            let rti_o = u64::from_le_bytes(r[18..26].try_into().unwrap());
            let (o0, s0) = *ck.cyc0.get_or_insert((cyc_o, m.cyc));
            println!("rec {} frame {} depth {} oracle entry {} prevRTI {} | sim entry {} prevRTI {} (sim-oracle {}) | ppumask {:02X} ctrl {:02X} tt {:04X} rt {:04X} oam0 {:02X?} mapper {:02X} spr0 {:?}", k, frame, m.nmi_depth, cyc_o - o0, rti_o.wrapping_sub(o0), m.cyc - s0, m.last_rti_cycle.wrapping_sub(s0), (m.cyc - s0) as i64 - (cyc_o - o0) as i64, m.ppumask, m.ppuctrl, m.tt, m.rt, &m.oam[0..4], m.mapper, sp0);
        }
        m.pad[0] = if ck.movie.is_empty() { pad } else { mpad };
        ck.k += 1;
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).map(|i| args[i + 1].clone());
    let rom = PathBuf::from(get("--rom").unwrap_or(".game_data/rom/cotd.nes".into()));
    let rec = std::fs::read(get("--rec").expect("--rec FILE")).expect("read rec");
    let max_report: usize = get("--max-report").map(|s| s.parse().unwrap()).unwrap_or(20);
    let mut mask = vec![false; 0x800];
    for a in 0x100..0x200 {
        mask[a] = true; // stack page: pushed return addresses differ (idle-loop PC, nesting point)
    }
    if let Some(p) = get("--mask") {
        for line in std::fs::read_to_string(p).unwrap().lines() {
            let l = line.split('#').next().unwrap().trim();
            if l.is_empty() {
                continue;
            }
            let (a, b) = l.split_once('-').unwrap_or((l, l));
            let a = usize::from_str_radix(a.trim().trim_start_matches('$'), 16).unwrap();
            let b = usize::from_str_radix(b.trim().trim_start_matches('$'), 16).unwrap();
            for i in a..=b {
                mask[i] = true;
            }
        }
    }
    let n = rec.len() / REC;
    let skip = if n > 0 { u32::from_le_bytes(rec[0..4].try_into().unwrap()) as u64 } else { 0 };
    if skip > 0 && get("--movie").is_none() {
        panic!("recording starts at NMI {}: pass --movie (the movie it was recorded from)", skip);
    }
    CHECK.with(|c| {
        *c.borrow_mut() = Some(Check {
            rec,
            n,
            k: 0,
            mask,
            cycles: args.iter().any(|a| a == "--cycles"),
            max_report,
            cyc_reports: 0,
            cyc0: None,
            mismatch: false,
            verbose_from: get("--verbose-from").map(|s| s.parse().unwrap()).unwrap_or(usize::MAX),
            movie: get("--movie").map(|p| std::fs::read(p).expect("read movie")).unwrap_or_default(),
            skip,
            entries: 0,
        })
    });
    let rom = load_rom(&rom).expect("rom");
    let mut sim = Sim::new(&rom);
    sim.m.tracing = args.iter().any(|a| a == "--trace");
    sim.m.on_nmi_entry = Some(on_entry);
    let t0 = std::time::Instant::now();
    loop {
        let done = CHECK.with(|c| {
            let g = c.borrow();
            let ck = g.as_ref().unwrap();
            ck.k >= ck.n || ck.mismatch
        });
        if done || sim.fault().is_some() {
            break;
        }
        sim.step(0);
    }
    let (k, mism) = CHECK.with(|c| {
        let g = c.borrow();
        let ck = g.as_ref().unwrap();
        (ck.k, ck.mismatch)
    });
    if mism {
        if sim.m.tracing {
            let t = &sim.m.trace;
            let from = get("--trace-from").map(|s| s.parse::<u64>().unwrap()).unwrap_or(0);
            for e in t.iter().filter(|e| e.3 >= from) {
                println!("  call f_{}_{:04X} (bank {} mapped) cyc {}", e.0, e.1, e.2, e.3);
            }
        }
        std::process::exit(1);
    }
    if let Some(f) = sim.fault() {
        println!("SIM FAULT after {} matching records: {}", k, f);
        let m = &sim.m;
        println!("  bank {} mapper {:02X} $9F {:02X} ppuctrl {:02X} pending {}", m.bank, m.mapper, m.ram[0x9F], m.ppuctrl, m.nmi_pending);
        let t = &m.trace;
        for e in &t[t.len().saturating_sub(30)..] {
            println!("  call f_{}_{:04X} (bank {} mapped) cyc {}", e.0, e.1, e.2, e.3);
        }
        std::process::exit(2);
    }
    println!("OK: {} records match ({:.2}s)", k, t0.elapsed().as_secs_f64());
}
