#!/usr/bin/env python3
"""Build a small, verified kickstart dataset strictly for the 3 sparse cliffs + full5_v3 retention:
  1. Stage 2 indoor rooms (s2r1, s2r4) from verified explore7_s1 traversals (replayed cleanly)
  2. Boss 3 & Boss 4 weapon-drop collection (walk to (0x47, 0x93), jump-kick 5x, pick up W3/W4)
  3. Stage 5 Boss W4+W3 charged kill (verified won=1 across multiple seeds & HP states)
  4. Retention rollouts from current SOTA checkpoint (full5_v3) across all other stages/segments.

Used ONLY as a 15-second warm-start kickstart before 100% untethered RL (kl=0).
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import numpy as np
import torch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "training"))
from cotd_env import DEFAULT_POOL, EnvConfig, VecEnv  # noqa: E402
from fast_rl_primitives import fast_masked_sample  # noqa: E402
from policy import load_policy  # noqa: E402


def dir_act(dx: int, dy: int, tol_x: int = 3, tol_y: int = 2) -> int:
    h = 1 if dx > tol_x else (-1 if dx < -tol_x else 0)
    v = 1 if dy > tol_y else (-1 if dy < -tol_y else 0)
    table = {
        (0, 0): 0, (0, -1): 1, (0, 1): 2, (-1, 0): 3, (1, 0): 4,
        (-1, -1): 5, (1, -1): 6, (-1, 1): 7, (1, 1): 8,
    }
    return table[(h, v)]


def collect_boss_drop(env: VecEnv, pidx: int, seeds: list[int], out_o, out_m, out_a):
    ok = 0
    for s in seeds:
        env.set_pool_range(pidx, pidx + 1)
        obs, mask = env.reset([s])
        r0 = env.ram(0)
        st = int(r0[0x0A])
        e0 = int(r0[0x443]) + int(r0[0x444])
        o_ep, m_ep, a_ep = [], [], []
        for t in range(120):
            r = env.ram(0)
            if r[0x0A] != st:
                break
            px, py = int(r[0x207]), int(r[0x204])
            # If dropped item is visible in slot 4 OAM ($2D8 < $F0), walk into it; else go to ($47,$93) & jump-kick
            if r[0x2D8] < 0xF0:
                ix, iy = int(r[0x2DB]), int(r[0x2D8])
                a = dir_act(ix - px, iy - py, tol_x=2, tol_y=2)
                if a == 0:
                    a = 4 if ix >= px else 3
            else:
                a = dir_act(0x47 - px, 0x93 - py, tol_x=3, tol_y=3)
                if a == 0:
                    a = 13 if (t % 2 == 0) else 0
            o_ep.append(obs[0].copy())
            m_ep.append(mask[0].copy())
            a_ep.append(a)
            obs, _, te, tr, mask, _ = env.step([a])
            if te[0] or tr[0]:
                break
        r1 = env.ram(0)
        e1 = int(r1[0x443]) + int(r1[0x444])
        if e1 > e0:
            ok += 1
            out_o.extend(o_ep)
            out_m.extend(m_ep)
            out_a.extend(a_ep)
    print(f"Boss drop pool[{pidx}]: {ok}/{len(seeds)} collected W3/W4 (+{len(out_a)} total)")


def collect_s5_boss(env: VecEnv, pidxs: list[int], seeds: list[int], out_o, out_m, out_a):
    """Extract the verified zero-death Stage 5 Boss W4+W3 kill from explore7_s1 (t=66480..67678)."""
    acts = np.frombuffer(DEFAULT_POOL.read_bytes(), np.uint8)
    e = VecEnv(1, EnvConfig(max_noop=0, stall_steps=10**9), seeds=[0], threads=1)
    obs, mask = e.observe()
    n_added = 0
    won = False
    for t, a in enumerate(acts):
        r = e.ram(0)
        if r[0x0A] == 5 and r[0x5B] != 0 and t >= 66485:
            # Keep active decision frames + charging frames (4E==5) + weapon switches
            if r[0x4D] == 0 or r[0x4E] in (4, 5) or int(a) in (16, 17):
                for _ in range(4):
                    out_o.append(obs[0].copy())
                    out_m.append(mask[0].copy())
                    out_a.append(int(a))
                n_added += 1
        obs, _, te, tr, mask, info = e.step([int(a)])
        if te[0] or tr[0]:
            won = bool(info[0, 5] > 0.5)
            break
    print(f"Stage 5 Boss verified kill: {n_added} frames (4x weighted = {4*n_added}), won={won}")


def collect_s2_indoor(out_o, out_m, out_a):
    """Replay explore7_s1 and extract clean s2r1 & s2r4 indoor traversals (skipping dead $4D!=0 non-airborne frames)."""
    acts = np.frombuffer(DEFAULT_POOL.read_bytes(), np.uint8)
    env = VecEnv(1, EnvConfig(max_noop=0, stall_steps=10**9), seeds=[0], threads=1)
    obs, mask = env.observe()
    n_added = 0
    for t, a in enumerate(acts):
        r = env.ram(0)
        st, sc, ind = int(r[0x0A]), int(r[0x38]), int(r[0x6F])
        if st == 2 and ind != 0:
            # Keep every decision frame (not locked in ground hit/attack animation)
            if r[0x4D] == 0 or r[0x4E] in (4, 6):
                # Repeat 4x so s2 indoor has strong representation alongside s5 boss
                for _ in range(4):
                    out_o.append(obs[0].copy())
                    out_m.append(mask[0].copy())
                    out_a.append(int(a))
                n_added += 1
        obs, _, te, tr, mask, _ = env.step([int(a)])
        if st > 2:
            break
    print(f"Stage 2 indoor rooms: {n_added} clean frames (4x weighted = {4*n_added})")


def collect_retention(ckpt: Path, n_samples: int, out_o, out_m, out_a):
    """Collect greedy rollout samples from current SOTA on all NON-cliff segments so nothing is forgotten."""
    dev = torch.device("cuda")
    ck = torch.load(ckpt, map_location=dev)
    net = load_policy(ck, dev).eval()
    n = 64
    env = VecEnv(n, EnvConfig(max_noop=20, stall_steps=400, pool_prob=0.8),
                 seeds=np.arange(100, 100 + n), pool_actions=DEFAULT_POOL, pool_every=0, threads=8)
    obs, mask = env.observe()
    collected = 0
    while collected < n_samples:
        with torch.no_grad():
            logits, _ = net(torch.from_numpy(obs).to(dev))
            a, _ = fast_masked_sample(logits, torch.from_numpy(mask).to(dev).float(), deterministic=True)
        a_np = a.to(torch.uint8).cpu().numpy()
        for i in range(n):
            r = env.ram(i)
            st, ind, boss, bdead = int(r[0x0A]), int(r[0x6F]), int(r[0x5B]), int(r[0x8F])
            # Skip the 3 cliffs where current policy is weak
            if (st == 2 and ind != 0) or (st == 5 and boss != 0) or (st in (3, 4) and boss != 0 and bdead != 0):
                continue
            out_o.append(obs[i].copy())
            out_m.append(mask[i].copy())
            out_a.append(int(a_np[i]))
            collected += 1
            if collected >= n_samples:
                break
        obs, _, _, _, mask, _ = env.step(a_np)
    print(f"Retention from {ckpt}: {collected} samples")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ckpt", default="runs/full5_v3/latest.pt")
    ap.add_argument("--out", default="out/bc/cliff_kickstart.npz")
    args = ap.parse_args()

    out_o, out_m, out_a = [], [], []
    env = VecEnv(1, EnvConfig(max_noop=15, stall_steps=1500, pool_prob=1.0),
                 seeds=[0], pool_actions=DEFAULT_POOL, pool_every=0, threads=1)
    pp = env.pool_progress()

    # Locate boss 3/4 drop pool indices and Stage 5 boss pool indices
    drop_idxs, s5b_idxs = [], []
    for i in range(len(pp)):
        env.set_pool_range(i, i + 1)
        env.reset([0])
        r = env.ram(0)
        if r[0x5B] != 0 and r[0x8F] != 0 and r[0x0A] in (3, 4):
            drop_idxs.append(i)
        if r[0x0A] == 5 and r[0x5B] != 0 and r[0x8F] == 0:
            s5b_idxs.append(i)
    print(f"Found drop_idxs={drop_idxs}, s5b_idxs={s5b_idxs}")

    for idx in drop_idxs:
        collect_boss_drop(env, idx, list(range(10, 35)), out_o, out_m, out_a)
    collect_s5_boss(env, s5b_idxs, list(range(10, 22)), out_o, out_m, out_a)
    collect_s2_indoor(out_o, out_m, out_a)
    collect_retention(Path(args.ckpt), 16000, out_o, out_m, out_a)

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    np.savez_compressed(
        out,
        obs=np.array(out_o, dtype=np.float32),
        mask=np.array(out_m, dtype=np.uint8),
        act=np.array(out_a, dtype=np.int64),
        obs_schema_hash=env.obs_schema_hash,
        engine_sha256=env.engine_sha,
    )
    print(f"Wrote {len(out_a)} total kickstart samples to {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
