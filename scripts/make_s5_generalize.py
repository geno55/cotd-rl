#!/usr/bin/env python3
"""Build train-seed-only Stage 5 Boss W3 generalization & s5 sc5 unburying dataset.
Strictly uses TRAIN seeds (1000..1063, never val >=300_000 or locked_test >=400_000).
Uses our own live_s5_sota_v8 policy for full-game retention + verifies clean right/left W3 finishes
across diverse (bhp=0..3, e3=4..16, hp=1..16, px) states reached on train seeds.
"""
from __future__ import annotations

import sys
from pathlib import Path
import numpy as np
import torch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "training"))
from cotd_env import EnvConfig, VecEnv  # noqa: E402
from fast_rl_primitives import fast_masked_sample  # noqa: E402
from policy import load_policy  # noqa: E402


def w3_finish_action(r: np.ndarray, _hold: int) -> tuple[int, int]:
    """Exact Markov W3 finish rule on observable RAM ($60, $4D, $4E, $0C, $0D, dx, dy) for train-seed data gen."""
    w = int(r[0x60])
    if w != 3:
        return 17, 0
    busy, m, d0, c0 = int(r[0x4D]), int(r[0x4E]), int(r[0x0D]), int(r[0x0C])
    if m == 5:
        if c0 > 0 or d0 >= 32:
            return 0, 0
        return 16, 0
    if busy != 0:
        return 0, 0
    # Only adjust alignment if off-axis or facing away (never chase during knockback)
    px, py = int(r[0x207]), int(r[0x204])
    bx, by = int(r[0x24B]), int(r[0x248])
    f = int(r[0x3F])
    dx, dy = bx - px, by - py
    if dx > 0 and f != 0:
        return 4, 0
    if dx < 0 and f != 1:
        return 3, 0
    if dy > 10:
        return 2, 0
    if dy < -10:
        return 1, 0
    if abs(dx) > 64:
        return (4 if dx > 0 else 3), 0
    return 16, 0


def main() -> int:
    dev = torch.device("cuda")
    ck = torch.load(ROOT / "runs/live_s5_sota_v8/latest.pt", map_location=dev)
    net = load_policy(ck, dev).eval()

    # Run 48 TRAIN seeds (1000..1047) with live_s5_sota_v8; once Stage 5 Boss hits e4==0 (any bhp>=0, any hp, any px),
    # record the verified W3 finish trajectory! Also keep clean retention samples across ALL 5 stages (incl. winning s5 sc5!).
    N = 48
    env = VecEnv(N, EnvConfig(stall_steps=1500, pool_prob=0.0), seeds=np.arange(1000, 1000 + N), threads=8)
    obs, mask = env.observe()
    done = [False] * N
    hold = [0] * N

    w3_traj = [[] for _ in range(N)]
    sc5_traj = [[] for _ in range(N)]
    ret_obs, ret_mask, ret_act = [], [], []
    w3_wins = 0
    sc5_clears = 0
    entered_boss = [False] * N
    won_flag = [False] * N
    s5_w3_stats = []

    for t in range(25000):
        with torch.no_grad():
            logits, _ = net(torch.from_numpy(obs).to(dev))
            a_g, _ = fast_masked_sample(logits[:N // 2], torch.from_numpy(mask[:N // 2]).to(dev).float(), deterministic=True)
            a_s, _ = fast_masked_sample(logits[N // 2:], torch.from_numpy(mask[N // 2:]).to(dev).float(), deterministic=False)
            a_np = np.concatenate([a_g.cpu().numpy(), a_s.cpu().numpy()]).astype(np.uint8)

        for i in range(N):
            if done[i]:
                continue
            r = env.ram(i)
            st, sc, ind, boss, bdead = int(r[0x0A]), int(r[0x38]), int(r[0x6F]), int(r[0x5B]), int(r[0x8F])
            e3, e4 = int(r[0x443]), int(r[0x444])
            bhp = int(np.int8(r[0x8E]))

            if st == 5 and boss and bdead == 0 and e4 == 0 and e3 >= 3 and bhp >= 0:
                if len(w3_traj[i]) == 0:
                    s5_w3_stats.append((i, bhp, int(np.int8(r[0x56])), int(r[0x207]), int(r[0x24B])))
                ai, nh = w3_finish_action(r, hold[i])
                hold[i] = nh
                a_np[i] = ai
                w3_traj[i].append((obs[i].copy(), mask[i].copy(), ai))
            else:
                hold[i] = 0
                if st == 5 and sc == 5 and not ind and not boss:
                    sc5_traj[i].append((obs[i].copy(), mask[i].copy(), int(a_np[i])))
                elif st == 5 and boss and not entered_boss[i]:
                    entered_boss[i] = True
                    sc5_clears += 1
                keep_prob = 0.50 if (st == 5 and boss) else (0.02 if st <= 4 else 0.08)
                if np.random.random() < keep_prob:
                    ret_obs.append(obs[i].copy())
                    ret_mask.append(mask[i].copy())
                    ret_act.append(int(a_np[i]))

        obs, _, term, trunc, mask, info = env.step(a_np)
        for i in range(N):
            if done[i]:
                continue
            if term[i] or trunc[i]:
                done[i] = True
                if info[i][5] > 0.5:
                    won_flag[i] = True
                    if len(w3_traj[i]) > 0:
                        w3_wins += 1
        if all(done):
            break

    w3_good = [s for i in range(N) if won_flag[i] for s in w3_traj[i]]
    sc5_good = [s for i in range(N) if entered_boss[i] and len(sc5_traj[i]) < 1200 for s in sc5_traj[i]]
    print(f"48 TRAIN seeds: sc5_clears={sc5_clears}/48, total_wins={sum(won_flag)}/48, w3_wins={w3_wins}, "
          f"w3_good={len(w3_good)}, sc5_good={len(sc5_good)}, ret={len(ret_act)}")
    print(f"Sample W3 start states (env, bhp, hp, px, bx): {s5_w3_stats[:12]}")

    all_obs, all_mask, all_act = [], [], []
    def add_rep(samples, rep):
        for _ in range(rep):
            for o, m, a in samples:
                all_obs.append(o); all_mask.append(m); all_act.append(a)

    # Balance: ~12k W3 winning finish samples across diverse bhp/e3/hp/px + ~6k clean sc5 clears + ~20k retention
    w3_rep = max(1, 12000 // max(1, len(w3_good)))
    add_rep(w3_good, w3_rep)
    if sc5_good:
        idx_sc5 = np.random.choice(len(sc5_good), size=min(6000, len(sc5_good)), replace=False)
        for k in idx_sc5:
            o, m, a = sc5_good[k]
            all_obs.append(o); all_mask.append(m); all_act.append(a)
    if len(ret_act) > 22000:
        idx_r = np.random.choice(len(ret_act), size=22000, replace=False)
        for k in idx_r:
            all_obs.append(ret_obs[k]); all_mask.append(ret_mask[k]); all_act.append(ret_act[k])
    else:
        all_obs.extend(ret_obs); all_mask.extend(ret_mask); all_act.extend(ret_act)

    out_path = ROOT / "out" / "bc" / "s5_w3_generalize.npz"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    np.savez_compressed(
        out_path,
        obs=np.asarray(all_obs, dtype=np.float32),
        mask=np.asarray(all_mask, dtype=np.uint8),
        act=np.asarray(all_act, dtype=np.uint8),
        obs_schema=env.obs_schema,
        obs_schema_hash=env.obs_schema_hash,
    )
    print(f"Saved {len(all_act)} samples (w3_rep={w3_rep}) to {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
