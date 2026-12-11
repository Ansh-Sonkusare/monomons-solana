# Arena PvE fight

## Sub-features
- Enemy table with tier caps (Slime: Common only, etc.), `start_pve` with a wager.
- Per-turn commit and resolve with Switchboard randomness; `claim_timeout`.

## How to get to it (user POV)
**Arena** tab, pick a card, click **Fight** on an enemy row.

## Driving it with Playwright
`card(a, "Common").click()`, then `a.locator("tr").filter({ hasText: "Slime" }).getByRole("button", { name: "Fight" })`. A higher-tier card shows **Tier too high** on that row.

Proof locally: `09-pve-battle.png` shows "PvE vs Slime"; after about a minute **Claim timeout** appears and settles it as Defeat (`11-pve-settled.png`).

## Gotchas
- A local validator has no Switchboard, so a PvE round cannot be committed or resolved locally. Only start, tier cap and timeout can be proven here; prove rounds on devnet.
