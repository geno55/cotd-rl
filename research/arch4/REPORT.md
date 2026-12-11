# Archaeologist 4: side-effects, hardware dependence, cheats

Saved from the subagent's report. VERIFIED = Mesen runs; STATIC = disassembly. Probe: research/arch4/probe.lua
(MODE = play, late1/late13/late37, garbage, sig, reset, idle, demostart, pause, dmc, demo3, full_*; TRACE_FROM/TRACE_TO).
Outputs out/arch4_<mode>/ (events.tsv, hash.tsv, hw_read_*.txt, r07xx_reads.txt, sound_*.txt, RAM dumps).

## Headline
1. **No RNG.** Variety comes from bitmasks of $C6 (+1 only at 1:C9AB, once per logic pass) and $96 (+1 only at 1:CA43, every
   pass reaching 1:CA37 incl. blank and pause). Only the RAM clear at 1:8110 resets them.
2. **Mask in byte compare:** stack $0100-$01FF ($01FE = low byte of interrupted main-loop PC, $75/$77); $30 (raw last $4017
   read, open bus; DMC conflicts -> $41/$01/$E1); $03 (P2 pad, DMC conflicts); sound RAM $0600-$06FF, $F5, $F7-$FB, $FE, $FF;
   $0706, $0708-$07FF (never accessed: power-on garbage).
3. **Timing effects:** screen loads leave 2-4 frames without NMI; soft reset runs 1-4 extra logic passes; sprite-0 miss at
   demo start nests NMIs, drops NMIs, runs the pass tail twice.

## Q1. Hardware reads
| Reg | Where | Effect | Ev |
|---|---|---|---|
| $2002 | 1:80C9/80CE vblank wait at reset | timing only (passes during soft reset) | V |
| $2002 | 1:C896/C89D sprite-0 wait (only caller 1:CA25) | timing only (pass length, NMI suppression race) | V |
| $2007 | never read | - | V |
| $4016/17 | 1:855E, 8 reads each | $02 P1, $03 P2, $30 raw; bit = D0|D1 | V |
| $4015 | 0:D713 music tick | $FF only | V |
| $4015 | 1:8D14 | never executed | S |
Collision reads ROM map data (0:F152 -> $6D), not VRAM. Dummy reads harmless. DMC DMA conflict: $4017 read 9 times 5x in
~1500 DMC frames (corrupts $03/$30; P1 never in ~25k reads). No CLI anywhere: IRQs masked; IRQ/BRK vector = 1:80BF.

## Q2. Determinism
Main loop only polls $71 (1:8175). Starting 1 frame later: same gameplay start frame (menu advances in 16-frame steps,
$96&$0F==0 at 1:DD85); identical RAM except $01FE. Starting 16/32 frames later: identical except $96 offset, $A2 (title
palette phase), $01FE, sound bytes; $96 = 2 mod 16 and $C6 = 0 at every gameplay start. $96 is read by boss code 1:AF3C,
title code, demo AI 1:CAFB. Garbage in $0700-$07FF: no effect.

## Q3. Power-on RAM
1:8110 clears $0000-$06FF; if $0701-$0705 != 00 01 02 03 04, sets $0700 = $0707 = 0 and writes the signature.
$0700 = player count (bit 0), toggled by Select in menu (1:83AB), read every pass (1:856F), survives soft reset.
$0707 = attract demo counter (1:85F1, wraps 9 -> 1), survives soft reset. $0706, $0708-$07FF never accessed.

## Q4. Screen loads
1:C8FA calls loader 0:F045; 1:8085 turns NMI and rendering off; loader sets $75, $00, $9C=$1E, $0D=0; end of pass 1:CA8F
writes $2000 with NMI on; if that lands in vblank, the NMI fires ~15 cycles later (nested next-frame NMI, not a second pass
in one frame). 16 blank passes follow (1:CA37 only: timer, sound, $96).
Rule: C = cycles from load pass NMI entry to 1:CA8F; k = floor(C/29780.67); p = remainder; p < ~2270 -> next pass in vblank
k, else k+1; vblanks between get no NMI.
| Load | C | CA8F at | frames w/o NMI |
|---|---|---|---|
| boot/reset to title | 83236-7 | line 187 | 2 |
| menu | 80119-20 | 159 | 2 |
| stage 1 (menu or death reload) | 149589-90 | 247 nested | 4 |
| demo $0707=1 | 149683 | 247 nested | 4 |
| demo 2 / 4 | 74920 / 74770 | 114 / 112 | 2 |
| demo 3 | 141305 | 174 | 3 then Q4c |
| demo 5 | 143182 | 190 | 4 |
C repeats to ±1 cycle; DMC during load adds up to ~900 cycles. Later stage loads unmeasured (LOAD/CA8F/NEXT_NMI_AFTER_LOAD events).

Q4c sprite-0 miss regime (V, demo3 and idle): logic requests a load and the same pass falls into 1:CA25 (demo start:
1:8580 -> 8376 -> DD22 sets $0B, then 1:C951 -> CA25). Waits at 1:C89D for a hit that never comes; next NMI nests (SP F7->F4)
and loads; outer pass polls $2002 every 9 cycles through the 16-frame blank (rendering off); a poll landing on the
vblank-set dot suppresses that frame's NMI (7 frames in demo3: 971-974, 985-986; 27-dot loop drifts ~1 dot/frame); when
rendering returns the CA28-CA97 tail runs a second time ($0D $10 -> $12, $96/music/SFX twice).
Normal stage transitions go via 1:C627 then CA25 with the gameplay sprite 0, which should hit (not covered).

## Q5. Demo, pause, soft reset, cheats
- Demo: starts at $0C>=$10 on title; no stored inputs; 1:CA98 AI writes $B3 (walk right, react to slots via 1:C4F3,
  $0248,Y, 1:A78E, and $96&3; tables 1:CB22/CB26); ends by soft reset on $0C>=$50 (1:CAA4), hero death (1:8EC2 -> 8F1E),
  or Start (1:8590). $D0 set only at 1:85F3.
- Pause: Start toggles $D8 (1:85C5) when $32=0 and $98=0; song saved in $CA, song 2 plays; no logic; $C6/$0D/$0C freeze,
  $96 counts; Select cycles $60 among slots with ammo $0440-$0444 (1:865C).
- Soft reset ($71=1): sources 1:8590, 1:8F20, 1:CAA4, 1:CA7C (ending). NMI stays enabled during the vblank wait
  1:80C9/80CE so 1-4 full passes run until the poll wins (depends on cycle phase from the sound driver). Recommendation:
  treat soft reset as a resync point (state after 1:8110 fixed; only the frame varies 0-3).
- No cheats/debug: $02 tested only for Start (1:8582) and Select (1:8648); $B3 single-bit masks plus A+B (1:879B, 1:89E0).

## Q6. Sound driver
Entries: 1:803F -> 0:D67E (music tick every pass); 1:8049 -> 0:D620 (start song $F6); 1:8053 -> 0:F82C (SFX).
Writes APU $4000-$400F/$4015, RAM $F5, $F7-$FB, $FE, $FF, $0600, $0611, $0612, $0617-$0622, $0641-$0668, $066C, $066D,
$067A-$0680, stack $01E9-$01F7. Side effects: 0:F835 sets $F2=$FF, 0:F85C sets $F4=$FF. Reads only $F2, $F4, $F6.
Game reads one sound byte: $0612 at 1:FC1B (-> $4015).
Bank-0 game logic: 0:F045 loader; F116, F13E, F166, F186, F219, F22F, F27C map streaming into $0400 and $17-$2C; F152
collision lookup -> $6D; F2C5 spawn data -> $3A, $3B, $AB, $0390,X. $9F = bank/CHR shadow.
