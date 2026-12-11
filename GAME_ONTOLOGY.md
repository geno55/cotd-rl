# Game Ontology & Core Human Loop — cotd

> Synthesize this file immediately after onboarding/decompilation via 5 parallel read-only Archaeologist subagents (with exact `file:line` citations) BEFORE writing RL rewards, masks, or trainers.

## 1. Rules, True Horizon & Map/Mode Matrix
- True episode horizon (`T_end`):
- Phase / FSM transitions & sudden-death timers:
- Exact win / loss / tie-break & scoring formulas:
- Map / queue / ruleset matrix (include starting-state differences & whether map conditioning is needed):

## 2. Economy, Progression & Theoretical Ceilings
- Core resources, generation rates, and scarce sinks:
- Progression / tech-tree prerequisites:
- Theoretical per-map ceilings (e.g., max upgrades, mines, structures, units):

## 3. Core Human Loop & 100% Legal Action Inventory
- Early / Mid / Late intuitive human core loop:
- Human pro meta priors & "obviously sensible" vs. "obviously broken" play:
- Strategic RL actions:
- Zero-downside auto-housekeeping actions:
- Explicitly disabled / masked actions (voluntary quit, surrender, chat):

## 4. Server Side-Effects, Takeover Paths & Built-In AI Cheats
- Code paths for bot takeover, AFK/disconnect kick, auto-play, surrender/quit, and grace/protection timers:
- Built-in opponent AI cheats (resource grants, speed multipliers, wipeout immunity, loadout asymmetry) & exact `ZERO_CHEAT` switches:

## 5. Trace Availability & Interface Traps
- **Trace Verdict:** (`traces_available` | `zero_trace_short` | `zero_trace_long_horizon`) + source/collection plan:
- Potential action-conflation, observation-aliasing, or step-boundary cooldown traps:
