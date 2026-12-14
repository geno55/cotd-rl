#!/usr/bin/env python3
"""PPO for cotd on the local GPU, over the Rust VecEnv (training/cotd_env.py).

Refuses to start unless out/truth_gate.json passed on this exact engine binary and obs schema.
Writes runs/<name>/{config.json, metrics.jsonl, episodes.jsonl, ckpt_*.pt, latest.pt}.

Features:
  - Stratified segment pool (`--pool-every 0`, default) covering every screen, door, indoor room,
    boss, and boss-drop evenly across all 5 stages.
  - Adaptive prioritized pool weighting (`--adaptive-pool`): upweights segments with low gain /
    high stall or death rates while preserving a floor on mastered segments.
  - Smooth annealing for `pool_prob`, `ent`, and `lr`.
  - BF16 autocast + GPU-resident GAE + fused Adam.
"""

from __future__ import annotations

import argparse
import copy
import json
import sys
import time
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path.insert(0, str(HERE))
from cotd_env import ACTION_NAMES, DEFAULT_POOL, INFO_FIELDS, EnvConfig, VecEnv  # noqa: E402
from fast_rl_primitives import (compute_gae_gpu, configure_torch_fast, fast_masked_eval,  # noqa: E402
                                fast_masked_sample, forward_kl_masked, make_adam_fast, make_autocast)
from policy import Policy, load_weights_compat  # noqa: E402

I = {k: i for i, k in enumerate(INFO_FIELDS)}


def check_gate(env: VecEnv) -> dict:
    p = ROOT / "out" / "truth_gate.json"
    if not p.exists():
        raise SystemExit("Truth Gate has not been run: python tests/truth_gate.py")
    g = json.loads(p.read_text())
    lock = env.sha_lock()
    for k in ("engine_sha256", "obs_schema_hash", "rom_sha256"):
        if g.get(k) != lock[k]:
            raise SystemExit(f"Truth Gate lock mismatch on {k}: gate {g.get(k)} vs env {lock[k]}; rerun the gate")
    if not g.get("passed"):
        raise SystemExit("Truth Gate did not pass")
    return lock


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--name", default=time.strftime("ppo_%m%d_%H%M"))
    ap.add_argument("--minutes", type=float, default=60.0)
    ap.add_argument("--envs", type=int, default=1024)
    ap.add_argument("--T", type=int, default=128)
    ap.add_argument("--minibatch", type=int, default=16384)
    ap.add_argument("--epochs", type=int, default=3)
    ap.add_argument("--lr", type=float, default=3e-4)
    ap.add_argument("--lr-end", type=float, default=-1.0, help="linear LR end value (<0 = constant)")
    ap.add_argument("--gamma", type=float, default=0.995)
    ap.add_argument("--lam", type=float, default=0.95)
    ap.add_argument("--clip", type=float, default=0.2)
    ap.add_argument("--ent", type=float, default=0.008)
    ap.add_argument("--ent-end", type=float, default=-1.0, help="linear ent coef end (<0 = constant)")
    ap.add_argument("--vf", type=float, default=0.5)
    ap.add_argument("--hidden", type=int, default=512)
    ap.add_argument("--arch", default="resln", choices=["resln", "mlp"])
    ap.add_argument("--pool-prob", type=float, default=0.8)
    ap.add_argument("--pool-prob-end", type=float, default=-1.0, help="linear pool_prob end (<0 = constant)")
    ap.add_argument("--pool-every", type=int, default=0, help="0 = stratified segment pool, >0 = every N actions")
    ap.add_argument("--pool-actions", default="", help="optional path to power-on action log for start-state pool")
    ap.add_argument("--adaptive-pool", action="store_true", help="upweight struggling pool segments")
    ap.add_argument("--sticky", type=float, default=0.05)
    ap.add_argument("--stall", type=int, default=600)
    ap.add_argument("--threads", type=int, default=16)
    ap.add_argument("--resume", default="")
    ap.add_argument("--weights-only", action="store_true", help="load net weights from --resume with fresh opt/step")
    ap.add_argument("--ckpt-minutes", type=float, default=5.0)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--pool-range", type=int, nargs=2, default=None, help="restrict pool starts to [lo, hi)")
    ap.add_argument("--no-reward-norm", action="store_true")
    ap.add_argument("--no-bf16", action="store_true")
    ap.add_argument("--bc", default="", help="npz from scripts/bc_data.py: pretrain the policy on it")
    ap.add_argument("--bc-epochs", type=int, default=30)
    ap.add_argument("--bc-kl", type=float, default=0.0, help="KL(bc || policy) coefficient at the start")
    ap.add_argument("--bc-kl-minutes", type=float, default=60.0, help="linear decay of --bc-kl to 0")
    ap.add_argument("--min-ent", type=float, default=0.05, help="entropy collapse abort threshold")
    ap.add_argument("--group-boost", default="", help="comma-separated group=mult overrides for --adaptive-pool (e.g. s2_r1=5,s2_r4=5)")
    ap.add_argument("--live-s5-prob", type=float, default=0.0, help="fraction of resets from live on-policy power-on Stage-5 ring buffer")
    ap.add_argument("--live-s5-prob-end", type=float, default=-1.0, help="linear end value for --live-s5-prob (<0 = constant)")
    ap.add_argument("--ret-std-init", type=float, default=0.0, help="optional warm-start running return std (>0 avoids resume critic shock)")
    args = ap.parse_args()

    dev = torch.device("cuda")
    assert torch.cuda.is_available(), "CUDA torch required"
    torch.cuda.set_per_process_memory_fraction(0.85)
    use_bf16 = configure_torch_fast(dev) and not args.no_bf16
    torch.manual_seed(args.seed)

    run = ROOT / "runs" / args.name
    run.mkdir(parents=True, exist_ok=True)
    cfg = EnvConfig(stall_steps=args.stall, pool_prob=args.pool_prob, sticky_prob=args.sticky)
    n, T = args.envs, args.T
    seed0 = 1000 * args.seed
    pool_path = Path(args.pool_actions) if args.pool_actions else DEFAULT_POOL
    env = VecEnv(n, cfg, seeds=np.arange(seed0, seed0 + n), pool_actions=pool_path,
                 pool_every=args.pool_every, threads=args.threads)
    lock = check_gate(env)
    if args.pool_range:
        env.set_pool_range(*args.pool_range)
        env.reset(np.arange(seed0, seed0 + n))
    if args.live_s5_prob > 0:
        env.set_live_s5_prob(args.live_s5_prob)
    (run / "config.json").write_text(json.dumps({**vars(args), "env": cfg.__dict__, "lock": lock,
                                                 "pool_len": env.pool_len, "use_bf16": use_bf16}, indent=1))

    net = Policy(env.obs_dim, env.n_actions, args.hidden, arch=args.arch).to(dev)
    opt = make_adam_fast(net.parameters(), lr=args.lr, device=dev)
    global_step, updates = 0, 0
    if args.resume:
        ck = torch.load(args.resume, map_location=dev)
        if args.weights_only:
            load_weights_compat(net, ck["net"])
        else:
            net.load_state_dict(ck["net"])
            opt.load_state_dict(ck["opt"])
            global_step, updates = ck["global_step"], ck["updates"]
            for pg in opt.param_groups:
                pg["lr"] = args.lr
        print(f"loaded {args.resume} (weights_only={args.weights_only}, ckpt_obs={ck.get('obs_dim')}, cur_obs={env.obs_dim}, step={global_step})", flush=True)

    ref = None
    if args.bc and (not args.resume or args.weights_only):
        d = np.load(args.bc)
        if str(d["obs_schema_hash"]) != env.obs_schema_hash:
            raise SystemExit("BC data obs schema differs from this engine; rerun scripts/bc_data.py")
        keep = d["mask"][np.arange(len(d["act"])), d["act"]] > 0
        X = torch.from_numpy(d["obs"][keep]).to(dev)
        M = torch.from_numpy(d["mask"][keep]).to(dev).float()
        Y = torch.from_numpy(d["act"][keep]).long().to(dev)
        bc_lr = 5e-4 if args.resume else 1e-3
        bopt = make_adam_fast(net.parameters(), lr=bc_lr, device=dev)
        for ep in range(args.bc_epochs):
            perm = torch.randperm(len(Y), device=dev)
            tot, acc = 0.0, 0.0
            for s in range(0, len(Y), 4096):
                idx = perm[s:s + 4096]
                with make_autocast(dev, use_bf16):
                    logits, _ = net(X[idx])
                lp, _ = fast_masked_eval(logits, Y[idx], M[idx])
                loss = -lp.mean()
                bopt.zero_grad(set_to_none=True)
                loss.backward()
                bopt.step()
                tot += loss.item() * len(idx)
                acc += (logits.argmax(-1) == Y[idx]).float().sum().item()
            if ep % 5 == 0 or ep == args.bc_epochs - 1:
                print(f"bc epoch {ep}: nll {tot/len(Y):.3f} acc {acc/len(Y):.3f} on {len(Y)} samples", flush=True)
        ref = copy.deepcopy(net).eval()
        for p_ in ref.parameters():
            p_.requires_grad_(False)

    print(f"params {sum(p.numel() for p in net.parameters())/1e6:.2f}M, obs {env.obs_dim}, envs {n}, pool {env.pool_len}, bf16={use_bf16}", flush=True)

    obs_b = torch.zeros((T, n, env.obs_dim), device=dev)
    mask_b = torch.zeros((T, n, env.n_actions), device=dev)
    act_b = torch.zeros((T, n), dtype=torch.long, device=dev)
    logp_b = torch.zeros((T, n), device=dev)
    rew_b = torch.zeros((T, n), device=dev)
    done_b = torch.zeros((T, n), device=dev)
    val_b = torch.zeros((T, n), device=dev)

    obs_np, mask_np = env.observe()
    next_obs = torch.from_numpy(obs_np).to(dev)
    next_mask = torch.from_numpy(mask_np).to(dev).float()
    next_done = torch.zeros(n, device=dev)
    act_counts = np.zeros((n, env.n_actions), np.int64)

    # Adaptive pool stats: EMA of (advancement success) per pool entry + group-balanced weighting
    pool_ema_ok = np.full(max(1, env.pool_len), 0.5, dtype=np.float64)
    pool_prog = env.pool_progress() if env.pool_len > 0 else np.zeros(1, dtype=np.float32)
    # Assign each pool entry a semantic group so tiny critical groups (like s5_boss or boss drops)
    # get equal total training share to big multi-snapshot indoor rooms
    pool_groups: list[str] = []
    for p in pool_prog:
        st = int(p // 200) + 1
        w = p % 200
        if w >= 160:
            pool_groups.append(f"s{st}_drop")
        elif w >= 110:
            pool_groups.append(f"s{st}_boss")
        else:
            sc = int(w // 18)
            rem = w % 18
            if sc in (1, 4) and 4.4 <= rem < 9.0:
                pool_groups.append(f"s{st}_r{sc}")
            else:
                pool_groups.append(f"s{st}_out")
    group_counts: dict[str, int] = {}
    for gname in pool_groups:
        group_counts[gname] = group_counts.get(gname, 0) + 1
    group_inv_size = np.array([1.0 / max(1, group_counts[g]) for g in pool_groups], dtype=np.float64) if pool_groups else np.ones(1)

    # Reward scaling by running std of discounted returns (CleanRL NormalizeReward)
    ret_acc = np.zeros(n, np.float64)
    rs = ({"count": 50000.0, "mean": 0.0, "var": float(args.ret_std_init) ** 2}
          if args.ret_std_init > 0 else {"count": 1e-4, "mean": 0.0, "var": 1.0})

    def scale_rewards(r: np.ndarray, done: np.ndarray) -> np.ndarray:
        nonlocal ret_acc
        ret_acc = ret_acc * args.gamma + r
        bm, bv, bc = ret_acc.mean(), ret_acc.var(), len(ret_acc)
        d = bm - rs["mean"]
        tot = rs["count"] + bc
        m2 = rs["var"] * rs["count"] + bv * bc + d * d * rs["count"] * bc / tot
        rs["mean"], rs["var"], rs["count"] = rs["mean"] + d * bc / tot, m2 / tot, tot
        ret_acc[done] = 0.0
        if args.no_reward_norm:
            return r
        return (r / np.sqrt(rs["var"] + 1e-8)).astype(np.float32)

    fm = open(run / "metrics.jsonl", "a")
    fe = open(run / "episodes.jsonl", "a")
    t_start = time.time()
    last_ckpt = t_start
    deadline = t_start + args.minutes * 60

    def save(tag: str):
        ck = {"net": net.state_dict(), "opt": opt.state_dict(), "global_step": global_step, "updates": updates,
              "args": vars(args), "arch": args.arch, "lock": lock, "obs_dim": env.obs_dim, "n_actions": env.n_actions}
        torch.save(ck, run / f"{tag}.pt")
        torch.save(ck, run / "latest.pt")

    while time.time() < deadline:
        frac = min(1.0, (time.time() - t_start) / max(1.0, args.minutes * 60))
        cur_lr = args.lr if args.lr_end < 0 else args.lr + frac * (args.lr_end - args.lr)
        cur_ent = args.ent if args.ent_end < 0 else args.ent + frac * (args.ent_end - args.ent)
        for pg in opt.param_groups:
            pg["lr"] = cur_lr
        if args.pool_prob_end >= 0:
            cur_pp = args.pool_prob + frac * (args.pool_prob_end - args.pool_prob)
            if abs(cur_pp - cfg.pool_prob) > 0.01:
                cfg.pool_prob = float(cur_pp)
                env.set_config(cfg)
        if args.live_s5_prob > 0 and args.live_s5_prob_end >= 0:
            cur_ls5 = args.live_s5_prob + frac * (args.live_s5_prob_end - args.live_s5_prob)
            env.set_live_s5_prob(float(cur_ls5))

        t0 = time.time()
        t_sim = t_gpu = 0.0
        ep_rows = []
        net.eval()
        for t in range(T):
            tg = time.time()
            obs_b[t] = next_obs
            mask_b[t] = next_mask
            done_b[t] = next_done
            with torch.no_grad(), make_autocast(dev, use_bf16):
                logits, v = net(next_obs)
                a, lp = fast_masked_sample(logits, next_mask)
            act_b[t] = a
            logp_b[t] = lp
            val_b[t] = v.float()
            a_np = a.to(torch.uint8).cpu().numpy()
            ts = time.time()
            t_gpu += ts - tg
            obs_np, rew_np, term, trunc, mask_np, info = env.step(a_np)
            t_sim += time.time() - ts
            act_counts[np.arange(n), a_np] += 1
            done = (term | trunc).astype(bool)
            if done.any():
                for i in np.nonzero(done)[0]:
                    row = dict(zip(INFO_FIELDS, map(float, info[i])))
                    row["actions"] = act_counts[i].tolist()
                    row["update"] = updates
                    ep_rows.append(row)
                    act_counts[i] = 0
                    pidx = int(row["pool_idx"])
                    if 0 <= pidx < len(pool_ema_ok):
                        # Segment "cleared" if won, or (non-final-boss) gained >= 25 progress without game over
                        if row["start_progress"] >= 900.0:
                            ok = 1.0 if row["won"] > 0.5 else 0.0
                        else:
                            ok = 1.0 if (row["won"] > 0.5 or (row["progress"] - row["start_progress"] >= 25.0 and row["game_over"] < 0.5)) else 0.0
                        pool_ema_ok[pidx] = 0.92 * pool_ema_ok[pidx] + 0.08 * ok
            tg = time.time()
            rew_b[t] = torch.from_numpy(scale_rewards(rew_np, done)).to(dev)
            next_obs = torch.from_numpy(obs_np).to(dev)
            next_mask = torch.from_numpy(mask_np).to(dev).float()
            next_done = torch.from_numpy(done.astype(np.float32)).to(dev)
            t_gpu += time.time() - tg
        global_step += n * T

        if args.adaptive_pool and env.pool_len > 0 and updates % 10 == 9:
            # Group-balanced adaptive priority: inversely scaled by group size so 4-state s5_boss
            # and 1-state boss drops get strong focus; floor keeps mastered segments fresh
            prio = np.clip(1.10 - pool_ema_ok, 0.12, 1.10) ** 2.5
            # Extra boost to Stage 5 boss and Stage 2 moving-platform rooms until mastered
            boost_map = {"s5_boss": 4.0, "s2_r1": 2.5, "s2_r4": 2.5}
            if args.group_boost:
                boost_map = {}
                for kv in args.group_boost.split(","):
                    if "=" in kv:
                        k, v = kv.split("=", 1)
                        boost_map[k.strip()] = float(v)
            boost = np.array([boost_map.get(g, 1.0) for g in pool_groups], dtype=np.float64)
            weights = prio * group_inv_size * boost
            env.set_pool_weights(weights)

        tu = time.time()
        net.train()
        with torch.no_grad(), make_autocast(dev, use_bf16):
            _, next_v = net(next_obs)
            next_v = next_v.float()
        adv, ret = compute_gae_gpu(rew_b, done_b, val_b, next_v, next_done, args.gamma, args.lam)
        b_obs = obs_b.reshape(-1, env.obs_dim)
        b_mask = mask_b.reshape(-1, env.n_actions)
        b_act = act_b.reshape(-1)
        b_logp = logp_b.reshape(-1)
        b_adv = adv.reshape(-1)
        b_ret = ret.reshape(-1)
        N = b_obs.shape[0]
        stats = {"pg": 0.0, "vf": 0.0, "ent": 0.0, "kl": 0.0, "clipfrac": 0.0, "bc_kl": 0.0}
        kl_coef = 0.0
        if ref is not None and args.bc_kl > 0:
            kl_coef = args.bc_kl * max(0.0, 1.0 - (time.time() - t_start) / 60.0 / args.bc_kl_minutes)
        nmb = 0
        for _ in range(args.epochs):
            perm = torch.randperm(N, device=dev)
            for s in range(0, N, args.minibatch):
                idx = perm[s:s + args.minibatch]
                with make_autocast(dev, use_bf16):
                    logits, v = net(b_obs[idx])
                lp, ent = fast_masked_eval(logits, b_act[idx], b_mask[idx])
                ratio = (lp - b_logp[idx]).exp()
                ad = b_adv[idx]
                ad = (ad - ad.mean()) / (ad.std() + 1e-8)
                pg = torch.max(-ad * ratio, -ad * ratio.clamp(1 - args.clip, 1 + args.clip)).mean()
                vf = F.mse_loss(v.float(), b_ret[idx])
                loss = pg + args.vf * vf - cur_ent * ent.mean()
                if kl_coef > 0:
                    with torch.no_grad(), make_autocast(dev, use_bf16):
                        rl_, _ = ref(b_obs[idx])
                    bkl = forward_kl_masked(rl_, logits, b_mask[idx]).mean()
                    loss = loss + kl_coef * bkl
                    stats["bc_kl"] += bkl.item()
                opt.zero_grad(set_to_none=True)
                loss.backward()
                nn.utils.clip_grad_norm_(net.parameters(), 0.5)
                opt.step()
                with torch.no_grad():
                    stats["pg"] += pg.item()
                    stats["vf"] += vf.item()
                    stats["ent"] += ent.mean().item()
                    stats["kl"] += ((ratio - 1) - (lp - b_logp[idx])).mean().item()
                    stats["clipfrac"] += ((ratio - 1).abs() > args.clip).float().mean().item()
                nmb += 1
        stats = {k: v / nmb for k, v in stats.items()}
        t_upd = time.time() - tu
        updates += 1

        dt = time.time() - t0
        m = {"update": updates, "step": global_step, "elapsed_min": round((time.time() - t_start) / 60, 2),
             "sps": round(n * T / dt), "sim_wait_pct": round(100 * t_sim / dt, 1),
             "gpu_infer_pct": round(100 * t_gpu / dt, 1), "gpu_upd_pct": round(100 * t_upd / dt, 1),
             "rew_mean": round(float(rew_b.mean()), 5), "pool_prob": round(cfg.pool_prob, 3),
             "ent_coef": round(cur_ent, 5), "ret_std": round(float(np.sqrt(rs["var"])), 4),
             **{k: round(v, 5) for k, v in stats.items()}, "episodes": len(ep_rows)}
        for kind, name in ((0, "power_on"), (1, "pool")):
            rows = [r for r in ep_rows if r["start_kind"] == kind]
            if rows:
                m[f"{name}_n"] = len(rows)
                m[f"{name}_won"] = round(float(np.mean([r["won"] for r in rows])), 4)
                m[f"{name}_gain"] = round(float(np.mean([r["progress"] - r["start_progress"] for r in rows])), 2)
                m[f"{name}_progress"] = round(float(np.mean([r["progress"] for r in rows])), 2)
                m[f"{name}_trunc"] = round(float(np.mean([r["truncated"] for r in rows])), 3)
                m[f"{name}_go"] = round(float(np.mean([r["game_over"] for r in rows])), 3)
        bad = sum(r["paused_steps"] + r["offplay_steps"] for r in ep_rows)
        m["control_violations"] = bad
        m["faults"] = int(sum(r["fault"] for r in ep_rows))
        fm.write(json.dumps(m) + "\n")
        fm.flush()
        for r in ep_rows:
            fe.write(json.dumps(r) + "\n")
        fe.flush()
        if updates % 5 == 1:
            print(json.dumps(m), flush=True)
        if bad > 0:
            save("abort_control")
            raise SystemExit(f"control integrity violated ({bad} steps); aborting")
        if m["elapsed_min"] > 15 and stats["ent"] < args.min_ent:
            save("abort_entropy")
            raise SystemExit(f"entropy collapsed ({stats['ent']:.3f}); aborting")
        if time.time() - last_ckpt > args.ckpt_minutes * 60:
            save(f"ckpt_{updates:06d}")
            last_ckpt = time.time()
    save(f"ckpt_{updates:06d}")
    print("done", global_step, flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
