#!/usr/bin/env python3
"""Evaluate a checkpoint from power-on on a seed class (val or locked_test); one episode per seed.

Clear rate with a 95% bootstrap CI, stage reach, deaths, and where failed runs ended. Writes
runs/<run>/eval_<class>_<ckpt>.json (+ episodes) for scripts/behavior_runner.py.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

import numpy as np
import torch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "training"))
from cotd_env import INFO_FIELDS, SEEDS, EnvConfig, VecEnv  # noqa: E402
from fast_rl_primitives import fast_masked_sample  # noqa: E402
from policy import load_policy  # noqa: E402


def where(p: float) -> str:
    if p >= 1000:
        return "ending"
    st = int(p // 200) + 1
    w = p % 200
    return f"s{st} boss" if w >= 110 else f"s{st} screen {int(w // 18)}"


def bootstrap(x: np.ndarray, n: int = 10000, seed: int = 0) -> tuple[float, float]:
    rng = np.random.default_rng(seed)
    m = rng.choice(x, (n, len(x))).mean(1)
    return float(np.percentile(m, 2.5)), float(np.percentile(m, 97.5))


def evaluate(ckpt: Path, cls: str, count: int, greedy: bool, threads: int, stall: int, scripted: str = "") -> dict:
    seeds = SEEDS[cls] + np.arange(count)
    env = VecEnv(count, EnvConfig(stall_steps=stall, pool_prob=0.0, sticky_prob=0.0), seeds=seeds, threads=threads)
    dev = torch.device("cuda")
    net = None
    if not scripted:
        ck = torch.load(ckpt, map_location=dev)
        lock = env.sha_lock()
        if ck["lock"]["obs_schema_hash"] != lock["obs_schema_hash"]:
            raise SystemExit("checkpoint obs schema differs from this engine")
        net = load_policy(ck, dev).eval()
    torch.manual_seed(12345)
    rng = np.random.default_rng(12345)
    finished = np.zeros(count, bool)
    out = [None] * count
    acts = np.zeros((count, env.n_actions), np.int64)
    obs, mask = env.observe()
    t0 = time.time()
    steps = 0
    while not finished.all():
        if scripted == "random":
            m = mask.astype(bool)
            a = np.array([rng.choice(np.nonzero(m[i])[0]) for i in range(count)], np.uint8)
        elif scripted == "noop":
            a = np.zeros(count, np.uint8)
        elif scripted == "teacher":
            a = env.teacher(0.4)
        else:
            with torch.no_grad():
                logits, _ = net(torch.from_numpy(obs).to(dev))
                a, _ = fast_masked_sample(logits, torch.from_numpy(mask).to(dev).float(), deterministic=greedy)
            a = a.to(torch.uint8).cpu().numpy()
        acts[np.arange(count), a] += ~finished
        obs, rew, term, trunc, mask, info = env.step(a)
        steps += 1
        for i in np.nonzero((term | trunc).astype(bool) & ~finished)[0]:
            r = dict(zip(INFO_FIELDS, map(float, info[i])))
            r["seed"] = int(seeds[i])
            r["actions"] = acts[i].tolist()
            out[i] = r
            finished[i] = True
        if steps % 5000 == 0:
            print(f"  {steps} steps, {finished.sum()}/{count} done, {time.time()-t0:.0f}s", flush=True)
    won = np.array([r["won"] for r in out])
    lo, hi = bootstrap(won)
    prog = np.array([r["progress"] for r in out])
    reach = {f"stage {s}": float(np.mean(prog >= (s - 1) * 200)) for s in range(2, 6)}
    reach["ending"] = float(won.mean())
    ends: dict[str, int] = {}
    for r in out:
        if not r["won"]:
            k = where(r["progress"]) + (" (game over)" if r["game_over"] else " (stall)" if r["truncated"] else "")
            ends[k] = ends.get(k, 0) + 1
    res = {"ckpt": str(ckpt), "class": cls, "seeds": [int(seeds[0]), int(seeds[-1])], "count": count,
           "policy": scripted or ("greedy" if greedy else "sampled"), "clear_rate": float(won.mean()),
           "ci95": [lo, hi], "mean_progress": float(prog.mean()), "reach": reach,
           "mean_deaths": float(np.mean([r["deaths"] for r in out])),
           "failed_runs_ended_at": dict(sorted(ends.items(), key=lambda kv: -kv[1])),
           "faults": int(sum(r["fault"] for r in out)),
           "control_violations": int(sum(r["paused_steps"] + r["offplay_steps"] for r in out)),
           "seconds": round(time.time() - t0, 1), "lock": env.sha_lock(), "episodes": out}
    return res


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("ckpt", nargs="?", default="")
    ap.add_argument("--cls", default="val", choices=["val", "locked_test"])
    ap.add_argument("--count", type=int, default=64)
    ap.add_argument("--greedy", action="store_true")
    ap.add_argument("--scripted", default="", choices=["", "random", "noop", "teacher"])
    ap.add_argument("--threads", type=int, default=8)
    ap.add_argument("--stall", type=int, default=3000)
    args = ap.parse_args()
    ck = Path(args.ckpt) if args.ckpt else None
    res = evaluate(ck, args.cls, args.count, args.greedy, args.threads, args.stall, args.scripted)
    dst_dir = ck.parent if ck else ROOT / "runs" / "anchors"
    dst_dir.mkdir(parents=True, exist_ok=True)
    tag = ck.stem if ck else args.scripted
    dst = dst_dir / f"eval_{args.cls}_{tag}_{res['policy']}.json"
    dst.write_text(json.dumps(res, indent=1))
    show = {k: v for k, v in res.items() if k not in ("episodes", "lock")}
    print(json.dumps(show, indent=1))
    print("written", dst)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
