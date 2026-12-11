# Battle: PvE

## Sub-features
- Four seeded enemies (Slime, Fox Spirit, Stone Golem, Wyrm) with a rarity cap, wager range and reward percentage (paid from the arena vault).
- `start_pve` locks the hero and escrows the wager; each round is `commit_pve_turn` then `resolve_pve_turn` (the enemy's move comes from randomness).

## How to get to it (user POV)
**Arena** tab, pick a hero, click **Fight** on an enemy row.

## Driving it with Playwright
`.ar-enemy[data-enemy="1"]` then **Fight**; stage `.stage[data-battle="pve"]`. Locally the journey clicks Basic, asserts the "no Switchboard oracle" message, then **Claim timeout** once the 150-slot deadline passes.

## Gotchas
- A round cannot complete locally (needs Switchboard or the SlotHashes source). Starting a fight and timing out work.
- Rarity caps: Slime up to 3★, Fox Spirit up to 4★, Golem and Wyrm up to 5★; a stronger hero shows "Too strong".
