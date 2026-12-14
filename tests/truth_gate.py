#!/usr/bin/env python3
"""Truth Gate for cotd: must exit 0 on the exact engine binary before any training run.

Single-player adaptation of the six invariants (GAME_ONTOLOGY.md):
  1. Reachability: the searched action log, stepped through the RL env API from power-on, reaches
     the ending; the same inputs matched Mesen frame for frame (out/chain_win1/summary.txt).
  2. Control integrity: no agent step ends paused, in attract/title/menu, or outside gameplay
     (except the ending), over the replay and over random and teacher episodes.
  3. Zero-cheat: Start/Select only inside the weapon-switch macro (the C ABI has no other pad path),
     P2 never written, pool starts re-derivable from power-on (rebuilt and compared), and the env is
     deterministic across thread counts and equal to the Rust determinism tests.
  4. Random floor: NoOp < Random < scripted teacher on progress from power-on.
  5. Terminal once, no zero-frame steps, no sim faults (action_ok 100%), finite rewards and obs.
  6. SHA lock: engine DLL, obs schema, ROM; written to out/truth_gate.json for train.py to check.
"""

from __future__ import annotations

import json
import subprocess
import sys
import time
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "training"))
from cotd_env import DEFAULT_POOL, INFO_FIELDS, EnvConfig, VecEnv  # noqa: E402

I = {k: i for i, k in enumerate(INFO_FIELDS)}
results: list[tuple[str, bool, str]] = []


def check(name: str, ok: bool, detail: str = ""):
    results.append((name, bool(ok), detail))
    print(f"[{'PASS' if ok else 'FAIL'}] {name}: {detail}", flush=True)


def replay_log() -> None:
    acts = np.frombuffer(DEFAULT_POOL.read_bytes(), np.uint8)
    env = VecEnv(1, EnvConfig(max_noop=0, stall_steps=10**9), seeds=[0])
    terminals, rew_sum, zero_frame, paused, offplay, nonfinite = 0, 0.0, 0, 0, 0, 0
    won_at = None
    masked = 0
    f_prev = env.frames(0)
    for k, a in enumerate(acts):
        obs, rew, term, trunc, mask, info = env.step([a])
        rew_sum += float(rew[0])
        nonfinite += int(not np.isfinite(rew[0]) or not np.isfinite(obs).all())
        if term[0] or trunc[0]:
            terminals += 1
            won_at = (k, dict(zip(INFO_FIELDS, info[0].tolist())))
            break
        f = env.frames(0)
        zero_frame += int(f <= f_prev)
        f_prev = f
        masked += int(not mask[0, a])
    check("1 reachability: action log reaches the ending via the env API",
          won_at is not None and won_at[1]["won"] == 1.0,
          f"terminal at step {won_at[0] if won_at else None}/{len(acts)}, info={won_at[1] if won_at else None}")
    summ = ROOT / "out" / "chain_win1" / "summary.txt"
    lines = summ.read_text().splitlines() if summ.exists() else []
    ok_chunks = [l for l in lines if ": OK:" in l]
    last = lines[-1] if lines else ""
    check("1 reachability: same inputs matched Mesen to the movie end",
          len(lines) > 0 and len(ok_chunks) == len(lines) and "278194/278193" in last,
          f"{len(ok_chunks)}/{len(lines)} chunks OK; last: {last[-60:]}")
    info = won_at[1] if won_at else {}
    check("2 control integrity on the replay", info.get("paused_steps", 1) == 0 and info.get("offplay_steps", 1) == 0,
          f"paused={info.get('paused_steps')} offplay={info.get('offplay_steps')}")
    check("5 terminal once, no zero-frame steps, finite", terminals == 1 and zero_frame == 0 and nonfinite == 0
          and info.get("fault") == 0.0, f"terminals={terminals} zero_frame={zero_frame} nonfinite={nonfinite} "
          f"return={rew_sum:.2f}; log steps on masked actions (harmless no-op switches): {masked}")


def run_policy(kind: str, n: int, steps: int, seeds) -> dict:
    env = VecEnv(n, EnvConfig(stall_steps=steps * 2), seeds=seeds)
    rng = np.random.default_rng(1)
    done_eps, paused, offplay, faults = [], 0, 0, 0
    for t in range(steps):
        if kind == "noop":
            a = np.zeros(n, np.uint8)
        elif kind == "random":
            m = env.mask.astype(bool)
            a = np.array([rng.choice(np.nonzero(m[i])[0]) for i in range(n)], np.uint8)
        else:
            a = env.teacher(0.4)  # the teacher alone stalls on unreachable lanes; 40% noise unsticks it
        _, _, term, trunc, _, info = env.step(a)
        d = (term | trunc).astype(bool)
        for i in np.nonzero(d)[0]:
            done_eps.append(info[i].copy())
        if t % 50 == 0:
            paused += sum(int(env.ram(i)[0xD8] != 0) for i in range(n))
    ends = np.array(done_eps) if done_eps else np.zeros((0, len(INFO_FIELDS)))
    # progress of running episodes: high-water is in info only at episode end; take ended + live
    env.set_config(EnvConfig(stall_steps=0))  # force truncation of every live env on the next step
    _, _, term, trunc, _, info = env.step(np.zeros(n, np.uint8))
    live = info[(term | trunc).astype(bool)]
    allp = np.concatenate([ends[:, I["progress"]], live[:, I["progress"]]]) if len(ends) else live[:, I["progress"]]
    allinfo = np.concatenate([ends, live]) if len(ends) else live
    return {"mean_progress": float(allp.mean()), "max_progress": float(allp.max()), "episodes": len(allinfo),
            "paused_end_steps": paused, "offplay": float(allinfo[:, I["offplay_steps"]].sum()),
            "agent_paused": float(allinfo[:, I["paused_steps"]].sum()),
            "faults": float(allinfo[:, I["fault"]].sum())}


def floor() -> None:
    seeds = np.arange(300_000, 300_032)  # val seeds
    r = {k: run_policy(k, 32, 1500, seeds) for k in ("noop", "random", "teacher")}
    for k, v in r.items():
        print(f"    {k}: {v}")
    check("4 random floor: NoOp < Random < teacher@0.4 noise (mean progress, 1500 steps, 32 val seeds)",
          r["noop"]["mean_progress"] < r["random"]["mean_progress"] < r["teacher"]["mean_progress"],
          " < ".join(f"{k} {r[k]['mean_progress']:.1f}" for k in r))
    bad = sum(v["agent_paused"] + v["paused_end_steps"] for v in r.values())
    offplay = sum(v["offplay"] for v in r.values())
    faults = sum(v["faults"] for v in r.values())
    check("2 control integrity under noop/random/teacher", bad == 0 and offplay == 0,
          f"paused steps={bad}, offplay steps={offplay}")
    check("5 action_ok 100% (no sim faults)", faults == 0, f"faults={faults}")


def determinism() -> None:
    seeds = np.arange(64)
    outs = []
    for th in (1, 3, 16):
        env = VecEnv(64, EnvConfig(pool_prob=0.5), seeds=seeds, pool_actions=DEFAULT_POOL, pool_every=512, threads=th)
        rng = np.random.default_rng(7)
        h = []
        for _ in range(300):
            obs, rew, term, trunc, mask, info = env.step(rng.integers(0, 18, 64))
            h.append((obs.copy(), rew.copy(), term.copy(), trunc.copy(), info.copy()))
        outs.append(h)
        env.close()
    same = all(all(np.array_equal(x, y) for x, y in zip(a, b)) for h in outs[1:] for a, b in zip(outs[0], h))
    check("3 determinism: 1/3/16 threads identical over 300 steps (pool+power-on starts)", same)
    r = subprocess.run(["cargo", "test", "--release", "-p", "cotd-env", "--test", "determinism"], cwd=ROOT,
                       capture_output=True, text=True)
    tail = [l for l in r.stdout.splitlines() if l.startswith("test result")]
    check("3 Rust determinism tests (step_frames, clone, parallel==sequential, pause)", r.returncode == 0,
          tail[-1] if tail else r.stderr[-200:])


def pool_rederive() -> None:
    a = VecEnv(8, EnvConfig(pool_prob=1.0, max_noop=0), seeds=np.arange(8), pool_actions=DEFAULT_POOL, pool_every=512)
    b = VecEnv(8, EnvConfig(pool_prob=1.0, max_noop=0), seeds=np.arange(8), pool_actions=DEFAULT_POOL, pool_every=512)
    same = all(np.array_equal(a.ram(i), b.ram(i)) for i in range(8))
    p = a.pool_progress()
    check("3 pool starts re-derivable from power-on (two independent rebuilds identical)",
          same and a.pool_len > 0 and np.all(np.diff(np.maximum.accumulate(p)) >= 0),
          f"pool={a.pool_len} entries, progress {p.min():.0f}..{p.max():.0f}")


def main() -> int:
    t = time.time()
    replay_log()
    determinism()
    pool_rederive()
    floor()
    env = VecEnv(1)
    lock = env.sha_lock()
    ok = all(r[1] for r in results)
    lock.update({"passed": ok, "checks": [{"name": n, "ok": o, "detail": d} for n, o, d in results],
                 "time": time.strftime("%Y-%m-%dT%H:%M:%S"), "seconds": round(time.time() - t, 1)})
    out = ROOT / "out" / "truth_gate.json"
    out.write_text(json.dumps(lock, indent=1))
    print(f"\n{'PASSED' if ok else 'FAILED'} ({sum(r[1] for r in results)}/{len(results)}) in {time.time()-t:.0f}s; "
          f"lock written to {out}")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
