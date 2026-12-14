# Challenge of the Dragon (NES) — Autonomous RL Full-Game Agent

A clean-room Rust NES simulator + PyTorch PPO reinforcement learning agent that beats **Challenge of the Dragon** (Sachen, Asia/En, NES 2.0 mapper 147) from power-on through all 5 stages, 10 indoor rooms, and 5 bosses to the ending cutscene.

## Verified Results (`sota_v12 / ckpt_001519.pt`)

Evaluated strictly from power-on (`scripts/evaluate.py`, default `--stall 3000`, `pool_prob=0.0`, pure 2.37M-param `resln` neural policy over 18 legal controller actions, `bc_kl=0.0`):

| Split | Policy | Seeds | Clear Rate | 95% Bootstrap CI | Mean Progress | Stage 5 Reach | Boss 5 Clear | Stalls | Faults / Violations | Report |
|---|---|---|---:|---|---:|---:|---:|---:|---:|---|
| **`locked_test`** | **Greedy** | `400000..400255` (`N=256`) | **98.83% (253/256)** | `[97.27%, 100.0%]` | **998.76 / 1000** | 100.0% | 100.0% (253/253) | **0** | **0 / 0** | `results/eval_locked_test_ckpt_001519_greedy.json` |
| `locked_test` | Sampled | `400000..400063` (`N=64`) | 64.06% (41/64) | `[51.56%, 75.00%]` | 960.04 / 1000 | 98.4% | 85.4% | 20 | 0 / 0 | `results/eval_locked_test_ckpt_001519_sampled.json` |
| `val` | Greedy | `300000..300127` (`N=128`) | **97.66% (125/128)** | `[94.53%, 100.0%]` | **997.53 / 1000** | 100.0% | 100.0% (125/125) | **0** | **0 / 0** | `results/eval_val_ckpt_001519_greedy.json` |
| `val` | Sampled | `300000..300063` (`N=64`) | 65.63% (42/64) | `[54.69%, 76.56%]` | 942.23 / 1000 | 96.9% | 95.5% | 17 | 0 / 0 | `results/eval_val_ckpt_001519_sampled.json` |

- **Truth Gate**: 10/10 PASS (`results/truth_gate.json`) — Mesen 2 bit-exact RAM parity verified across 366,555 frames (Stages 1–5) and a 278,193-frame full-game clear, plus Mesen 2 verification of `sota_v12` seed `400132` (`79,940` frames, 0 deaths, ending reached at frame `79,504`).
- **Compute**: Trained locally on a single RTX 4060 Laptop (8 GB) + Ryzen 7 7840HS (~7.59 total training wall-hours across all experiments, $0 cloud spend, ~105k–130k env steps/s end-to-end PPO).
- **Determinism note**: Per `GAME_ONTOLOGY.md`, the NES ROM has no RNG; `power_on` varies `(seed % 61)` title wait frames × `max_noop (0..30)` = 1,891 distinct initial phases. Train (`<= 119,778`), validation (`300,000+`), and locked test (`400,000+`) seeds are strictly disjoint.

## Repository Layout

- `crates/cotd-sim/` — Cycle/NMI-accurate headless NES machine & parity checker (`parity.rs`). Generated ROM logic lives in gitignored `.game_data/gen/game.rs`.
- `crates/cotd-env/` — Game wrapper, `cotd-obs-v4` (243 floats), 18-action space, deterministic `VecEnv` (`src/rl.rs`), Mesen movie exporter (`src/bin/export_movie.rs`), and cycle-accurate NES NTSC APU WAV renderer (`src/bin/render_apu.rs`).
- `crates/cotd-py/` — C ABI shared library (`cotd_py.dll` / `.so`) loaded via `ctypes` (`training/cotd_env.py`).
- `training/` — Residual LayerNorm MLP policy (`policy.py`), fused PPO + live Stage-5 buffer trainer (`train.py`), fast masked sampling (`fast_rl_primitives.py`).
- `scripts/` — Power-on evaluation (`evaluate.py`), behavior audit (`behavior_runner.py`), trace microscope (`microscope.py`), and train-seed unburying generators (`make_s5_generalize.py`).
- `tools/` & `oracle/` — CDL-guided 6502 disassembler (`disasm.py`), Rust translator (`gen_rust.py`), and Mesen 2 Lua scripts (`record.lua`, `capture_av.lua`).
- `results/` — Locked Truth Gate report, final SOTA config, `val` / `locked_test` evaluation JSONs, and raw NES controller movies (`sota_v12_seed400132_movie.bin`, `explore7_s1_actions.bin`).
- `NOTES.md`, `GAME_ONTOLOGY.md`, `RESEARCH_STATE.json`, `budget_ledger.json` — Full lab notebook, RAM/mechanics ontology, verified SOTA manifest, and wall-time ledger.

## Clean-Room Setup & Reproducibility

No copyrighted ROMs, ROM-derived code, or game graphics are stored in this repository. To rebuild and evaluate locally:

1. **Supply your own ROM** at `.game_data/rom/cotd.nes` (expected SHA-256: `2c914f942bad9bffeacadf077e92e73784648357cfdb5c83a9f28c375b3a7e35`).
2. **Generate the Rust game module** (`.game_data/gen/game.rs`):
   ```bash
   python tools/disasm.py
   python tools/gen_rust.py
   ```
3. **Build the native Python environment library & run the Truth Gate**:
   ```bash
   cargo build --release -p cotd-py
   python tests/truth_gate.py
   ```
   *(If `out/explore7_s1/actions.bin` is absent on a fresh clone, copy `results/explore7_s1_actions.bin` there first.)*
4. **Evaluate the released SOTA checkpoint** (download `cotd_sota_v12_ckpt_001519_weights.pt` from GitHub Releases):
   ```bash
   python scripts/evaluate.py path/to/cotd_sota_v12_ckpt_001519_weights.pt --cls locked_test --count 256 --greedy --stall 3000 --threads 16
   ```
5. **Render a 60 fps MP4 replay with NES audio** from any winning seed:
   - Export `movie.bin` with `cargo run --release -p cotd-env --bin export_movie -- <seed> <actions.bin> <movie.bin> 480`.
   - Capture frames & `$4000–$4017` APU writes in Mesen 2 with `oracle/capture_av.lua` (`MODE=prep`, then `MODE=capture`), render `audio.wav` with `render_apu`, and mux with `ffmpeg`.

## GitHub Release Assets

Large binary artifacts are published via GitHub Releases rather than Git history:
- `cotd_sota_v12_ckpt_001519_weights.pt` (~9.5 MB) — Final weights-only checkpoint (`eval`-ready with full SHA lock metadata).
- `cotd_sota_v12_seed400132_60fps_audio.mp4` (~123 MB) — Real-time 60.09 fps 4× upscaled Mesen 2 capture with cycle-accurate NES APU audio of a 0-death `locked_test` clear (seed `400132`).
