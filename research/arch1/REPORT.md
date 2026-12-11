# Archaeologist 1: rules, horizon, stage matrix

Saved from the subagent's report (subagents cannot write files). Bank 1 unless noted.
V = seen in Mesen; V(poke) = seen after a RAM poke; S = code only.
Scripts: research/arch1/arch1_{watch,probe,run,tour}.lua; output out/arch1_*; montages in research/arch1/.

## 1. Modes (flag chain checked by the NMI in priority order)
| Flag | Meaning | Ev |
|---|---|---|
| $0B | screen-load request; NMI calls $8000 -> bank 0 loader $F045. Screen id $13: stage*4 field, stage*4+2 boss arena, $02 menu, $18 ending. Set at $8F32,$C646,$DD4A,$830A,$814E | V |
| $9C | $1E after each load; logic skipped (jmp $CA37) until $0D>=$10 (~17 frames) | V |
| $32 | title; $95 title drawn; $50 palette-fade step | V |
| $98 | 1P/2P menu; Select toggles $0700; cursor Y $9F/$AF ($83C1) | V |
| $D0 | attract demo; AI writes $B3 ($CA98) | V |
| $D8 | pause (Start, $85C5); Select cycles weapon $60, A spends token $5A to refill ($865C) | S |
| $6F | inside building; entered $9B88, left $E169 | V(poke) |
| $5B | boss arena; set $C64E, cleared $A1D6; boss AI by stage via $A657 | V |
| $BD | ending/credits; $C0 init, $C1 credits phase 2, $C4 done; $BD=1 when screen $18 loads | V(poke) |
| $4D/$4E | player action ($870C); 6 = falling into pit ($8C98), 9 = KO dying ($8E7F) | V |
| $71 | soft reset: main loop $8175 -> $80BF | V |
| $0C/$0D | seconds / frames (0-59), frozen while paused ($9B67) | V |

Flow (V): Title ($95=1 at frame 213; Start accepted when $95=1 and $50>=3; menu ~120 frames later; demo after 16 s idle,
frame 966). Demo: $0707 +1 per demo (odd = field of stage ($0707+1)/2, even = boss arena); ends after 80 s (4805 frames),
Start, or death -> $71 -> title. Menu Start (once $50>=$0D) runs $8376: $0A=1, lives $15/$16=3, HP $56/$57=$10; stage 1
loads ~200 frames later. Play: field $0A=1..5, $5B=0, $38 screen 0..5, $6A scroll lock; indoor $6F=1; boss $5B=1, boss HP
$039A (max $10). Stage clear: boss KO sets $8F ($AF56); stages 1-4 boss drops weapon number $0A, after 6 s ($FE58, 362
frames) $C5=1, $A1D0 increments $0A, refills HP, loads next stage; stage 5 sets $C5 immediately ($FE20) -> $0A=6.
Ending ($0A=6, $13=$18, $BD=1): credits, THE END, reset to title, no input needed. Game over: $15=0 -> $71=1 ($8F20) ->
title. No continue.

Ending quirk (V): credits phase 2 ($C1=1, $C847) the sprite-0 wait at $C896 misses every frame, so NMIs nest and SP drops
10 bytes/frame; eventually an RTI lands on $80BF (IRQ/BRK vector also $80BF) and the game resets (454 frames into the ending
in one run; 3361 frames via $71 in another). Intended exit $CA64: once $C4=1, Start or $68 wrap sets $71.
**Port: end the episode with a win when $0A becomes 6.**

## 2. Stages (all fields and arenas visited, V(poke))
| Stage | Field $13 | Boss $13 | Notes |
|---|---|---|---|
| 1 | temple wall $04 | dragon hall $06 | door interior: brick dungeon with pits |
| 2 | pagoda night $08 | red-door hall $0A | |
| 3 | lion temple $0C | cliff with pits $0E | idle player fell 3 times -> game over |
| 4 | jungle/waterfall $10 | moonlit swamp $12 | |
| 5 | purple statue hall $14 | Buddha hall $16 | boss -> ending |

1. $38 counts field screens 0..5; Right at the right edge ($9834) scrolls $2D 1 px/frame; $2D wrap -> $38+1, lock again ($6A=1, $9B28). V
2. Each screen spawns 2-4 enemy slots ($6C); all dead ($C5F9) -> $6A=0. V
3. $38=1 and $38=4: wave clear opens a door ($C671, $8C=1, V); scroll stays locked until $C4=1: Up at door ($9907 sets $6E),
   cross interior to right end ($2D=$FF), Down on exit tile ($E12D/$E167). Both interiors mandatory every stage. S
4. $38>=5 and wave cleared -> boss arena ($C627). S
5. Respawn: field reloads at current $38 ($8F30); arena: $9A=1 back in arena with boss HP full. V

## 3. Lives, HP
- Lives $15 (P1) / $16 (P2), start 3 ($8392); HUD LEFT = $15-1; not refilled between stages. V
- HP $56/$57 max $10; refilled on death and each stage ($A1E5); items type 5 +4, type 6 +8 ($E283).
  Idle in stage 1 ~1 HP per 128 frames, death after ~2390 frames. V
- Deaths: HP 0 -> KO $4E=9 (12x8 frames) -> $8EC2; pit: $4E=6 with $0204>=$D0 ($8CC6), instant. V
- Extra life (S): items type >=7 add a token to $5A; 5th resets $5A and adds a life ($E2A3-$E2B1).
- 0 lives -> $71 -> title. V

## 4. Horizon
- No stage timer; only killers are enemy damage and pits. S. Boss regains 1 HP / 256 frames below $10 ($A639, $C7). S
- Minimum per stage: 5 screens x 256 frames scroll, 2 interiors ~256 frames, 6 waves + boss, ~360 frames post-boss, ~17 per load.
- Estimate: 4-6k frames per stage, 20-30k frames full clear (unconfirmed). Demo AI: 3254 frames for first wave + one screen.
- Suggested episode cap 30-35k frames.

## 5. Two-player
$0700=1; alternating turns, $B4 active player, switches on death ($8FA0); per-player state $B5/$B9/$B7/$58/$BE,x,
$0451+5x ($8ED3-$8F9F, S); game over when both $15 and $16 are 0. 1P ignores $16.

## Other RAM
$B3 game input; $2D scroll X; $0207/$0204 player X/Y; $0390,x/$039A,x/$03B7,x enemy state/HP/hit flag (5 slots, slot 0 =
boss in arena); $60 weapon; $0440,x gauges; $5A tokens; $8F boss defeated; $C5 next stage; $9A re-enter arena.
RetroArch cheat addresses ($46, $520) are wrong for this dump.
