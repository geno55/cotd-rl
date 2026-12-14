#!/usr/bin/env python3
"""Single-episode microscope: run one policy episode and print state + action every K steps.

python scripts/microscope.py runs/<name>/latest.pt [--seed S] [--steps N] [--every K] [--pool IDX]
"""

from __future__ import annotations

import argparse
import sys
from collections import Counter
from pathlib import Path

import numpy as np
import torch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "training"))
from cotd_env import ACTION_NAMES, DEFAULT_POOL, EnvConfig, VecEnv  # noqa: E402
from fast_rl_primitives import fast_masked_sample  # noqa: E402
from policy import load_policy  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("ckpt")
    ap.add_argument("--seed", type=int, default=300000)
    ap.add_argument("--steps", type=int, default=1500)
    ap.add_argument("--every", type=int, default=20)
    ap.add_argument("--pool", type=int, default=-1)
    ap.add_argument("--pool-every", type=int, default=0)
    ap.add_argument("--greedy", action="store_true")
    args = ap.parse_args()
    dev = torch.device("cuda")
    ck = torch.load(args.ckpt, map_location=dev)
    net = load_policy(ck, dev).eval()
    pool = args.pool >= 0
    env = VecEnv(1, EnvConfig(stall_steps=10**6, pool_prob=1.0 if pool else 0.0), seeds=[args.seed],
                 pool_actions=DEFAULT_POOL if pool else None, pool_every=args.pool_every, threads=1)
    if pool:
        env.set_pool_range(args.pool, args.pool + 1)
        obs, mask = env.reset([args.seed])
    else:
        obs, mask = env.observe()
    window = Counter()
    for t in range(args.steps):
        with torch.no_grad():
            logits, v = net(torch.from_numpy(obs).to(dev))
            a, _ = fast_masked_sample(logits, torch.from_numpy(mask).to(dev).float(), deterministic=args.greedy)
            probs = torch.softmax(logits[0].float(), -1).cpu().numpy()
        a = int(a[0])
        window[ACTION_NAMES[a]] += 1
        obs, rew, term, trunc, mask, info = env.step([a])
        if t % args.every == 0 or term[0] or trunc[0]:
            r = env.ram(0)
            top = ", ".join(f"{ACTION_NAMES[i]} {probs[i]:.2f}" for i in np.argsort(-probs)[:3])
            print(f"t{t:5d} st{r[0x0A]} sc{r[0x38]} lock{r[0x6A]} door{r[0x8C]} in{r[0x6F]} "
                  f"p=({r[0x207]:3d},{r[0x204]:3d}) hp{int(np.int8(r[0x56])):3d} L{r[0x15]} "
                  f"v={float(v[0]):+.3f} r={float(rew[0]):+.4f} | top: {top} | did: {dict(window.most_common(3))}")
            window.clear()
        if term[0] or trunc[0]:
            print("episode end", dict(zip(["return", "steps", "progress"], info[0][:3].tolist())))
            break
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
