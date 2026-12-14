# Game Ontology & Core Human Loop: cotd

Challenge of the Dragon (Sachen, Asia/En), NES mapper 147. Sources: `research/arch1..5/REPORT.md`
(cited there as `bank:addr`), plus checks in the Rust sim and Mesen 2 noted below.
V = verified in Mesen, S = static (disassembly), SIM = measured in the parity-verified sim.

## 1. Rules, true horizon, modes
- Single player (2P alternation exists; never used). No RNG: all variation comes from the frame
  counters `$C6` / `$96` and input timing (arch5). Episodes are deterministic given the input log.
- Stages `$0A` 1..5, six outdoor screens each (`$38` 0..5, 256 px, fine scroll `$2D`). Each screen's
  wave must be cleared before scrolling (`$6A` lock). Screens 1 and 4 open a door (`$8C`) to an indoor
  room (`$6F`=1) that must be entered with Up on the door tile (`$98C7[$0A]`) to continue. After
  screen 5: boss arena (`$5B`=1). `$0A`=6 is the ending (win). V
- True horizon: a full clear took 278k frames (~77 min) in the search trajectory; no stage timer.
- Losing: HP `$56` 0 -> KO -> lose a life (`$15`); lives 0 -> `$71` soft reset (no continue). Pits
  indoors kill instantly (`$4E`=6, y >= $D0). V
- Death respawns one screen back with HP 16 (SIM: stage 5 screen 5 -> 4). In a boss arena a death
  resets the boss to 16 HP (SIM).
- **No score.** Progress = stage, screen, wave kills, boss HP (arch2).

## 2. Health, resources, ceilings
- Player HP max 16; damage is 1 per knockdown (hit counter `$7A` >= 5), boss hits cost 2. Refill on
  new stage / new life. Pickups: HP+4, HP+8, token (5 tokens -> +1 life). Max lives 6.
- Enemies: spawn table bank 0 `$F340`, at most 2 alive, each slot spawns twice (2nd +2 HP). HP are
  knockdowns; hits per knockdown = `$03B3`+1 (jump kick counts 2).
- Bosses: `$8E` = 16, die after 17 knockdowns; stagger threshold 3,4,5,6,7 by stage; hits toward the
  next knockdown in `$03D5` (1:AE54). Stage-5 boss: 17 x 8 = 136 stagger points.
- Weapons 1-4: energy `$0441..$0444` (0-16), selected `$60` (0 = bare hands). A boss of stage n drops
  weapon n as a **hidden container** at (`$47`,`$93`) needing 5 hits (SIM, stage 1), collected on
  opening, lost when the next stage loads ~350 frames later. Rooms and section drops also give weapons
  (table in arch2 §4). Energy carries across stages.
- Weapon use: with a weapon selected, holding A charges (`$4E`=5) and release fires; cost/power grow
  with hold time (1:8B31). Weapon 4 sets `$69` while charging: enemy attacks are skipped
  (invulnerable). Measured on the stage-5 boss: weapon 4 with ~80-frame holds did ~4.9 knockdowns per
  16 energy; weapons 1-2 did nothing there; taps do nothing. SIM

## 3. Core loop and action inventory
- Human loop: walk right, line up on an enemy's depth line, jump kick / sweep, clear the wave, enter
  doors on screens 1 and 4, collect drops, beat the boss, kick open the boss drop.
- Boss tactics found by probing (SIM): stage 1 sweep (no damage taken); stage 4 jump kick from range;
  stage 5 needs weapon 4/3 charged shots plus jump kicks.
- Moves (arch3): A jab, B duck (held), Down+A crouch punch, Down+B sweep, A+B jump kick (the only
  attack reaching wall containers). Pad bits in game order: A $80, B $40, Select $20, Start $10,
  Up $08, Down $04, Left $02, Right $01 (bit-reverse of the sim pad byte).
- RL actions (`cotd-env`, frame skip 4): 0 noop, 1-8 directions, 9 jab, 10 crouch punch, 11 sweep,
  12 duck, 13-15 jump kick (none/right/left), 16 hold A (charge), 17 switch weapon.
- Switch weapon is a macro (user decision 2026-12-11): Start (pause `$D8`), Select (next weapon with
  energy, 1:8646/8668), Start; closed loop on `$D8` so the game is never left paused. Start and Select
  are otherwise never given to the agent. Title/menu Start presses are auto-housekeeping (`start()`).

## 4. Side effects, cheats, traps
- No debug combos or cheat paths found. Demo mode (`$32`) and 2P paths never used.
- **Softlock (real game, V):** a screen or stage load while a move runs (`$4D`=1, any `$4E` but the
  room drop-in 6) leaves the player unable to walk (e.g. stage 2 landing inside a wall). The search
  rejects such plans; the env must truncate stalls.
- An enemy can park above the walkable lane (stage 5 screen 4, y $6D) where it cannot be reached
  and does not attack; the wave never clears. SIM, matched against Mesen in the explore3 recording.
- **DMC-DMA controller glitch (real hardware, V):** a DPCM sample fetch during the pad read (1:855E,
  read once per frame, no re-read) drops a bit, e.g. Up read as Start+Right, which pauses the game.
  Frequent when samples play (300 times in 366k frames). The sim models a console without it; the
  Mesen recorder repairs `$02` at 1:856F and logs each repair. A closed-loop policy in the real game
  will see occasional corrupted inputs (and spurious pauses).
- Sound RAM, stack page, P2 pad `$03`, raw pad `$30` differ from Mesen (unmodelled APU/DMC): masked in
  `parity_mask.txt` with reasons.

## 5. Trace availability and interface traps
- **Trace verdict:** `zero_trace_long_horizon`. No TAS, movies or guides exist (web search empty).
  Demonstrations come from the sim's receding-horizon search (`explore`), which found a full clear
  (seed 1, 278k frames, 3 lives kept).
- Traps: HP byte wraps to $FF during the death animation before `$15` drops (read signed); weapon
  selected outside boss fights turns A taps into nothing; pause must never leak into an episode;
  screen loads freeze input for many frames (staggered resets must not start inside a load).
