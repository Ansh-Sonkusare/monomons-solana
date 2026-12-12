# Summon (banner 1)

## Sub-features
- Banner stock: every hero with its remaining copies, grouped by rarity, featured hero marked.
- Pity: 5★ and 4★ counters against the soft and hard thresholds, next-summon chance, the 50/50 guarantee flag.
- `Summon ×1` / `Summon ×10`, then the card-flip reveal overlay (`[role=dialog][aria-label="Summon result"]`, cards `.flip`, `data-flipped`).
- A pending summon (`[data-pending]`) with Reveal and Give up; the summon buttons hide while one is pending.

## How to get to it (user POV)
**Summon** tab.

## Driving it with Playwright
Demo has pity 5★ 58/90 and `data-guaranteed="true"`. Rival has an in-flight 10-summon (`[data-pending]`). `.sm-row[data-hero]` is one row per deck slot (16). Buttons are named `Summon ×1 for 10 MONO` and `Summon ×10 for 100 MONO`; match `/^Summon ×1 for/` (a bare `/^Summon ×1/` also matches ×10).

## Gotchas
- Summon and Reveal need randomness the v4 program only reads from a Switchboard-owned account. A plain local validator has none, so clicking Summon fails with "This chain has no Switchboard oracle" (asserted in the journey; the app logs it with console.error, which e2e.mjs ignores for that message). The flip overlay is therefore not exercised locally; check it on devnet or after the SlotHashes source lands.
- Rival's pending summon is a fixture: a Pull account, a Pity with `in_flight`, and an unrevealed Switchboard-owned randomness account (`fixtures-v4.mjs`). Banner `pending` is not bumped for it.

## Stardust and the premium banner

- Summon has a **Main banner / Premium banner** switch. The premium banner (id 2) costs 12 MONO, has its own pity (5★ meter `n / 70`) and no Stardust buttons, since it is MONO only.
- The **Stardust** panel under the pity panel shows the balance (`[data-stardust]`) and **Claim missions** (200 Stardust once per 30-day period; then the button reads "Missions claimed this month").
- The main banner adds `✧ ×1 for 10 Stardust` and `✧ ×10 for 100 Stardust` (aria-label `Summon ×N for M Stardust`). A Stardust summon leaves the MONO balance unchanged.
