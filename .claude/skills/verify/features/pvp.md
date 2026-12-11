# Arena PvP duel

## Sub-features
- Targeted challenge (opponent address) and cancel; open challenge; accept.
- Turns: Attack, Guard, Special (once per battle); KO settles the wager; `claim_timeout` after 150 slots.

## How to get to it (user POV)
**Arena** tab, pick your card, optionally paste an opponent address, click **Challenge with <Tier>**. The other player opens Arena, picks a card, clicks **Accept**.

## Driving it with Playwright
See the PvP block of `app/e2e/e2e.mjs`: both pages reload each loop, whoever shows an **Attack** button moves, until `.notice` reads Victory or Defeat.

Proof: `08-pvp-result.png` shows Victory/Defeat; the battle account is closed and the winner's MONO rose by `2·wager − fee`.

## Gotchas
- PvP needs no randomness, so it fully works locally.
- Both players need a registered record and MONO for the wager.
