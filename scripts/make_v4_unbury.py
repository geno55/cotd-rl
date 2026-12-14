#!/usr/bin/env python3
"""Build surgical v4 unburying dataset (out/bc/s2_s5_unbury.npz):
  1. Clean Stage 5 Boss W3 hit windows (bhp<=3, e4==0) from explore7_s1 (NO stall noise!)
  2. Clean Stage 2 Room 1 & Room 2 traversals from explore7_s1
  3. Clean Boss 3 & Boss 4 weapon-drop collection frames from explore7_s1
  4. Retention rollouts from full5_v6_finish across all 5 stages (including W4 Boss 5!)
"""
from __future__ import annotations

import sys
from pathlib import Path
import numpy as np
import torch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "training"))
from cotd_env import DEFAULT_POOL, EnvConfig, VecEnv  # noqa: E402
from fast_rl_primitives import fast_masked_sample  # noqa: E402
from policy import Policy, load_weights_compat  # noqa: E402


def main() -> int:
    env = VecEnv(1, EnvConfig(stall_steps=10**9, pool_prob=0.0, max_noop=0), seeds=[0], threads=1)
    obs, mask = env.reset([0])
    acts = np.fromfile(DEFAULT_POOL, dtype=np.uint8)

    # Replay explore7_s1 once and extract clean windows
    s5_w3_buf = []       # (obs, mask, act, stag, bhp)
    s2_room_samples = [] # (obs, mask, act)
    drop_samples = []    # (obs, mask, act)

    prev_bhp = 16
    prev_stag = 0
    s5_w3_hit_indices = []

    for i, a in enumerate(acts):
        a = int(a)
        r = env.ram(0)
        st, sc, ind, boss, bdead = int(r[0x0A]), int(r[0x38]), int(r[0x6F]), int(r[0x5B]), int(r[0x8F])
        e4 = int(r[0x444])
        bhp = int(np.int8(r[0x8E]))
        stag = int(r[0x3D5])

        # Stage 2 Room 1 & Room 2 clean traversal
        if st == 2 and ind == 1:
            s2_room_samples.append((obs[0].copy(), mask[0].copy(), a))

        # Boss 3 & 4 drop collection (bdead==1, container active)
        if boss and bdead and st in (3, 4) and r[0x394] != 0:
            drop_samples.append((obs[0].copy(), mask[0].copy(), a))

        # Stage 5 Boss W3 phase (e4 == 0 and not yet dead)
        if st == 5 and boss and bdead == 0 and e4 == 0:
            idx = len(s5_w3_buf)
            s5_w3_buf.append((obs[0].copy(), mask[0].copy(), a))
            if stag > prev_stag or bhp < prev_bhp:
                s5_w3_hit_indices.append(idx)
            prev_stag = stag
            prev_bhp = bhp
        elif st == 5 and boss:
            prev_bhp = bhp
            prev_stag = stag

        obs, _, term, _, mask, _ = env.step([a])
        if term[0]:
            break

    # Select ONLY the 18-step windows leading into each W3 stagger/knockdown hit!
    keep_w3 = set()
    for hi in s5_w3_hit_indices:
        for k in range(max(0, hi - 18), min(len(s5_w3_buf), hi + 3)):
            keep_w3.add(k)
    w3_samples = [s5_w3_buf[k] for k in sorted(keep_w3)]
    w3_charge_frac = np.mean([s[2] == 16 for s in w3_samples]) if w3_samples else 0.0
    print(f"Extracted: s5_w3_clean={len(w3_samples)} (charge_frac={w3_charge_frac:.2f}, hits={len(s5_w3_hit_indices)}), "
          f"s2_rooms={len(s2_room_samples)}, boss34_drops={len(drop_samples)}")

    # Collect retention rollouts from full5_v6_finish (warm-started compat into obs-v4!)
    dev = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    ck = torch.load(ROOT / "runs/full5_v6_finish/latest.pt", map_location=dev)
    net = Policy(env.obs_dim, env.n_actions, ck["args"]["hidden"], arch=ck.get("arch", "resln")).to(dev)
    load_weights_compat(net, ck["net"])
    net.eval()

    venv = VecEnv(64, EnvConfig(stall_steps=500, pool_prob=0.80, max_noop=20),
                  seeds=np.arange(50_000, 50_064), pool_actions=DEFAULT_POOL, pool_every=0, threads=8)
    vobs, vmask = venv.observe()
    ret_obs, ret_mask, ret_act = [], [], []
    for t in range(260):
        with torch.no_grad():
            logits, _ = net(torch.from_numpy(vobs).to(dev))
            a, _ = fast_masked_sample(logits, torch.from_numpy(vmask).to(dev).float(), deterministic=True)
        a_np = a.cpu().numpy().astype(np.uint8)
        # Skip Stage 2 indoor and Stage 5 e4==0 from v6 retention (those are the broken regimes we're fixing!)
        for ei in range(64):
            # vobs[ei, 14] is indoor, vobs[ei, 1] is stage 2, vobs[ei, 4] is stage 5, vobs[ei, 15] is boss, vobs[ei, 29] is e4/16
            is_s2_in = (vobs[ei, 1] > 0.5) and (vobs[ei, 14] > 0.5)
            is_s5_w3 = (vobs[ei, 4] > 0.5) and (vobs[ei, 15] > 0.5) and (vobs[ei, 29] < 0.01)
            if not is_s2_in and not is_s5_w3:
                ret_obs.append(vobs[ei].copy())
                ret_mask.append(vmask[ei].copy())
                ret_act.append(int(a_np[ei]))
        vobs, _, _, _, vmask, _ = venv.step(a_np)
    print(f"Retention from full5_v6_finish: {len(ret_act)} samples (excluding broken s2_in & s5_w3)")

    # Assemble balanced dataset: upsample W3 clean windows, Stage 2 rooms, and Boss 3/4 drops
    all_obs, all_mask, all_act = [], [], []
    def add_rep(samples, rep):
        for _ in range(rep):
            for o, m, a in samples:
                all_obs.append(o)
                all_mask.append(m)
                all_act.append(a)

    add_rep(w3_samples, 16)       # ~3,500 clean W3 charging/firing samples
    add_rep(s2_room_samples, 6)   # ~3,500 clean Stage 2 indoor samples
    add_rep(drop_samples, 8)      # ~1,200 Boss 3/4 drop samples
    all_obs.extend(ret_obs)
    all_mask.extend(ret_mask)
    all_act.extend(ret_act)

    out_path = ROOT / "out" / "bc" / "s2_s5_unbury.npz"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    np.savez_compressed(
        out_path,
        obs=np.asarray(all_obs, dtype=np.float32),
        mask=np.asarray(all_mask, dtype=np.uint8),
        act=np.asarray(all_act, dtype=np.uint8),
        obs_schema=env.obs_schema,
        obs_schema_hash=env.obs_schema_hash,
    )
    print(f"Saved {len(all_act)} total samples to {out_path} (obs_dim={env.obs_dim})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
