#!/usr/bin/env python3
"""Behavior Runner for cotd: four tables from a training run's episodes (and its evals).

  1. Execution health: faults, control violations (paused / off-play steps), truncation, game over.
  2. Drains: deaths and HP lost per episode, and where episodes ended (stage / screen / boss).
  3. Milestones vs ceiling (stage reach, ending) + action census (share per action).
  4. Scorecard per start kind (power-on vs pool) and per start stage.

Usage: python scripts/behavior_runner.py runs/<name> [--last-updates N]
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "training"))
from cotd_env import ACTION_NAMES  # noqa: E402


def where(p: float) -> str:
    if p >= 1000:
        return "ending"
    st = int(p // 200) + 1
    w = p % 200
    return f"s{st} boss" if w >= 110 else f"s{st} scr{int(w // 18)}"


def table(title: str, rows: list[tuple]) -> None:
    print(f"\n## {title}")
    w = max(len(str(r[0])) for r in rows) if rows else 10
    for r in rows:
        print(f"  {str(r[0]):<{w}}  " + "  ".join(str(x) for x in r[1:]))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("--last-updates", type=int, default=50)
    args = ap.parse_args()
    run = Path(args.run)
    eps = [json.loads(l) for l in open(run / "episodes.jsonl")]
    if not eps:
        print("no episodes yet")
        return 0
    last_u = max(e["update"] for e in eps)
    eps = [e for e in eps if e["update"] > last_u - args.last_updates]
    n = len(eps)
    print(f"# Behavior Runner: {run.name}, {n} episodes from updates {last_u - args.last_updates + 1}..{last_u}")

    f = lambda k: np.array([e[k] for e in eps])
    table("1. Execution health", [
        ("episodes", n),
        ("sim faults (action_ok = 100% - this)", int(f("fault").sum())),
        ("agent steps ending paused (must be 0)", int(f("paused_steps").sum())),
        ("agent steps off gameplay (must be 0)", int(f("offplay_steps").sum())),
        ("truncated (stall)", f"{100 * f('truncated').mean():.1f}%"),
        ("game over", f"{100 * f('game_over').mean():.1f}%"),
        ("won", f"{100 * f('won').mean():.1f}%"),
        ("mean steps / frames", f"{f('steps').mean():.0f} / {f('frames').mean():.0f}"),
    ])

    ends = Counter(where(e["progress"]) + (" GO" if e["game_over"] else " stall" if e["truncated"] else "")
                   for e in eps if not e["won"])
    table("2. Drains: where non-winning episodes ended (top 15) + deaths/HP", [
        ("deaths per episode", f"{f('deaths').mean():.2f}"),
        ("HP lost per episode", f"{f('hp_lost').mean():.1f}"),
        ("deaths per 1000 steps", f"{1000 * f('deaths').sum() / max(1, f('steps').sum()):.2f}"),
    ] + [(k, v, f"{100 * v / n:.1f}%") for k, v in ends.most_common(15)])

    acts = np.array([e["actions"] for e in eps]).sum(0)
    share = acts / max(1, acts.sum())
    rows = []
    po = [e for e in eps if e["start_kind"] == 0]
    for s in range(2, 6):
        rows.append((f"power-on reach stage {s}", f"{100 * np.mean([e['progress'] >= (s - 1) * 200 for e in po]):.1f}%"
                     if po else "-"))
    rows.append(("power-on ending", f"{100 * np.mean([e['won'] for e in po]):.1f}%" if po else "-"))
    rows += [(f"action {i:2d} {ACTION_NAMES[i]}", f"{100 * share[i]:.1f}%") for i in range(len(share))]
    dead = [ACTION_NAMES[i] for i in range(len(share)) if share[i] < 0.002]
    rows.append(("actions under 0.2% (buried)", ", ".join(dead) or "none"))
    table("3. Milestones vs ceiling (1000 = ending) + action census", rows)

    by = defaultdict(list)
    for e in eps:
        key = "power-on" if e["start_kind"] == 0 else f"pool from {where(e['start_progress'])[:2]}"
        by[key].append(e)
    rows = []
    for k in sorted(by):
        v = by[k]
        rows.append((k, f"n={len(v)}", f"gain={np.mean([e['progress'] - e['start_progress'] for e in v]):.1f}",
                     f"won={100 * np.mean([e['won'] for e in v]):.0f}%",
                     f"GO={100 * np.mean([e['game_over'] for e in v]):.0f}%",
                     f"stall={100 * np.mean([e['truncated'] for e in v]):.0f}%",
                     f"deaths={np.mean([e['deaths'] for e in v]):.2f}"))
    table("4. Scorecard by start", rows)

    for ev in sorted(run.glob("eval_*.json")):
        r = json.loads(ev.read_text())
        print(f"\n## eval {ev.name}: clear {100 * r['clear_rate']:.1f}% CI95 "
              f"[{100 * r['ci95'][0]:.1f}, {100 * r['ci95'][1]:.1f}] on {r['count']} {r['class']} seeds; "
              f"reach {r['reach']}; ended at {r['failed_runs_ended_at']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
