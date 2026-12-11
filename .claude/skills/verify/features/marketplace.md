# Collection and marketplace

## Sub-features
- Your heroes as cards: art, stars, base stats, the three ability slots (Basic, Skill with cooldown, Burst with energy cost) and the copy's serial ("#3 of 30").
- `list` at a MONO price, `cancel` a listing, `buy` another player's listing (5% fee, paid in MONO to the admin's MONO account). The UI shows no USDC.

## How to get to it (user POV)
**Collection** tab. Your cards are in the first `.gx-panel`; the marketplace is the second.

## Driving it with Playwright
Cards are `.tcg[data-hero="<id>"]` (ids from DESIGN-v4 section 4: 101 Seravine, 103 Ilyth, 201 Brannoc, 301 Emberpup, 305 Puddlewisp). Seller (demo): `getByLabel("Price in MONO").fill("5")`, then **List**; **Cancel listing** to withdraw. Buyer (rival): the same card id in the second panel, then **Buy**.

Proof: after Buy, hero 103 appears in rival's first panel; on chain the character's `owner` is rival, the listing account is closed, demo gained 4.75 MONO and the admin's MONO account 0.25 (MONO supply unchanged).

## Gotchas
- Owned heroes come from preloaded `Character` accounts (`scripts/localnet/fixtures-v4.mjs`); reveal cannot mint them on a plain local validator. Their `serial` does not count in the banner's `minted`.
- A character in a battle cannot be listed (`AlreadyInBattle`).
