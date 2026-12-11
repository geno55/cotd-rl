# Archaeologist 3: controls, moves, action space

Saved from the subagent's report (it could not write files). VERIFIED = seen in Mesen; STATIC = code only.
All addresses bank 1. Evidence: research/arch3/*.lua, out/arch3_*.

Harness gotchas: NES savestates need `--set EXEC_HOOK=0xC8A5` (default hook reads $FFFA while bank 0 is
mapped). Output folder is out/<script name>; `--tag` does not change it.

## 1. Controller (VERIFIED)
- `sub_1_854D` ($854D-$856E), called each frame from the NMI at $C920, skipped during loads ($0B != 0).
  Strobes $4016, reads 8 bits, ORs D0|D1. A ends in bit 7.
- $02 = pad 1 held, $03 = pad 2 held. Bits: 7 A, 6 B, 5 Select, 4 Start, 3 Up, 2 Down, 1 Left, 0 Right.
- $B3 = active player's buttons (`sub_1_856F`): $02 in 1P; `$02,x` (X=$B4) in 2P (alternating turns, STATIC).
  Attract demo ($D0): `sub_1_CA98` overwrites $B3 with scripted input.
- No new-press byte, no auto-repeat. Per-action latches set on fire, cleared on release:
  $51 A, $67 A+B, $4F Down+B, $33 Start, $35 Select, $63 A while paused, $B2 A re-pressed during a punch.
  The same attack never fires twice without a release; B (duck) has no latch; a 1-frame press starts a move.

## 2. Moves
- $4D = 1 while a move runs; $4E = move index (table $870C); $9D = move frame counter; $41 = pose; $3F = facing (0 right).
- Selection `sub_1_94E2` when $4D = 0. Priority A+B > B+Down > B > A+Down > A (special weapon if selected) > walk (`sub_1_97D9`).
  Direction + attack does not turn; walk one frame first.
- Durations (stage 1) come from tables indexed by stage $0A ($884E/$886C, $87C3, $8908/$892B); attacks speed up later
  (punch 17/14/12/11/10 frames).

| $4E | Input | Move | Frames | Notes |
|---|---|---|---|---|
| 0 | B | duck | 10/tap, held while B | lowers hurtbox ($A01C/$A7B4); no block |
| 1 | Down+B | sweep kick | 30 | |
| 2 | A | jab | 17 | re-press chains; holding A = 3-punch combo (49); A+B in first 8 frames cancels to jump kick |
| 3 | Down+A | crouch punch | 25 | holding A combo 54 |
| 4 | A+B (+L/R) | flying jump kick | 44 (34 air + 10 land) | rises 35 px; L/R steer 1 px/frame, can flip facing |
| 5 | A with weapon ($60, energy $0440,x) | special weapon | | charge via $0C/$0D; 1-4 energy (STATIC) |
| 6 | - | fall off block (indoors) | | |
| 7 | enemy hit | hit stun | 13 | |
| 8 | 5th hit in a row ($7A) or hit from behind | knockdown | 17 | |
| 9 | HP 0 | death | | costs a life |

- Hitting poses (table $9BDC): 4 sweep, 5/6 punch, 8/9 crouch punch, C jump kick.
- Hit test (`L_1_9CEB`/`9D2B`/`9DA5`/`9D72`): enemy 12-21 px in front, depth within ~±4 px, and
  `$CB8F[enemy pose] AND $9CE1/$9CE6[attack]` (front/behind). Most enemy poses block a front jab but take
  sweep and jump kick; from behind almost everything lands. Jump-kick hits count double ($03D5 += 2).

## 3. Physics, scrolling, HP (VERIFIED unless noted)
- x = $0207, y (depth) = $0204 (sprite memory). Walk 1 px/frame each axis. Stage 1 depth $72-$B0.
- $6A = 1: screen lock, x clamped [$0F,$DD]; cleared when all enemy slots finished (`sub_1_C5EA`).
- Scroll: walking right at x >= $A0 scrolls 1 px/frame ($46 -> $9AF2, inc $2D). After 256 px $38 (screen) increments
  and the lock returns. No scrolling back; left edge clamps at $0F.
- Doors on screens 1 and 4: clearing the wave opens a doorway ($8C); walk Up into it (`$990D-$992F`, tile $6D must equal
  `$98C7[$0A]`). Stage 1 screen 1: x $A8-$B4 at top of the street. A right-only bot waits forever.
- Indoor rooms ($6F = 1): platforms, pots with items, darts. Falling costs a life and restarts the stage at screen 0.
  Exit: Down at the far end (STATIC).
- HP $56, max 16, each enemy hit -1 (`sub_1_A10E`). Lives $15; display LEFT = $15 - 1.
  Game over returns to the title ($32); no continue seen; attract demo after ~16 s on title.
- Pickups (STATIC, $E24C-$E2B7): weapon energy = 16; health +4/+8; tokens $5A, 5 tokens = extra life.
- $0D frame counter, $0C seconds.

## 4. Pause, Select, cheats
- Start toggles pause ($D8), disabled on the ending (stage 6); paused skips all logic (VERIFIED).
- Select sets $36; in pause cycles special weapon ($60) through owned weapons. A in pause spends a token to refill (STATIC).
- No debug/cheat combos ($02 read only at $8574, $8580, $8646; $B3 tests single bits except A+B).

## 5. RL recommendation
- 16 actions: noop, 8 directions, A, Down+A, Down+B, B, A+B, A+B+Right, A+B+Left.
- Frame-skip 4. Press attack buttons only on the first 1-2 frames of a step and release by the last frame (latches);
  hold directions and B all 4 frames.
- Optional: while $4D = 1 mask to noop / A / A+B / L,R in air.
- Housekeeping: title/menu Start taps (8-frame holds needed); ~13 frames of fade-in ignore input; game over -> end episode.
- Disabled: Start, Select, pad 2.

## 6. Core loop
- Line up on the enemy's depth (±4 px), stand 12-21 px away facing it, attack something its pose is open to; best from behind.
- Jump kick hits almost every pose and counts double; sweep kick second; front jabs mostly bounce.
- Duck high attacks; avoid 5 hits in a row or hits from behind (knockdown).
- Bot evidence (same aligning bot): jump kick clears screen 0 by frame 2300 (HP 9, no lives lost); jab 2480 (HP 6);
  crouch kick ~11000 (2 lives); crouch punch ~11500 (2 lives).
- Progress: clear wave, walk right; screens 1 and 4 walk to door, press Up; platform room with steered jump kicks; exit Down.

## Open items
Enemy HP per type and attack heights (enemy archaeologist); door x for other stages and screen 4 untested
(`$98C7` = 8E 79 29 33 1C 25 door tile per stage); special weapons, indoor exit, 2P are STATIC only.
