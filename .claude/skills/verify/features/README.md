# Monomons feature map

One file per user-facing feature of the web app (`app/`, v4). Each says how a player reaches it, how to drive it with Playwright (`app/e2e/e2e.mjs` style) and what end state proves it. The stack seeds two players: **demo** (6 heroes) and **rival** (3 heroes), both registered, with 100 MONO the seed bought for them out of 1,000 test USDC (990 left). Their keys come from `scripts/localnet/seed-v4.mjs`; the app loads them when `localStorage["monomons-wallet"]` is `demo` or `rival`. `../drive.sh` covers every row marked yes.

| Feature | File | Local? |
|---|---|---|
| Wallet: buy MONO | [wallet.md](wallet.md) | yes |
| Collection (hero cards with kits) and marketplace | [marketplace.md](marketplace.md) | yes |
| Summon: banner stock, pity, summon, reveal | [banner.md](banner.md) | stock, pity and pending yes; summon and reveal need SlotHashes in v4 |
| Battle: PvP duel | [pvp.md](pvp.md) | yes |
| Battle: PvE | [pve.md](pve.md) | start and timeout only; rounds need an oracle |
| 3v3 match: create, join, pick, ban, lock in, switch, timeout | [match.md](match.md) | yes |
| Ranked: profile, queue, ladder, rating | [ranked.md](ranked.md) | yes |
| Collection: ascension, loaner badges | [ascension.md](ascension.md) | yes |
