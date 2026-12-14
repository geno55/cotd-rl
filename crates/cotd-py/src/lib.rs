//! C ABI over `cotd_env::rl::VecEnv`, written into caller-owned buffers (numpy arrays via ctypes;
//! ctypes releases the GIL during each call). See `training/cotd_env.py`.

use cotd_env::rl::{self, Config, VecEnv};
use cotd_env::N_ACTIONS;
use std::ffi::{c_char, CStr};
use std::slice;

pub struct Handle {
    v: VecEnv,
}

fn cstr(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

#[no_mangle]
pub extern "C" fn cotd_obs_dim() -> u32 {
    rl::OBS_DIM as u32
}
#[no_mangle]
pub extern "C" fn cotd_n_actions() -> u32 {
    N_ACTIONS as u32
}
#[no_mangle]
pub extern "C" fn cotd_info_dim() -> u32 {
    rl::INFO_DIM as u32
}

/// Copy a NUL-terminated string into `buf` (at most `len` bytes including NUL).
fn put(s: &str, buf: *mut u8, len: usize) -> u32 {
    let b = s.as_bytes();
    let n = b.len().min(len.saturating_sub(1));
    unsafe {
        std::ptr::copy_nonoverlapping(b.as_ptr(), buf, n);
        *buf.add(n) = 0;
    }
    n as u32
}
#[no_mangle]
pub extern "C" fn cotd_obs_schema(buf: *mut u8, len: usize) -> u32 {
    put(rl::OBS_SCHEMA, buf, len)
}
#[no_mangle]
pub extern "C" fn cotd_rom_sha256(buf: *mut u8, len: usize) -> u32 {
    put(cotd_sim::ROM_SHA256, buf, len)
}

/// Create `n` envs. `pool_actions` (may be null) is an action log replayed from power-on to build
/// the start-state pool, one state every `pool_every` actions. Returns null on failure.
#[no_mangle]
pub extern "C" fn cotd_new(
    rom: *const c_char,
    pool_actions: *const c_char,
    pool_every: u32,
    n: u32,
    cfg: *const Config,
    threads: u32,
) -> *mut Handle {
    let Some(rom) = cstr(rom) else { return std::ptr::null_mut() };
    let Ok(rom) = cotd_sim::load_rom(std::path::Path::new(&rom)) else { return std::ptr::null_mut() };
    let pool = match cstr(pool_actions) {
        Some(p) => match std::fs::read(&p) {
            Ok(a) => rl::build_pool(&rom, &a, pool_every as usize),
            Err(_) => return std::ptr::null_mut(),
        },
        None => Vec::new(),
    };
    let cfg = if cfg.is_null() { Config::default() } else { unsafe { *cfg } };
    let v = VecEnv::new(&rom, n as usize, cfg, pool, threads.max(1) as usize);
    Box::into_raw(Box::new(Handle { v }))
}

#[no_mangle]
pub extern "C" fn cotd_free(h: *mut Handle) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

#[no_mangle]
pub extern "C" fn cotd_set_config(h: *mut Handle, cfg: *const Config) {
    let h = unsafe { &mut *h };
    h.v.cfg = unsafe { *cfg };
}

#[no_mangle]
pub extern "C" fn cotd_pool_len(h: *const Handle) -> u32 {
    unsafe { &*h }.v.pool_len() as u32
}

/// Progress value of each pool entry (len = cotd_pool_len).
#[no_mangle]
pub extern "C" fn cotd_pool_progress(h: *const Handle, out: *mut f32) {
    let h = unsafe { &*h };
    let n = h.v.pool_len();
    let o = unsafe { slice::from_raw_parts_mut(out, n) };
    for (i, v) in o.iter_mut().enumerate() {
        *v = h.v.pool_progress(i) as f32;
    }
}

#[no_mangle]
pub extern "C" fn cotd_set_pool_range(h: *mut Handle, lo: u32, hi: u32) {
    unsafe { &mut *h }.v.set_pool_range(lo as usize, hi as usize);
}

#[no_mangle]
pub extern "C" fn cotd_set_pool_weights(h: *mut Handle, w: *const f32) {
    let h = unsafe { &mut *h };
    let n = h.v.pool_len();
    if n > 0 && !w.is_null() {
        let ws = unsafe { slice::from_raw_parts(w, n) };
        h.v.set_pool_weights(ws);
    }
}

#[no_mangle]
pub extern "C" fn cotd_set_live_s5_prob(h: *mut Handle, p: f32) {
    unsafe { &mut *h }.v.set_live_s5_prob(p);
}

/// Reset all envs; `seeds` has n entries.
#[no_mangle]
pub extern "C" fn cotd_reset(h: *mut Handle, seeds: *const u64) {
    let h = unsafe { &mut *h };
    let n = h.v.n();
    let s = unsafe { slice::from_raw_parts(seeds, n) }.to_vec();
    h.v.reset(&s);
}

#[no_mangle]
pub extern "C" fn cotd_observe(h: *const Handle, obs: *mut f32, mask: *mut u8) {
    let h = unsafe { &*h };
    let n = h.v.n();
    let obs = unsafe { slice::from_raw_parts_mut(obs, n * rl::OBS_DIM) };
    let mask = unsafe { slice::from_raw_parts_mut(mask, n * N_ACTIONS) };
    h.v.write_obs(obs, mask);
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cotd_step(
    h: *mut Handle,
    actions: *const u8,
    obs: *mut f32,
    rew: *mut f32,
    term: *mut u8,
    trunc: *mut u8,
    mask: *mut u8,
    info: *mut f32,
) {
    let h = unsafe { &mut *h };
    let n = h.v.n();
    unsafe {
        h.v.step(
            slice::from_raw_parts(actions, n),
            slice::from_raw_parts_mut(obs, n * rl::OBS_DIM),
            slice::from_raw_parts_mut(rew, n),
            slice::from_raw_parts_mut(term, n),
            slice::from_raw_parts_mut(trunc, n),
            slice::from_raw_parts_mut(mask, n * N_ACTIONS),
            slice::from_raw_parts_mut(info, n * rl::INFO_DIM),
        );
    }
}

/// Scripted teacher's action per env (`noise` = probability of a random action).
#[no_mangle]
pub extern "C" fn cotd_teacher(h: *mut Handle, noise: f64, out: *mut u8) {
    let h = unsafe { &mut *h };
    let n = h.v.n();
    h.v.teacher(noise, unsafe { slice::from_raw_parts_mut(out, n) });
}

/// Copy env `i`'s 2 KB RAM into `out` (diagnostics, Truth Gate).
#[no_mangle]
pub extern "C" fn cotd_ram(h: *const Handle, i: u32, out: *mut u8) {
    let h = unsafe { &*h };
    let ram = &h.v.envs[i as usize].g.sim.m.ram;
    unsafe { std::ptr::copy_nonoverlapping(ram.as_ptr(), out, ram.len()) };
}

/// Frames simulated by env `i` since power-on.
#[no_mangle]
pub extern "C" fn cotd_frames(h: *const Handle, i: u32) -> u64 {
    unsafe { &*h }.v.envs[i as usize].g.frames
}
