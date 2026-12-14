"""ctypes wrapper over the cotd-py C ABI (crates/cotd-py). Buffers are numpy arrays owned here.

The DLL is copied to out/dll/cotd_py-<sha12>.dll before loading, so a rebuild never changes a
running job's engine, and the engine SHA is the SHA-256 of the exact binary in use.
"""

from __future__ import annotations

import ctypes as C
import hashlib
import shutil
from dataclasses import dataclass, fields
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_ROM = ROOT / ".game_data" / "rom" / "cotd.nes"
DEFAULT_POOL = ROOT / "out" / "explore7_s1" / "actions_chain.bin"

INFO_FIELDS = [
    "return", "steps", "progress", "stage", "deaths", "won", "fault", "start_kind",
    "start_progress", "seed", "frames", "paused_steps", "offplay_steps", "truncated",
    "game_over", "hp_lost", "pool_idx",
]

ACTION_NAMES = [
    "noop", "up", "down", "left", "right", "up_left", "up_right", "down_left", "down_right",
    "jab", "crouch_punch", "sweep", "duck", "jump_kick", "jump_kick_r", "jump_kick_l",
    "charge", "weapon_switch",
]

# Seed classes (disjoint): train seeds come from env index + episode * n (below 1e5 for normal runs).
SEEDS = {"train": 0, "val": 300_000, "locked_test": 400_000}


class _Config(C.Structure):
    _fields_ = [
        ("stall_steps", C.c_uint32),
        ("pool_prob", C.c_float),
        ("sticky_prob", C.c_float),
        ("max_noop", C.c_uint32),
        ("w_progress", C.c_float),
        ("w_stage", C.c_float),
        ("w_win", C.c_float),
        ("w_life", C.c_float),
        ("w_hp", C.c_float),
        ("w_energy", C.c_float),
        ("w_door", C.c_float),
        ("w_room", C.c_float),
        ("w_indoor", C.c_float),
        ("w_room_exit", C.c_float),
        ("w_combat", C.c_float),
    ]


@dataclass
class EnvConfig:
    stall_steps: int = 6000
    pool_prob: float = 0.0
    sticky_prob: float = 0.0
    max_noop: int = 30
    w_progress: float = 0.04
    w_stage: float = 2.0
    w_win: float = 25.0
    w_life: float = 1.0
    w_hp: float = 0.015
    w_energy: float = 0.20
    w_door: float = 0.4
    w_room: float = 0.8
    w_indoor: float = 4.5
    w_room_exit: float = 2.0
    w_combat: float = 1.0

    def c(self) -> _Config:
        return _Config(**{f.name: getattr(self, f.name) for f in fields(self)})


def _sha256(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def load_lib(dll: Path | None = None) -> tuple[C.CDLL, str]:
    src = dll or ROOT / "target" / "release" / "cotd_py.dll"
    sha = _sha256(src)
    dst = ROOT / "out" / "dll" / f"cotd_py-{sha[:12]}.dll"
    if not dst.exists():
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
    lib = C.CDLL(str(dst))
    P = C.c_void_p
    f32p, u8p, u64p = C.POINTER(C.c_float), C.POINTER(C.c_uint8), C.POINTER(C.c_uint64)
    sig = {
        "cotd_obs_dim": ([], C.c_uint32),
        "cotd_n_actions": ([], C.c_uint32),
        "cotd_info_dim": ([], C.c_uint32),
        "cotd_obs_schema": ([C.c_char_p, C.c_size_t], C.c_uint32),
        "cotd_rom_sha256": ([C.c_char_p, C.c_size_t], C.c_uint32),
        "cotd_new": ([C.c_char_p, C.c_char_p, C.c_uint32, C.c_uint32, C.POINTER(_Config), C.c_uint32], P),
        "cotd_free": ([P], None),
        "cotd_set_config": ([P, C.POINTER(_Config)], None),
        "cotd_pool_len": ([P], C.c_uint32),
        "cotd_pool_progress": ([P, f32p], None),
        "cotd_set_pool_range": ([P, C.c_uint32, C.c_uint32], None),
        "cotd_set_pool_weights": ([P, f32p], None),
        "cotd_set_live_s5_prob": ([P, C.c_float], None),
        "cotd_reset": ([P, u64p], None),
        "cotd_observe": ([P, f32p, u8p], None),
        "cotd_step": ([P, u8p, f32p, f32p, u8p, u8p, u8p, f32p], None),
        "cotd_teacher": ([P, C.c_double, u8p], None),
        "cotd_ram": ([P, C.c_uint32, u8p], None),
        "cotd_frames": ([P, C.c_uint32], C.c_uint64),
    }
    for name, (args, res) in sig.items():
        fn = getattr(lib, name)
        fn.argtypes = args
        fn.restype = res
    return lib, sha


def _ptr(a: np.ndarray, t):
    return a.ctypes.data_as(C.POINTER(t))


class VecEnv:
    """n envs with automatic reset. Arrays returned by step() are reused between calls."""

    def __init__(self, n: int, cfg: EnvConfig | None = None, seeds=None, pool_actions: Path | None = None,
                 pool_every: int = 128, threads: int = 16, rom: Path = DEFAULT_ROM, dll: Path | None = None):
        self.lib, self.engine_sha = load_lib(dll)
        lib = self.lib
        self.n = n
        self.obs_dim = lib.cotd_obs_dim()
        self.n_actions = lib.cotd_n_actions()
        self.info_dim = lib.cotd_info_dim()
        buf = C.create_string_buffer(256)
        lib.cotd_obs_schema(buf, 256)
        self.obs_schema = buf.value.decode()
        self.obs_schema_hash = hashlib.sha256(f"{self.obs_schema}|{self.obs_dim}".encode()).hexdigest()
        lib.cotd_rom_sha256(buf, 256)
        self.rom_sha256 = buf.value.decode()
        if _sha256(Path(rom)) != self.rom_sha256:
            raise RuntimeError("ROM SHA-256 does not match the one the sim was built from")
        self.cfg = cfg or EnvConfig()
        self._ccfg = self.cfg.c()
        pool = str(pool_actions).encode() if pool_actions else None
        self.h = lib.cotd_new(str(rom).encode(), pool, pool_every, n, C.byref(self._ccfg), threads)
        if not self.h:
            raise RuntimeError("cotd_new failed")
        self.pool_len = lib.cotd_pool_len(self.h)
        self.obs = np.zeros((n, self.obs_dim), np.float32)
        self.mask = np.zeros((n, self.n_actions), np.uint8)
        self.rew = np.zeros(n, np.float32)
        self.term = np.zeros(n, np.uint8)
        self.trunc = np.zeros(n, np.uint8)
        self.info = np.zeros((n, self.info_dim), np.float32)
        self._act = np.zeros(n, np.uint8)
        if seeds is not None:
            self.reset(seeds)
        else:
            self.observe()

    def close(self):
        if self.h:
            self.lib.cotd_free(self.h)
            self.h = None

    def __del__(self):
        try:
            self.close()
        except Exception:
            pass

    def set_config(self, cfg: EnvConfig):
        self.cfg = cfg
        self._ccfg = cfg.c()
        self.lib.cotd_set_config(self.h, C.byref(self._ccfg))

    def pool_progress(self) -> np.ndarray:
        out = np.zeros(self.pool_len, np.float32)
        if self.pool_len:
            self.lib.cotd_pool_progress(self.h, _ptr(out, C.c_float))
        return out

    def set_pool_range(self, lo: int, hi: int):
        self.lib.cotd_set_pool_range(self.h, lo, hi)

    def set_pool_weights(self, weights):
        w = np.ascontiguousarray(np.asarray(weights, dtype=np.float32))
        assert w.shape == (self.pool_len,)
        self.lib.cotd_set_pool_weights(self.h, _ptr(w, C.c_float))

    def set_live_s5_prob(self, p: float):
        self.lib.cotd_set_live_s5_prob(self.h, float(p))

    def reset(self, seeds):
        s = np.ascontiguousarray(np.asarray(seeds, dtype=np.uint64))
        assert s.shape == (self.n,)
        self.lib.cotd_reset(self.h, _ptr(s, C.c_uint64))
        return self.observe()

    def observe(self):
        self.lib.cotd_observe(self.h, _ptr(self.obs, C.c_float), _ptr(self.mask, C.c_uint8))
        return self.obs, self.mask

    def step(self, actions):
        a = self._act
        a[:] = actions
        self.lib.cotd_step(self.h, _ptr(a, C.c_uint8), _ptr(self.obs, C.c_float), _ptr(self.rew, C.c_float),
                           _ptr(self.term, C.c_uint8), _ptr(self.trunc, C.c_uint8), _ptr(self.mask, C.c_uint8),
                           _ptr(self.info, C.c_float))
        return self.obs, self.rew, self.term, self.trunc, self.mask, self.info

    def teacher(self, noise: float = 0.0) -> np.ndarray:
        out = np.zeros(self.n, np.uint8)
        self.lib.cotd_teacher(self.h, noise, _ptr(out, C.c_uint8))
        return out

    def ram(self, i: int) -> np.ndarray:
        out = np.zeros(2048, np.uint8)
        self.lib.cotd_ram(self.h, i, _ptr(out, C.c_uint8))
        return out

    def frames(self, i: int) -> int:
        return self.lib.cotd_frames(self.h, i)

    def sha_lock(self) -> dict:
        return {"engine_sha256": self.engine_sha, "obs_schema_hash": self.obs_schema_hash,
                "obs_schema": self.obs_schema, "rom_sha256": self.rom_sha256}


def episode_infos(info: np.ndarray, done: np.ndarray) -> list[dict]:
    return [dict(zip(INFO_FIELDS, map(float, info[i]))) for i in np.nonzero(done)[0]]
