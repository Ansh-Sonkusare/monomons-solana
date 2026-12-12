# Ranked tuning

Locked values, from the simulated ranked seasons. Cost cap stays 7.

| Rule | Before | Now |
|---|---|---|
| Tiers (Silver / Gold / Platinum / Diamond / Master) | 1,100 / 1,300 / 1,500 / 1,700 / 1,900 | 925 / 1,015 / 1,100 / 1,180 / 1,300 |
| Provisional games (K 40, then 20) | 20 | 10 |
| Decay floor (25 per week after the first idle week) | 1,700 | 1,180 |
| Queue buckets | 25, `rating / 100` | 6, `(rating - 800) / 100`, max 5 |
| Neighbour-bucket widen | 600 slots (~4 min) | 300 slots (~2 min) |
| Recent-opponent window (K 0 repeats) | 10 | 32 |
| Established gains over a provisional opponent | no-contest (K 0) | settles at half K, still zero-sum |
| Displayed tier | derived from rating | `tier_held`: rises at the line, falls only 25 below it |

The recent window stores the first 8 bytes of each opponent key (`[u64; 32]`), so three full queues still fit the 32 KB heap. A collision only skips one pairing.

## Measured effects (simulation)

- Season-3 tier shares: about 25 / 30 / 25 / 13 / 6 / 1 % (Bronze to Master).
- Provisional 10: Diamond+ players with fewer than 40 games fell from 35% to about 12%.
- Half K: removed the 80k-point per season pump from established to provisional accounts. Mean established rating 986 -> 1,000.
- Tier shield: tier changes per 50 games fell from about 5 to about 1.6.
- 6 buckets with a 120 s widen: abandoned queue sessions 2.1% -> 0.7%, p90 wait 242 s -> 128 s.
- Recent window 32: 48-account win-trading rings reaching the paid top 10 fell from 66% to 0%.

## Next

These thresholds are tuned to the simulated rating spread. After season 1, re-derive them from the live rating quantiles 25 / 55 / 80 / 93 / 99 (Silver through Master).
