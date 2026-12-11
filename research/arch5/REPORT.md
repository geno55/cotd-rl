# Archaeologist 5: RNG, object slots, level format, traces

Saved from the subagent's report. VERIFIED = Mesen; VERIFIED(poke) = after RAM poke; STATIC = disassembly only.
Files in research/arch5/: arch5_*.lua, asm.py, spawns.py (spawn_table.txt), ana.py, census_ana.py (census_summary.txt).
Gotchas: Lua with a UTF-8 BOM -> "DID NOT START"; D.save needs `--set EXEC_HOOK=0xC8A5`; name scripts arch5_*.lua.

## 0. Frame structure
- $B3 = $02 in 1P (1:856F). Bits A=$80 B=$40 Sel=$20 Start=$10 Up=$08 Down=$04 Left=$02 Right=$01. Start toggles $D8.
- Branches: boss ($5B!=0) 1:C9D0; indoor ($6F!=0) 1:C9AD (E069...); side-scrolling 1:C9F5.
- $C6 gameplay frame counter (drives spawn/attack timing); $96 counts every NMI; $0C/$0D clock. **No RNG routine found.**

## 1. Slots
- Player not in slot arrays; position in OAM: $0204 Y, $0207 X (VERIFIED); $021C+6 feet line.
- Enemy slots x=0..3; loop bound $6C = $B354[$38] = [3,2,3,2,4,4] (1:9BFF). $6C is also scratch (1:93F5), 1 in boss mode,
  stale indoors: do not read.
- Slot 4: bonus item (normal, 1:FE66), stage reward (boss, 1:FE23), 5th enemy (indoor, STATIC).
- Enemy anchors in OAM: Y $0248+off, X $024B+off, off = $00/$24/$48/$6C (1:C4F3); slot 4 $02D8/$02DB. 9-sprite metasprites.

| Array | Meaning |
|---|---|
| $0390,x | spawns used this screen (0..2); cleared on screen change/death (VERIFIED) |
| $0395,x | metasprite set (ptr table $CE12) |
| $039A,x | HP (knockdown points), 0 = free; +2 on second spawn (1:B396); 1->0 starts action 5. Boss mode slot 0 constant $10 |
| $039F,x | side/facing (1 = right of player); rebalanced 1:BD46 |
| $03A3/$03A7,x | pending X/Y step (STATIC) |
| $03AB,x | frame timer in action |
| $03AF,x | attack-rate mask: idle enemy attacks when ($C6 & mask)==0; second spawn ANDs with $37 |
| $03B3,x | toughness: hits per HP = value+1 (1:B5D4); +1 on second spawn |
| $03B7,x | action, dispatched via $B400 (39 entries); 0 idle (only then kind AI runs) |
| $03BB,x | kind 0..$0B via $BDAC |
| $03C0,x | item type (slot 4) |
| $03D0,x | ground line latched when airborne (player: $AE) |
| $03D5,x | hits toward next HP loss |
| $03DA,$03E9,$03EE,$03F2 | knock-back params |
| $03E0,x / $03E4,x | AI move intent / freeze flag (unclear) |
| $0388/$038C + OAM $0238+4x | 4-entry projectile system, never executed (STATIC) |
| $AB | live-enemy count (+1 spawn 0:F302, -1 end of death flight 1:B6E6); spawns need $AB<2 -> at most 2 live |

Player/global: $56 HP max $10; $15 lives (HUD = $15-1; 0 -> $71 soft reset, no continue); $3F facing; $41 action
($0E hurt, $10/$11 dying); $4D/$4E special move ($870C); $AE ground line at jump; $9D death sequence. $46 is a
"scroll one pixel" request, not lives.

## 2. Level format
- $0A stage 1..5 (0 aliases 1; 6 = finished). 6 outdoor screens $38 0..5, 256 px each; $2D fine scroll, wrap -> $38+1 (1:9AF2).
  Scroll 1 px/frame only when $6A=0, X>=$A0, Right held.
- Screen clear: every slot $0390>=2, $039A=0, $03B7=0 (1:C5F9). Screens 1 and 4: door ($8C=1); stand on tile $6D ==
  $98C7[$0A], Up -> $6F=1 indoor platform room; exit tile $E115[$0A] returns with scroll unlocked. Falling to Y=$FA kills.
  After screen 5 boss ($5B=1). Boss defeated: reward, $0A+1, HP refill (1:A1D0, 1:FE12).
- Death: reload screen with $2D=0, spawn counters cleared, $38 decremented if odd -> checkpoints screens 0/2/4 (VERIFIED);
  boss mode restarts the fight.
- Spawn lists (bank 0, read by 0:F2C5 via trampoline 1:805D): 0:F340[$0A] -> 6 screen ptrs -> $6C slot ptrs -> 10-byte
  record at 0:F43C..F7BF: trigger X, X, Y, facing, anim set, HP, attack mask, toughness, initial action ($25 drop-in), kind.
  Spawn needs $6A!=0, $AB<2, free slot, and (($C6&$1F)==0 or player X == trigger X).
  Second spawn: same enemy +2 HP, +1 toughness, more aggressive mask.
- Terrain: walkability from bg tile id $6D under a probe point (0:F152 via 1:8035); walkable if $6D < $9A23[$0A] (outdoor)
  / $9A29[$0A] (boss); indoor lists at $9A2F. Pit tiles $9A61 (stage 4), $9A5A (stage 3 arena) set $70 (fall).

## 3. Enemies
- Kind AI ($BDAC): 0 BDC4, 1 BE38, 2 BECC, 3/5 BF1F, 4 BFA0, 6/7/9 BFFA, 8 C039, $0A C0B6, $0B C12E. Runs on $C6 bit 1
  frames, only while idle; approaches; within |dx|<$17 and |dy|<5 on a free mask frame attacks; some kinds ranged at
  |dx| ~$18-$2C; counter move when player $4E is 1 or 4.
- Kinds by stage: 1 = 0,1; 2 = 4,5; 3 = 2,3; 4 = 6,7,8; 5 = 9,$0A,$0B.
- Census (moves causing HP loss): 0: 01; 1: 07, ranged 06 (dx~38), counters 08,$17; 2: $18,$19; 3: 07,$1A,$1B, 06;
  4: 01,$19; 5: 07,$1A,$1C, 06; 6/7: $1D ranged (dx~43); 8: $1E,$1F, 06, $19; 9 idle; $0A,$0B not observed
  (stage 5 poked with stage 1 bg: kinds 9-$0B UNVERIFIED).
- Shared actions: 04 hit (B5AE); 05 knocked flying/death; $25 drop-in; 00/01 walk/attack; 02/03 airborne counter.
- Bosses: slot 0; **boss HP $8E** (starts $10, -1 every ($0A+2) hits, defeated below 0; VERIFIED stage 2). AI $A657[$0A]:
  A663, A7DA, A8A0, A8EA, A956. Stage 3 boss throws an object ($0284, $A4-$A6) and has pits; stage 5 static fire demon.
  (Arch1 names $039A as boss HP; arch5 shows $8E is the real one.)

## 4. Aliasing traps
1. Positions in OAM; freed slots keep stale bytes or $F8. Active if $039A>0 or $03B7!=0. Y=$F8 hidden, $FA fell.
2. Slots reused twice per screen and reset on screen change/death.
3. Boss mode changes meanings (slot 0 $039A constant, actions $09-$14 boss moves, $0390 a flag, slots 1-3 OAM = props,
   slot 4 reward).
4. Indoor mode: different code, 5 slots, own scroll.
5. $6C scratch. 6. $AE/$03D0 only meaningful airborne. 7. $2D/$38 not monotonic ($38 set to 2 when boss loads).
8. $D0 demo, $D8 pause. 9. $C6 & $3F is hidden timing state: include it in obs. 10. Read $56/$8E, not HUD ($5C-$5F deferred).

## 5. Proposed observation (~100 floats) and rewards
Global: $0A one-hot, $38/5, $2D/255, flags $5B $6F $6A $8C $70, ($C6&$3F)/63, $AB/2, loading flag ($0B or $9D>0).
Player: X/Y (hidden flag if Y>=$F0), $3F, $41, $4D, $4E/9, $56/16, min($15,4)/4, ($AE-Y)/64 airborne.
Terrain: 9x5 walkable grid at 16 px around player. Enemy slots 0..3: active, dx, dy, kind one-hot(12), action
one-hot/embedding, $03AB/64, $039A/8, hits left, side, attack-ready k=0,1, respawns left, dying.
Item slot 4: active, dx/dy, type. Boss: $8E/16, action, timer, $8F; up to 4 hazard sprites from OAM $026C/$0290/$02B4.
Rewards: high-water mark of ($0A, screen incl. indoor rooms, $2D); +1 kill ($039A 1->0 outside boss); +k per $8E decrement;
big bonus on $0A increment; -($56 drop)/16; -1 per life; terminal on $71=1.

## 6. Trace verdict
No recorded input tables. Attract demo = rule-based AI writing $B3 each frame (1:CA98..CB21, tables $CB22/$CB26),
$D0=1 set at 1:85F1 after 16 s idle, $0707 cycles 1..9 (odd: stage from screen 0; even: boss fight), 1 life, 80 s limit.
Demo AI cleared stage 1 screen 0. Verdict: zero_trace for human data; the demo AI is a free scripted demonstrator
(baseline / kickstart source).

## Open items
Indoor enemy logic (E069...), metatile maps / F152 lookup (in the generated port these come for free); kinds 9-$0B on a
real stage 5; actions 06-08 and $17-$1F classified by effect only; $03E0/$03E4 unclear.
