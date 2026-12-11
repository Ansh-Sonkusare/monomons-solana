# Banner pull and reveal

## Sub-features
- Genesis banner: odds and remaining supply per tier, 10 MONO per pull.
- `pull` (burns MONO, commits a Switchboard randomness account), then `reveal` (rolls tier and stats).

## How to get to it (user POV)
**Banner** tab, click the pull button, wait for the reveal.

## Driving it with Playwright
Locally you can only check the banner renders with its odds and supply (`01-banner.png`). Pulling needs devnet: run the app with the default RPC and a funded burner, or `scripts/devnet/play.ts`.

## Gotchas
- Local pulls fail: the Switchboard randomness program and queue do not exist on the local validator. That is a known limit, not a regression.
