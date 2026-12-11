# Archaeologist 2: health, damage, score, items, enemies, ceilings

Saved from the subagent's report. VERIFIED = Mesen; STATIC = disassembly; POKE = relied on RAM pokes.
Probes p1-p6 in research/arch2/ (watch.lua, spawn_table.py, item_tables.py); outputs out/arch2_p1..p6.
**Headlines: there is no score; the heart icon is the weapon box (weapon 0 = bare hands).**

## 1. Player health
- $56 P1, $57 P2; $B4 current player. Max 16; bar 8 tiles at PPU $2368 (1:8396, 1:851B). VERIFIED
- **Damage is 1 per knockdown, not per hit**: hit counter $7A; front hit ($AF=$01) +1, from behind ($AF=$F1) +2 and turns
  the player (1:A0AB-A0B7); $7A>=5 -> knockdown, -1 HP (1:A0BB-A0D4, 1:A10E/A120); $7A reset on getting up (1:8DB6). VERIFIED
- Projectiles/throws set $7A=5 (1:C2DB, 1:ADB0); grabs set $7A=4 then hit (1:A4C4, 1:A4F2). STATIC
- Boss hits cost 2 (1:ADB6 + $7A=5 -> 1:A120). VERIFIED (p6)
- Invulnerability: $A0 set on hit (1:9F6D); enemy attack checks skip while $A0 or $69 (weapon 4 active) (1:9EF3); hit-stun
  clears $A0 after 13 frames (1:8D58-8D82); knockdown 17 frames (1:8DA4-8DB8); no i-frames after getting up.
- Death checked on getting up, HP <= 0 (1:8DBA). Refill to 16: game start (1:8396), after losing a life (1:8F23), new
  stage (1:A1E3). Pickups type 5 +4, type 6 +8, cap 16 (1:E283-E295).

## 2. Lives
$15/$16, start 3 (1:8390); LEFT shows lives-1. -1 at 1:8F1A; 0 -> $71=1 (1:8F1E), no continue. Tokens $5A: 5 tokens ->
+1 life, no cap (1:E29F-E2B5). Demo sets lives 1 (1:863A). 2P alternation saves per-player state (1:8ED3).

## 3. Score: none (no BCD/carry routine; status bar = P-1, health, weapon box with tokens, LEFT or boss ENE bar).

## 4. Weapons and items
- $60 selected weapon 0-4 (portrait $CDA4[$60], 1:8693); energies $0441-$0444 (0-16), bar at PPU $2374; tokens $5A at $2394.
- Controls per this report: B punches, A kicks, A+B jumps (1:954D); jump kick (anim $41=$0C) is the only attack that
  reaches wall containers (VERIFIED); A with weapon energy = special (action 5, 1:952B); Up at open door enters room.
  (Arch3 maps A = jab, B = duck, Down+B sweep; arch3 verified pose-by-pose, so prefer arch3 for move names.)
- Pause: Select cycles weapons with energy (1:8668); A spends a token to refill to 16 (1:86C2). STATIC
- Weapon cost by hold time: >=2 s 4 energy power 40; 1-2 s 3/2 power 30/20; short 1 power 10 ($68, 1:8B31-8BE6, 1:8C6C).
- Item types $03C0,x (pickup 1:E24C): 1-4 weapon n energy 16; 5 HP+4; 6 HP+8; 7 token.
- Hidden containers in slot 4: $039A,4 hits left; at 0 item appears; walk into it. VERIFIED (3 jump kicks -> +4 HP).
- Sources: section drops (1:FE66) in sections 0,2,3,5 once slot 0 finished, type $FDE9[$FDA7[$0A]+$38] (VERIFIED stage 1
  sec 0: HP+4 at (80,60)); door rooms ($6F) after sections 1 and 4 (1:C671, C69C, C6D6), 5 containers each ($D3E7[$0A],
  1:DFE6); boss of stage n drops weapon n for n=1..4 (1:FE23).
- Loading a screen clears $0300-$03FF (1:C713): an uncollected section-5 item is lost when the arena loads. VERIFIED

| Stage | Section drops (0,2,3,5) | Room A | Room B | Boss | Tokens |
|---|---|---|---|---|---|
| 1 | HP4, HP8, HP4, token | HP4, token, HP4, W1, W3 | HP8, token, HP8, W1, W2 | W1 | 3 |
| 2 | HP4, HP4, token, HP8 | HP8, W3, token, HP4, token | HP4, token, W1, HP8, token | W2 | 5 |
| 3 | W1, HP4, token, W2 | token, HP8, W4, HP4, HP4 | HP8, token, HP4, W2, W1 | W3 | 3 |
| 4 | W2, HP4, HP4, HP8 | W3, HP8, HP4, HP4, token | W2, token, HP4, W1, HP8 | W4 | 2 |
| 5 | W3, HP4, token, W4 | W3, HP8, HP4, token, W4 | W4, token, HP8, W2, HP8 | none | 3 |

## 5. Enemies
- Spawn table bank 0 $F340 (via 0:F2C5, trampoline 1:805D, called from 1:B380): stage -> section -> slot, 10-byte record
  (trigger X, x, y, facing, gfx, HP, AI mask, stagger threshold, initial state, AI type). Spawn when player X == trigger X
  or every 32nd frame; each slot spawns twice (2nd +2 HP, +1 threshold, 1:B38F; VERIFIED); max 2 alive ($AB<2);
  slots per section $B354 = 3,2,3,2,4,4.
- Damage to enemies (1:9C53-9CD3): jump kick +2 stagger, others +1; when the hit reaction ends with counter >= threshold,
  -1 HP; 0 -> dies (1:B5CC-B5EC). VERIFIED
- $B400 states: 00/01 walk (B44E); 04 hit (B5AE); 05 knockdown/death (B6A9); 09-0B boss (AA27); 0C boss hit (ADE7); 0D boss
  death (AF3C); 0E-16 other bosses (AF7B-B308); 17-24 enemy attacks (B8FE-BBFD); 25 entry (BC37).
- Boss: $5B=1 after section 5 cleared (1:C627); **HP $8E = 16** (ENE bar PPU $2386, 1:8482); each completed stagger -1;
  dies when $8E would go negative -> **17 knockdowns** (1:AE6A-AE85); stagger threshold per stage ($A164) 3,4,5,6,7.
  $039A=16 drives only a +1/256-frame regen (never in normal play). After death: $8F, weapon drop, $C5, next stage, HP refill
  (1:A1D0). Boss defeat path STATIC.

## 6. Ceilings
36 regular enemies + 1 boss per stage (6 sections; each must be cleared before scrolling, $6A, 1:C61D). Enemy HP in
knockdowns per stage: 106, 104, 128, 152, 176. Whole game 180 enemies + 5 bosses. Max lives 3 + floor(16/5) = 6.
Unresolved: door-room enemies; $0A=6 ending (confirmed by arch1); 11 bytes $D576 -> $0445 on stage-2 room entry.
