# Autoresearch Lab Notebook — cotd

Challenge of the Dragon (Sachen, Asia/En), NES 2.0 mapper 147, ROM SHA-256 `2C914F942BAD9BFFEACADF077E92E73784648357CFDB5C83A9F28C375B3A7E35`.

- Environment mode: `decompile` (clean-room Rust port; no ROM code executed in training)
- Outer loop mode: `campaign`; goal: target `full_game_clear_rate > 0.9` on locked seeds, cap 24 training wall-hours
- Compute: local only (RTX 4060 Laptop 8 GB, Ryzen 7 7840HS). No Modal. System Python torch 2.11.0+cu128.
- Oracle: Mesen 2 at `C:\Users\geno5\tools\Mesen2\Mesen.exe` via `Documents\Claude\tools\mesen-harness\mesen_run.py --set CONSOLE=nes`.
- Replay verifier: skipped (user decision).

> Keep this file concise and current. It survives context compaction and multi-step restarts.

## Findings (verified in Mesen 2 unless marked)

### 2026-12-10 Oracle bring-up and timing census
- Mesen 2 runs the ROM. Title -> menu needs Start; the ONE/TWO PLAYER menu needs Start held ~8 frames.
- PRG: 32K bank 1 is mapped from frame 5 on (title, menu, play). Bank 0 holds a reset stub that switches to bank 1 (`$80A7` writes `$9F`=$84 to `$4102`). Game entry: bank 1 `$8110`.
- Main thread: clears RAM, inits, then spins at `$8175` (`LDA $71 / BEQ`); `$71 != 0` soft-resets (JMP `$80BF`).
- All game logic runs in the NMI (`$C8A5` .. RTI `$CA97`), one pass per frame. It ends with a sprite-0 wait (`$C896`) for the status-bar split, so each NMI takes ~26.8k of 29.8k cycles.
- Census (`oracle/timing_census.lua`, 3 x 3000 frames idle/random/play): no lag frames in play, no NMI ever interrupts game logic. Screen loads run 80k-153k cycles with NMI disabled; when `$75` re-enables NMI at `$CA8F` inside vblank, a second NMI fires at once (frame 671 in all runs, plus one later load per run). The port must model this double pass.
- The RetroArch cheat file's addresses ($46 lives, $520 HP) do not match this dump.

## Throughput
- Pure sim SPS:
- End-to-end train SPS (local 4060):
- Timing split (`sim_wait%` / `gpu_upd%` / `python_overhead%`):

## Experiment Log

| Run ID | Hypothesis | Changes | Wall h | Val clear rate (det / stoch) | Behavior audit | Decision |
|---|---|---|---:|---|---|---|
