# Summon (banner 1)

## Sub-features
- Deck: every hero on the banner with its remaining stock ("30 / 30"), featured hero marked.
- Pity counters, x1/x10 pull and reveal land in the next step.

## How to get to it (user POV)
**Summon** tab.

## Driving it with Playwright
`.sm-row` has one row per banner slot (16 after seeding), `data-hero` is the hero id. Screenshot `01-summon.png`.

## Gotchas
- Pull and reveal need a Switchboard randomness account (the v4 program only accepts Switchboard-owned accounts) or the SlotHashes source being ported on branch `devnet-rng`. Neither exists on a local validator, so locally pull is blocked by design, not a regression.
