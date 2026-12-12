# Ranked: queue, ladder, rating

## Sub-features
- Season banner (id, dates, days left), your tier emblem (Bronze to Master), rating, peak, W/L/D, provisional status, distance to the next tier.
- **Create ranked profile** (once per season), then **Join ranked queue** with a bring. A second player in the same rating bucket who is not a recent opponent is paired on the spot (the client ports `ranked::partner` and passes the opponent profile and match account); otherwise the player waits ("In the queue") and may **Leave queue**.
- The ladder (top 25 of the on-chain leaderboard) with each row's emblem; your row is highlighted.
- A live ranked match is played in the Match tab, then **Settle ratings** (`rate_match`, then `close_match`).

## How to get to it (user POV)
**Ranked** tab.

## Driving it with Playwright
`[data-ranked-profile]`, `[data-rating]`, `[data-queued]`, `[data-ladder] tr[data-you="true"]`; buttons **Create ranked profile**, **Join ranked queue (bucket N)**, **Leave queue**. See the "ranked" block of `app/e2e/e2e.mjs`. Proof: `20-ranked-new.png`, `21-queued.png`, `23-ranked-result.png`, `24-ladder-demo.png`.

## Gotchas
- The first rated game of two fresh players moves ratings by 20 (K 40 while provisional); the two ratings always sum to 2000 locally.
- Neighbour-bucket pairing after a wait (600 slots) needs someone to call `pair_queue`; the app has no crank, so two players in different buckets wait. Same-bucket pairing is instant.
- A repeat opponent (within the last 10 games) counts the game but moves no rating.
