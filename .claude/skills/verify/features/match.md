# Battle: 3v3 match (direct)

## Sub-features
- Create a match against an address with a bring of 3 to 6 free heroes (loaners allowed); the invited wallet sees an invitation and joins with its own bring. Cancel while open.
- Team selection: pick 3 (cost cap 7: 5★ 3, 4★ 2, 3★ 1), a reserve when the bring has 4 or more, and ban one of the foe's bring. "Suggest team" fills a valid choice. Lock in commits the hash; the teams reveal automatically once both locked.
- Stage on the crypt background: your and their active hero with HP, shield, energy and status chips, both benches (click a bench hero to switch), element chips ("Fire hits Wind: Super effective ×1.5", "Resisted ×0.75"), a combat log with "It's super effective!" lines, four ability slots, the chess clock.
- Each round: pick a move or a switch, press **Lock in** once. The reveal is sent by the app when both sides have committed (the payload and salt live in localStorage). A fainted active is replaced with **Send in**; when both fall at once the next Lock in must be a switch.
- **Claim timeout** appears once the opponent's commit or reveal window has passed. The program has no forfeit instruction, so a player forfeits by letting the clock run out.
- When Finished, **Close match** (direct) or **Settle ratings** (ranked) unlocks every hero; a ranked settle first calls `rate_match` and shows the rating change.

## How to get to it (user POV)
**Match** tab. Player A types B's address and presses **Create match**; B presses **Join with my bring**.

## Driving it with Playwright
`.mt-bring .mt-tile[data-hero][data-loaner]` toggles the bring; `[data-invite]`; pick panel `[data-phase="pick"]` with `.mt-card[data-hero]` (**Pick**, **Reserve**) and `.mt-tile.foe` (ban); stage `.stage.m3[data-phase]`; moves `.slot[data-move]`; bench `.bench.me .bench-tile`; status line `[data-status]`; result `[data-outcome="win|loss|draw"]`. See the "3v3 matches" block of `app/e2e/e2e.mjs`; both pages are driven concurrently.

Proof: `17-pick-*.png`, `18-direct-*.png` (stage, callout, faint, replace-rival, sent-in-rival, finished), `19-direct-result.png`. The direct match is lopsided on purpose (demo 101/201/301 against the rival's three 3★ loaners) so a rival hero always faints and the journey asserts the Send in path.

## Gotchas
- A match round is two transactions per side (commit, reveal), about 4 to 8 s locally; a full match is a few minutes.
- Locked heroes stay locked until `close_match`; if both players walk away, anyone can close it only once it is Finished.
- The journey ends with a timeout claim: the rival joins and never answers, and after about 5 minutes (775 slots) the demo player presses **Claim timeout** (`27-claim-timeout.png`, `28-timeout-won.png`).
- `FAST=1 ./drive.sh` skips summon, market, PvP and PvE to iterate on the arena sections on a fresh stack.

## Stakes

The create form has a **Stake in MONO** select: "Friendly · free" (stake 0, the default) or one of the five wager tables. The invite shows `[data-stake]`. On close a staked match pays the winner both stakes less min(rake_bps of the pot, rake_cap), 60% of the rake burned and 40% to the season vault; a draw refunds both; a friendly moves no MONO. The journey checks both on-chain through `RPC_URL`.
