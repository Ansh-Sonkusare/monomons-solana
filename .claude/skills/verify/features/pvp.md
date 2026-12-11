# Battle: PvP duel

## Sub-features
- Challenge (optional target address), cancel, accept; open challenges list.
- Battle stage: four ability slots (Basic, Skill, Burst, Guard) with locks (Skill shows its cooldown, Burst shows energy/cost), HP, shield and energy bars, status chips (Guarding, Stunned, Burning, ATK/DEF changes), a combat log inferred from state changes, a turn timer.
- KO settles the wager; `claim_timeout` after 150 slots (about 60 s).

## How to get to it (user POV)
**Arena** tab: pick a hero in "Choose a fighter", click **Challenge with <hero>**. The other player opens Arena, picks a hero, clicks **Accept**. The stage appears at the top of the page for both players.

## Driving it with Playwright
`.ar-pick[data-hero="<id>"]` picks a fighter. Stage: `.stage[data-battle="pvp"]`. Moves: `.slot[data-move="Basic|Skill|Burst|Guard"]` (disabled and `.locked` when unavailable). See the PvP block of `app/e2e/e2e.mjs`: both pages play Burst, else Skill, else Basic until the stage closes; the page that sent the last move shows `.ar-result` (Victory or Defeat).

Proof: `10-duel-result.png`; the battle account is closed and the winner's MONO rose by `2·wager − fee`.

## Gotchas
- PvP needs no randomness, so it fully works locally.
- The program emits no per-move event, so the log names the move by diffing state (Guard, Skill, Burst, else Basic).
- Both players need a registered record and MONO for the wager. `seed-v4.mjs <rpc> --duel` leaves a live duel (rival Oskar vs demo Brannoc) on a chain that has fixture heroes.
