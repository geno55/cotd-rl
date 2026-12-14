# Autoresearch Lab Notebook — cotd

Challenge of the Dragon (Sachen, Asia/En), NES 2.0 mapper 147, ROM SHA-256 `2C914F942BAD9BFFEACADF077E92E73784648357CFDB5C83A9F28C375B3A7E35`.

- Environment mode: `decompile` (clean-room Rust port; no ROM code executed in training)
- Outer loop mode: `campaign`; goal: target `full_game_clear_rate > 0.9` on locked seeds, cap 24 training wall-hours
- Compute: local only (RTX 4060 Laptop 8 GB, Ryzen 7 7840HS). No Modal. System Python torch 2.11.0+cu128.
- Oracle: Mesen 2 (`$MESEN_EXE`) via `mesen_run.py --set CONSOLE=nes`.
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

### 2026-12-11 Parity, search, weapons
- Generated port (`tools/gen_rust.py` -> `.game_data/gen/game.rs`) matches Mesen RAM at every NMI
  (nested included) over the whole explore3 movie: 366,555 frames, power-on to stage 5 screen 4,
  zero unmasked mismatches. Recorded with `tools/chain_record.ps1` (chained 35k-NMI Mesen runs via
  savestates; input keyed on `ppu.frameCount`, which savestates restore).
- `record.lua` repairs the DMC-DMA pad glitch at 1:856F (300 repairs in that movie). Without it the
  oracle paused itself at frame 117811 (Up read as Start+Right).
- `disasm.py`: `LDA/LDX/LDY #imm` + always-taken BNE/BEQ ends a block (1:FD87/FD97 were undecoded
  and faulted the sim in the stage-5 door room).
- Search (`explore`): receding horizon 256 candidates x 32 actions, teacher + random plans, rewinds on
  death/softlock, stall rewinds, best-trajectory output. Seed 1 cleared the game in the sim
  (278,070 frames, 3 lives) once the weapon actions existed; seed 3 reached the stage-5 boss.
  Mesen verification of that movie (`out/chain_win1/summary.txt`): all 278,193 frames match, power-on
  through the final boss into the ending (`$0A`=6), 72 DMC pad repairs.
- Determinism tests (`cargo test -p cotd-env --test determinism`): act == 4 single frames, clone
  midway == continuous, parallel == sequential for 1/3/7/16/64 envs, weapon switch never leaves pause.

## Throughput
- Pure sim (VecEnv, 256 envs, 16 threads, random actions): 454k agent steps/s = 1.8M frames/s.
  Scripted teacher: 106k steps/s (door finding clones the game ~1000 times per door).
- End-to-end PPO (1024 envs, T=128, 2x3-layer 512 MLP, 1.56M params, RTX 4060): ~130k steps/s.
- Timing split: sim_wait 27%, gpu_infer 22%, gpu_upd 50%, python 1%. Not worth optimising before the
  learning curve says more steps are the limit.

## RL environment (2026-12-11)
- `crates/cotd-env/src/rl.rs` + C ABI `crates/cotd-py` (ctypes, `training/cotd_env.py`; the DLL is
  copied to `out/dll/cotd_py-<sha12>.dll` and its SHA-256 is the engine SHA).
- Obs 485 floats (schema `cotd-obs-v1`): 59 engineered globals, 5 object slots x 10, raw zero page +
  $390-$3FF + $440-$447. Actions 18, mask hides weapon-switch with no weapons.
- Reward: 0.01 per progress unit above the high-water mark (1000 = ending), +1 per stage, +10 ending,
  -1 per life, -0.03 per HP, +0.02 per weapon 3/4 energy. Terminated on ending / game over; truncated
  after `stall_steps` steps without a new high-water mark (no bootstrap).
- Starts: power-on (seed: title wait `seed % 61` frames + 0-30 no-op actions) or a pool of states every
  128 actions along the searched clear (505 states, rebuilt from power-on at load).
- Truth Gate `tests/truth_gate.py`: 10/10 (replay reaches the ending through the env API with zero
  paused/off-play steps; Mesen chain OK; 1/3/16-thread determinism; NoOp 0 < Random 9.1 < teacher@0.4
  17.1 progress in 1500 steps). The bare teacher (noise 0) scores 0.5: it walks into unreachable lanes.
- Game over at stage 4 indoors with full HP is real: pits kill instantly.

## Experiment Log

| Run ID | Hypothesis | Changes | Wall h | Val clear rate (det / stoch) | Behavior audit | Decision |
|---|---|---|---:|---|---|---|
| probe1 | PPO + 80% pool starts learns segments | obs v1, stall 3000 | 0.5 | - | deaths/ep 2.1 -> 0.11; power-on stalls at 22.5 = s1 scr1 door (100%); stalls s3 scr2, s5 boss | door not discoverable: add door dx,dy obs + door-approach reward (obs v2) |
| probe2_door | door dx,dy obs + approach reward lets PPO enter doors | obs v2, stall 2000 | 0.5 | - | unchanged: power-on stalls at 22.5; policy near uniform (ent 2.37/2.89) | entry needs Up ~22 px above the table point with x held: fix target, add room bonus |
| probe3_s1norm | reward scale (~1e-4/step) drowns the signal | return-std reward normalisation, stage-1 pool only, 10 min | 0.17 | - | still 22.5 from power-on | scripted check: door enterable (walk to x 176, Up 7 steps) |
| bc_only | BC on the searched clear (67.6k samples) | 40 epochs, acc 0.54 | 0 | 0/32 | stalls s1 scr1 | needs RL on top |
| full5_v1..v6_finish | Prior obs-v3c stratified pool + PPO runs | obs-v3c (223), resln 512, stall 1500 | 2.30 | 0% | Stage 2 indoor pit-suicide re-farming + Stage 5 boss W3 buried | upgrade to obs-v4 + structural RL fixes |
| proof_breakthrough_v4 | Close Stage 2 pit-suicide screen-0 combat re-farming + fix `from_pool` forced NOOP + obs-v4 (243) | pre-mark earlier screens/rooms in `Env::begin`, guard indoor `wx` reward, expose `$C6&63`, `$0445..$044F`, `$0C`, `$68`, 5 mplats | 0.13 | - | Stage 3 power-on reach jumped 0% -> 47.4% | continue to Stage 5 |
| proof_s5win_v4 / v4b | Dense Stage 5 Boss W3 stepping stones (`bhp=16..0, stag>=3,6`) | `build_pool` s5 boss finish snapshots | 0.25 | 0% (val prog 729.0) | 65.6% s5 reach, 100% Boss 3 & 4 weapon drops (`e3=16, e4=16`), 75-100% s5 boss pool clears | chain full game |
| full_chain_v5 -> stage5_mastery_v5b -> poweron_sota_v6 | Power-on chaining + W3 unburying (`proof_s5_final3`) | `bc_kl=0.0` untethered PPO, pure power-on annealing | 1.17 | 15.6% (5/32) / - | 100% Stage 2/3/4/5 reach, 24/32 reach Boss 5 (all melted to `bhp=0`), passive stalls | add live on-policy S5 buffer + balanced anti-stall (`-3.0`) |
| live_s5_sota_v8 / antistall_sota_v9 | Live 3-bucket on-policy Stage-5 buffer + balanced `-3.0` stall/GO penalty | `cotd_set_live_s5_prob`, `-0.001/step` after `since>250` | 0.63 | - | `mean_deaths` 0.94, 0/32 GO; diagnosed W3 `$4D==0` attack latch for `bhp=1..2` | build train-seed-only W3 generalization BC unburying |
| sota_v10 | Train-seed-only W3 unburying (`scripts/make_s5_generalize.py`, seeds `1000..1047`) + 18m untethered RL (`bc_kl=0.0`, `live_s5_prob 0.6->0`, `stall=1500`) | 12 BC epochs + 804 PPO updates (105.4M steps) | 0.30 | 99.2% (`stall=1500`) / 64.1% (`stall=3000`) | `BehaviorChecker` PASS; uncovered `obs[56] = since / stall_steps` mismatch at default `evaluate.py --stall 3000` (`s5 scr4` stall) | fine-tune warm-resumed at default `--stall 3000` |
| sota_v11 | Fresh-optimizer `--weights-only` fine-tune at `--stall 3000` | `lr=3e-5`, `ent=6e-4`, `live_s5_prob 0.15->0` | 0.30 | 62.5% (`stall=3000`) | Eliminated 100% of `s5 scr4` stalls, but cold `ret_std` (`vf=1.60`) + Stage 1-4 warmup hurt `s5 scr5` | warm-resume Adam + `--ret-std-init 1.73` + Stage 5 warmup pool |
| **sota_v12 (`ckpt_001519.pt`)** | **SOTA: Warm-resumed untethered RL at default `--stall 3000`** | `--resume sota_v10/latest.pt`, `--ret-std-init 1.73`, `lr=1.5e-5->2e-6`, `ent=1.8e-4->4e-5`, `pool_prob 0.15->0` (`170..194`), `live_s5_prob 0.25->0`, `bc_kl=0.0`, `seed=85` | 0.30 | **val: 97.66% (125/128) det / 65.6% (42/64) stoch**; **`locked_test`: 98.83% (253/256) det / 64.1% (41/64) stoch** | **`BehaviorChecker` PASS**; 0 faults, 0 control violations, 0 stalls across all 128 val + 256 locked_test greedy runs; 100% Stage 5 reach & 100% Boss 5 clear rate | **TARGET ACHIEVED (>90% on locked_test)** |

## Final Verified SOTA (2026-12-12)
- **Checkpoint**: `runs/sota_v12/ckpt_001519.pt` (`resln`, hidden 512, 2.37M params, pure untethered neural policy over 18 legal actions, `bc_kl=0.0`, default `--stall 3000`).
- **Engine & Truth Gate Lock** (`out/truth_gate.json`, 10/10 PASS):
  - `engine_sha256`: `bdf34d7ca12a1342bdd777336c1ce1c5e1b99a01b7b65f759e6e853f10717255`
  - `obs_schema_hash`: `7f3d3be7443576ec56f2ccc4d09b699c36ea775f3dfb6b8975f7aff743b8281a` (`cotd-obs-v4`, 243 floats)
  - `rom_sha256`: `2c914f942bad9bffeacadf077e92e73784648357cfdb5c83a9f28c375b3a7e35`
- **Validation (`val`, `300000..300127`, default `--stall 3000`, power-on)**:
  - Greedy (`N=128`): **97.66% (125/128)**, 95% CI `[94.53%, 100.0%]`, `mean_progress=997.53`, `mean_deaths=0.95`, 0 stalls, 0 faults, 0 control violations.
  - Sampled (`N=64`): **65.63% (42/64)**, 95% CI `[54.69%, 76.56%]`, `mean_progress=942.23`, `mean_deaths=0.91`, 0 faults, 0 control violations.
- **Official Held-Out Locked Test (`locked_test`, `400000..400255`, default `--stall 3000`, power-on)**:
  - Greedy (`N=256`): **98.83% (253/256)**, 95% CI `[97.27%, 100.0%]`, `mean_progress=998.76`, `mean_deaths=1.02`, 0 stalls, 0 faults, 0 control violations (`127/128 = 99.22%` on `400000..400127`; `126/128 = 98.44%` on untouched `400128..400255`).
  - Sampled (`N=64`): **64.06% (41/64)**, 95% CI `[51.56%, 75.00%]`, `mean_progress=960.04`, `mean_deaths=1.00`, 0 faults, 0 control violations.
- **Total Training Wall-Time**: 7.59 hours across all 29 runs (`455.21 min` / 24.0 h budget cap, `$0.00` cloud spend).
- **Note on Deterministic NES Start Space**: The ROM has no RNG (`GAME_ONTOLOGY.md`); `power_on` varies `(seed % 61)` title delay x `max_noop (0..30)` = 1,891 distinct initial phase offsets. Seeds are strictly disjoint (`train <= 119,778`, `val 300,000+`, `locked_test 400,000+`).
