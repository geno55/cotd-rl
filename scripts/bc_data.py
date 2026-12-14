#!/usr/bin/env python3
"""Behaviour-cloning data from the searched full-clear action log: replay it through the RL env from
power-on (seed 0, no no-op prefix, so it reproduces the search start) and save (obs, mask, action).

python scripts/bc_data.py [--actions out/explore7_s1/actions_chain.bin] [--out out/bc/explore7_s1.npz]
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "training"))
from cotd_env import DEFAULT_POOL, EnvConfig, VecEnv  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--actions", default=str(DEFAULT_POOL))
    ap.add_argument("--out", default=str(ROOT / "out" / "bc" / "explore7_s1.npz"))
    args = ap.parse_args()
    acts = np.frombuffer(Path(args.actions).read_bytes(), np.uint8)
    env = VecEnv(1, EnvConfig(max_noop=0, stall_steps=10**9), seeds=[0], threads=1)
    obs_l, mask_l, act_l, prog_l = [], [], [], []
    obs, mask = env.observe()
    won = False
    for a in acts:
        obs_l.append(obs[0].copy())
        mask_l.append(mask[0].copy())
        act_l.append(a)
        obs, rew, term, trunc, mask, info = env.step([a])
        if term[0] or trunc[0]:
            won = bool(info[0][5])
            break
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    np.savez_compressed(out, obs=np.array(obs_l), mask=np.array(mask_l), act=np.array(act_l, np.int64),
                        obs_schema_hash=env.obs_schema_hash, engine_sha256=env.engine_sha)
    print(f"{len(act_l)} samples, ended won={won}; written {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
