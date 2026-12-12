# Monomons v4 economy

> **Status of this report.** The simulation ran against the v4 build at `ba417e3`, before the economy was locked in code. Its findings drove the changes that landed afterwards. Where the two differ, the program and `scripts/localnet/v4.mjs` win, and the README's economy table lists the shipped numbers. What changed:
>
> - PvE no longer takes wagers. A win pays Stardust from a per-enemy reward, capped at 100 per wallet per 30 days, so the vault-drain finding (1) cannot occur. There are seven enemies, not one.
> - Hero 204 is nerfed as recommended (finding 2).
> - The market fee goes to the season vault (change 10). Wager rake is 60% burned and 40% to the season vault, by five wager tables. The arena vault no longer exists.
> - A second, premium banner exists (12 MONO, 1.2% five-star). Stardust, `claim_missions`, `fuse` and cosmetics are implemented. Moon Card, season pass and top-up tiers are not in the capstone build.
> - The pull price stays at 10 MONO. The price and deck-size recommendations (changes 5 and 6) were not applied.


The numbers behind the v4 economy: summon odds, balance, the PvE vault, MONO supply, income and card prices. It also lists the parameter changes this report recommends.

Every number carries one of three labels:

- **measured**: output of the simulator, which calls the program's own pure functions.
- **derived**: arithmetic on measured numbers or on program constants.
- **assumed**: an input chosen for this report. Change it and the result changes.

The v3 build (`programs/monomons`, the old devnet target) is covered in the appendix.

## Reproduce

```sh
cd sim
cargo run --release --bin v4    # this report (sections 1-6), seed 42
cargo run --release             # v3 appendix, seed 42
```

- `sim/src/bin/v4.rs` depends on the `monomons-v4` crate, pinned to `monomons-v4-merge` commit `ba417e3` (`sim/Cargo.toml`). The pin is a `file://` git URL, so the run needs that checkout on this machine.
- The simulator calls the crate's own code: `gacha::draw` / `draw_many` (pity and deck fallback), `constellation::effective_stats` / `effective_kit`, `combat` (`new_duel`, `act`, `enemy_move`, `winner`), `arena::resolve_turn`, `validate_hero` and `bps_of`. It reimplements none of the rules.
- Output is deterministic: two runs with seed 42 are byte-identical. A run costs about 70 s of CPU on one thread; wall time is longer on a loaded machine.
- MONO supply is checked after every pull, trade, wager and PvE battle, in every scenario. The invariants are `supply = granted + bought - burned`, `supply = wallets + vaults + escrow + treasury MONO`, and `USDC spent = USDC at the treasury`. A broken invariant aborts the run. None broke.

## The demo-day table

| Question | Today (v4 `ba417e3` + `scripts/localnet/v4.mjs`) | With the recommendations | Label |
|---|---|---|---|
| Do the summon odds match the design? | 5★ every 62.1 pulls (design 62.3), featured every 93.4 (93.4), longest 5★ gap 87 (hard pity 90) | unchanged | measured, 1M pulls |
| What does a featured 5★ cost? | mean 93 USDC, p90 155, worst case 180 | 18 MONO a pull: mean 168, worst case 324 (162 for any 5★, Genshin-like) | measured pulls × derived price |
| Is one hero or team dominant? | Yes: hero 204 is in all 25 of the top 25 3v3 teams; its teams score 75% | 204 nerfed (no skill heal, burst heal 15, HP 120): in 14 of the top 25, scoring 64% | measured, 269,880 matches per variant |
| Does PvE drain the vault? | Yes: enemy 901 at reward_bps 5,000 loses to 14 of 16 heroes; sharp players take the vault to 0 and 64,701 wins get short-paid | Odds-scaled payout table, priced on the upper 95% bound, with a 5% vault cap: sharp players find no +EV fight (0 played); every other player gives the house 7.7-9.4% | measured, 100k battles per row |
| USDC per 3-week banner per 1,000 players | 200 (6% payers); the 704-card deck sells out every cycle | 3,665 at 6% payers (2,114 at 3%, 5,629 at 10%) | measured ledger, assumed behaviour |
| Does MONO supply balance? | Holds in every step of every scenario | Holds | measured (assertions) |
| Card prices | 3★ fall 20% a month (2,000+ duplicates listed); 5★ hit the summon-cost ceiling within 4 months | 3★ +3% a month with a fuse sink; 4★ +6% a month; 5★ capped at summon cost (+20% once, then flat) | assumed model, measured flows |

## Findings, in demo-risk order

1. **PvE vault drain (embarrassing, and live in today's tests).**
   - Enemy 901 (`reward_bps` 5,000, all rarities allowed) loses to every 5★ and 4★ about 100% of the time, measured (4a).
   - A player with any of those heroes earns +5 MONO per 10 MONO wagered.
   - Over 100k battles, even ordinary players short-pay 7,800-9,300 wins (4e). Sharp players, who fight only +EV battles, keep the vault at 0 (6a, rows A).
   - The enemy's move already comes from SlotHashes after the player commits, so tighter randomness does not fix this. The exploit is matchup choice, not peeking.
2. **Hero 204 (Oskar Venn) dominates 3v3.**
   - Its teams average 75.3% and fill all 25 of the top 25 teams (section 3). Setting every hero to the same element (neutral elements) makes it stronger (81.6%), so the element chart is not the cause.
   - No single kit change fixes it (3b).
   - Removing the skill's Heal 10, halving the burst heal to 15 and cutting HP to 120 together bring it to 64.3% and 14 of the top 25. That still leaves it the strongest 4★, but it is no longer mandatory.
3. **Rarity decides 1v1.**
   - With both heroes at C0, a 5★ challenger beats a 3★ 100% of the time and a 4★ 87.5% of the time.
   - Hero 303 wins 0 of 30 duels, and 306 wins 6.7%.
   - In mirror matches, the challenger wins 13 of 16 (moving first wins speed ties).
   - This is acceptable for a gacha, but don't demo a 3★ against a 5★ as if it were a fair fight.
4. **Income is capped by the deck, not by players.**
   - A banner can never take in more than cards × pull price: 704 × 1 USDC = 704 USDC.
   - The 100 MONO starter grants and leftover MONO fill much of the deck, so payers get only part of it. Measured result: 200 USDC a cycle at 6% payers, with the deck sold out in 6 of 6 cycles.
   - That reproduces the "200 USDC per banner" the user saw. Neither payer % nor products help until the deck is bigger.
5. **Bonus MONO competes with paid MONO for the same deck.**
   - With a ×4 deck at 18 MONO a pull, adding products lowers income from 3,050 to 2,388 USDC a cycle (6b).
   - The Moon Card and first-purchase bonuses mint MONO that buys pulls a payer would otherwise have bought.
   - Products pay only when the deck has spare capacity, which is why the recommended deck is ×8.
6. **Card supply is lopsided.**
   - Each month, ranked players ascend 436 3★ duplicates, and everyone else lists another 3,233 (measured, 6b recommended plan).
   - Assumed demand takes about 383 of those, so 3★ prices collapse without a sink.
   - The 5★ rate is fixed in `gacha` (1.6% with pity). Only 23 5★ duplicates reach the market a month, so 5★ trade at the summon-cost ceiling.
7. **The supply invariant holds everywhere.** That covers grants, first-purchase and Moon Card bonuses, `buy_mono`, pull burns, season-pass burns, market fees, wager rake, PvE escrow and payouts.

## 1. Summons (measured)

Banner 1 from `scripts/localnet/v4.mjs` has 704 cards: 44 5★, 180 4★ and 480 3★. A pull costs 10 MONO, and 1 MONO costs 0.10 USDC.

| Measure | Measured | Design (DESIGN-v4 §5) |
|---|---|---|
| 5★ rate / pulls per 5★ | 1.6% / 62.1 | 1.61% / 62.3 |
| Longest gap between 5★ | 87 | 90 (hard pity) |
| 4★-or-better rate / longest gap | 12.4% / 10 | 13% / 10 |
| Featured share of 5★ / pulls per featured | 66.5% / 93.4 | 66.7% / 93.4 |

The cost of the featured 5★ comes from 20,000 players, each pulling single pulls from an unlimited deck.

| Goal | Mean pulls | p90 | Max | USDC at 10 MONO (today) | USDC at 18 MONO (recommended, derived) |
|---|---|---|---|---|---|
| Featured at C0 | 93.3 | 155 | 168 | 93 | 168 |
| Featured at C1 | 186.6 | 264 | 324 | 187 | 336 |
| Featured at C6 | 655.4 | 801 | 1,092 | 655 | 1,180 |

The deck sell-out test runs 1,000 decks, each pulled by 50 players with their own pity.

- **Seeded deck:** 3★ sell out first, at pull 534. From then on, a 5★ lands every 4.2 pulls, and 40% of the last 100 pulls are 5★.
- **Recommended deck** (7/2/1/1, 15/15/15/14/14/14, 101 ×6: the effective draw rates): 3★ last until pull 680, and 5★ make up 7.4% of the last 100 pulls.
- Pity never pinned at 90 in either deck.

**Recommendation:** use the recommended mix for every banner, so the end of a deck isn't a 5★ fire sale.

## 2. 1v1 duels (measured, PvP `take_turn`)

Challenger win rate by rarity, both Greedy, both C0:

| Challenger \ Accepter | 3★ | 4★ | 5★ |
|---|---|---|---|
| 3★ | 50.0% | 2.8% | 4.2% |
| 4★ | 97.2% | 50.0% | 16.7% |
| 5★ | 100.0% | 87.5% | 50.0% |

- **Constellations:** C6 against the C0 field moves a hero by 0 to 23 percentage points. For example, 201 goes from 60% to 73%, and 302 from 37% to 60%.
- **Policies:** Greedy (Burst, else Skill, else Basic) beats Naive 67.9% of the time and Random 62.1%. There is no dominant move beyond "use your abilities".
- **First mover:** a mirror match goes to the challenger 13 times out of 16. Between different heroes of the same rarity, the faster one wins only 30.6% of 72 duels, so speed is not dominant.

## 3. Arena 3v3 (measured, `arena::resolve_turn`)

The tournament covers all 520 teams under the cost cap of 7 (5★ = 3, 4★ = 2, 3★ = 1). Each team plays every other team from both sides, so 269,880 matches. Elements are assumed from the roster.

| | Today | 204 nerfed (recommended) |
|---|---|---|
| Teams with 204: mean score | 75.3% | 64.3% |
| 204's share of the top 25 teams | 25/25 | 14/25 |
| Best team | 204 + 205 + 206 (91.7%) | 101 + 204 + 205 (85.5%) |
| Best other 4★ (mean) | 55.6% | 55.5% |

The worst team scores 0.4% (301 + 303 + 306, all 3★). Constellations matter a lot in 3v3: the team 101 + 201 + 302 goes from 59.3% at C0 to 84.4% at C6.

## 4. PvE today (measured)

Enemy 901 is the only v4 enemy. It allows every rarity, pays `reward_bps` 5,000, and takes wagers of 1-10 MONO.

- 14 of 16 heroes beat it about 100% of the time.
- Only 303 (0%), 306 (0-6%) and 305 (31%) lose to it, so for everyone else the vault's edge is -50%.
- Single-`reward_bps` gated enemies (4c) can be made safe only by pricing them against the best allowed hero. Most heroes then win 0-1% (4d), and no enemy works for the 5★ gate. That is not playable.

## 5. Money with today's parameters (measured ledger)

This section uses the design's assumptions for 1,000 monthly players: 150 new a month, and spend of 3,140 USDC a month (conservative) or 12,800 (optimistic).

- With banner 1 alone, the deck sells out in month 1. Income is 3,140 USDC once and then 0.
- If a fresh copy of the deck opens whenever one sells out, income is 3,140 (conservative) or 12,800 (optimistic) USDC a month. In month 1, that is 14 to 28 decks.
- The market fee is 4,500 MONO a month, from the assumed 600 trades at 150 MONO. The wager rake is about 17,900 MONO a month into the arena vault.

## 6. Retune

### 6a. PvE drain-proofing (measured, 100k battles per row)

Setup:

- Each battle wagers 50 MONO, and the vault starts with 10,000 MONO (assumed).
- Options A and B use enemy 901 alone. Options C to F use a pool of 901 plus C0 copies of 102, 104 and 204.
- The payout table is priced on one Monte Carlo estimate, and battles are played on a second, independent estimate, so table error is part of the test.

Player types:

- **Greedy** uses abilities whenever it can.
- **Best** takes the best of three policies for each matchup. That is a lower bound on optimal play.
- **Sharp** plays like Best but fights only matchups that are +EV for it.

Constellation levels are an assumed mix (C0 60% down to C6 2%), or all at C6.

| Option | Greedy (mix): edge, short-paid | Best (mix) | Sharp (mix) | Sharp (all C6) | Verdict |
|---|---|---|---|---|---|
| A. Status quo: flat 5,000 (the enemy roll already uses SlotHashes after the commit) | -4.7%, 9,009 | -4.4%, 8,455 | -49.3%, 64,701; vault 0 | -48.6%, 63,527 | drains |
| B. A + payout capped at 5% of the vault | -3.9%, 30,419 | -4.0%, 31,417 | -49.4%, 65,312; vault 0 | -48.6% | still drains (vault pinned near 0) |
| C. Odds-scaled `reward_bps` per (enemy, hero, constellation), 7.5% edge, refused outside a 15-85% win rate | +4.3%, 0 | +4.0%, 0 | -3.0% over 6,929 battles | -2.2% | sharp players live off table noise |
| D. C + 5% vault cap | +3.8%, 0 | +4.6%, 0 | -3.0% | -1.3% | same leak |
| **E. C priced on the upper 95% bound of each win rate + 5% vault cap (recommended)** | **+7.7%, 0** | **+9.3%, 0** | **0 battles: nothing is +EV** | **0 battles** | **drain-proof** |
| F. Stress test of E: every player wins 5 points more than the table says | -2.7% owed, 1,127 short-paid | -3.1% owed | -4.8% owed | -12.2% owed | the 5% cap holds the vault above 700 MONO, but the edge is gone |

The edge is the vault's gain over MONO wagered, computed as owed before any cap. "Short-paid" counts wins whose reward the vault could not pay in full.

What this means:

- **Per-player daily wager caps** only slow the drain. At option A's 50% sharp edge, 1,000 sharp players × 200 MONO a day = 100,000 MONO a day (derived).
- **Option E is the smallest fix that works.** It is one table per enemy, read in `start_pve`, plus a one-line cap in `settle_pve`. Without the cap, option C still beats the sharp-player test on the edge sign, but the cap is what bounds a bad table (F).
- **The table must be accurate to about 2 percentage points.** F shows that a 5-point error turns the house edge negative. Price it on at least 10,000 battles per cell (±1 point), and re-price it whenever a hero's kit or constellation bonus changes.
- **Coverage is a gap.** With this 4-enemy pool, 65 of the 112 (hero, constellation) pairs have no payable fight (every enemy is outside a 15-85% win rate for them). Ship 6-8 enemies spanning strength, so every hero has at least one.

### 6b. Income per 3-week banner per 1,000 monthly players (measured ledger, assumed behaviour)

Assumptions (all assumed):

- **Players:** 1,000, with 100 replaced by new players each cycle. Each new player gets the 100 MONO grant.
- **Payer segments:** payers split 60% light (Moon Card only), 30% chasers and 10% whales.
  - Half of the chasers chase one featured copy each banner, on a 100 USDC budget.
  - Whales chase 3 featured copies each banner, on a 500 USDC budget.
- **Spending:** everyone pulls with all the MONO they hold. Pity is per banner (`["pity", banner, player]`), so it resets every banner.
- **Moon Card:** 5 USDC for 300 MONO over 30 days, of which 50 MONO is bought and 250 is bonus.
- **Top-ups:** tiers of 5, 10, 30, 50 and 100 USDC. The first purchase of each tier is doubled.
- **Season pass:** 500 MONO for 2 cycles, burned. A third of payers buy it.

| Plan | Payers | MONO / pull | Deck | Products | USDC / cycle | Decks sold out | Worst case, any 5★ / featured |
|---|---|---|---|---|---|---|---|
| Today | 3% / 6% / 10% | 10 | 704 | no | 100 / 200 / 283 | 6/6 each | 90 / 180 USDC |
| + deck ×4 | 6% | 10 | 2,816 | no | 983 | 6/6 | 90 / 180 |
| + deck ×4, 18 MONO a pull | 6% | 18 | 2,816 | no | 3,050 | 6/6 | 162 / 324 |
| + products | 6% | 18 | 2,816 | yes | 2,388 | 6/6 | 162 / 324 |
| **Recommended: deck ×8, 18 MONO a pull, products** | **3% / 6% / 10%** | 18 | 5,632 | yes | **2,114 / 3,665 / 5,629** | 1/6, 1/6, 2/6 | 162 / 324 |

Where the MONO goes in the recommended plan at 6% payers, per cycle (measured):

- **Sources:** 36,651 MONO bought (3,665 USDC) and 16,671 MONO of bonuses. New players' starter grants come on top.
- **Sinks:** 69,918 MONO burned on pulls and 5,083 MONO on season passes.
- **Transfers:** the market fee to the season vault, and the wager rake to the arena vault.

Every USDC goes to `config.treasury`, through `buy_mono` and the Moon Card. Nothing else touches USDC.

Feasibility of the 3,000 USDC target:

- **3,000 USDC a cycle is reached at 6% payers.** At 3% it is not reached: 2,114 measured. Hitting 3,000 at 3% needs about 100 USDC per payer per cycle (derived: 30 payers × 100).
- **Treat these figures as ±25%.** Six whales supply most of the income, so the result depends on about 6 people. An earlier run of the same plan with a different random stream gave 4,540 at 6%.
- **Other levers** (not simulated): cosmetics sold in MONO, and a second limited banner running alongside the first. Both add sinks without adding cards.

### 6c. Card prices (assumed model fed by measured flows)

Price model (assumed):

- Each month, a rarity's price moves by (buy flow / sell flow)^½.
- The move is capped at ±20% a month.
- The price can't exceed the summon-cost anchor (derived from the rates: 21 / 138 / 1,118 MONO for 3★ / 4★ / 5★ at 18 MONO a pull), because a buyer can summon instead.

Inputs:

- **Sell flow:** duplicates listed (measured in 6b).
- **Buy flow (assumed):**
  - 143 new players a month, wanting 1 / 1.5 / 0.3 copies (3★ / 4★ / 5★).
  - 400 ranked players, buying 0.6 / 0.4 / 0.05 copies a month to ascend.
- **Launch price:** half the anchor (assumed).

| Rarity | Listed / month | Ascended / month | Buy / month | Monthly move | Change needed for +3% a month |
|---|---|---|---|---|---|
| 3★ | 3,233 | 436 | 383 | -20% | sink 2,872 copies a month |
| 4★ | 332 | 91 | 374 | +6.2% | 21 more listed a month |
| 5★ | 23 | 7 | 63 | +20% | 36 more listed a month |

Trajectory with the recommended fuse sink. Index = price / launch price.

| Month | 3★ | 4★ | 5★ (launch at 80% of anchor) |
|---|---|---|---|
| 0 | 11 MONO (1.00) | 69 (1.00) | 894 (1.00) |
| 2 | 11 (1.06) | 78 (1.13) | 1,118 (1.25, at the ceiling) |
| 6 | 13 (1.19) | 99 (1.43) | 1,118 (1.25) |
| 12 | 15 (1.43) | 138 (2.00, at the ceiling) | 1,118 (1.25) |

Without a sink, 3★ fall to 7% of their launch price by month 12. 5★ double in 4 months, rising 20% a month, then sit at the ceiling.

What is and isn't feasible:

- **3★ +2-5% a month: feasible** with a fuse sink.
- **4★: roughly feasible** at +6% a month, then flat at the ceiling from month 12.
- **5★ "cheap at launch, +2-5% a month": not feasible** with a fixed 1.6% 5★ rate and assumed demand of 63 copies a month against 23 listed. Either launch near the anchor and accept a single +20% step, or raise the 5★ supply, which needs a program change to the rates in `gacha`.
- **The trajectory comes from the assumed demand.** The measured part is the listing flow. What holds regardless of demand: the summon cost caps every card's price while a banner is open, so a price spike can never exceed 2× the launch price.

### Market fee and the season vault

- The 5% market fee is paid in MONO to a season vault, not to the admin. It is a transfer, not a burn, so supply is unchanged.
- At the 6c month-1 prices, the trade volume is 53,000 MONO a month (derived: 383 3★ × 11 + 332 4★ × 74 + 23 5★ × 1,073). The fee is about 2,700 MONO a month per 1,000 players.
- At season end, the vault pays ranked rewards in MONO. That recycles MONO rather than minting it.
- The arena vault (wager rake plus PvE edge) is separate. With option E, it only grows.

## Recommended parameters and the program changes each needs

| # | Change | Before → after (measured unless marked) | Where | Kind |
|---|---|---|---|---|
| 1 | Odds-scaled PvE payout | sharp drain to 0 → no +EV fight; house edge +7.7-9.4% | New PDA `["pve_odds", enemy, hero_id]` holding `[u16; 7]` `reward_bps` per constellation (0 = refused) + admin `set_pve_odds`. `start_pve` reads it for `hero.hero_id` / `hero.constellation`, rejects 0, and stores the bps in `Battle`. `Enemy.reward_bps` becomes unused. | instruction + account |
| 2 | PvE payout cap of 5% of the vault | bounds a mispriced table (6a F: vault stays above 700 MONO) | `settle_pve`: `reward = min(bps_of(wager, bps), vault * 500 / 10_000)` | instruction (one line) |
| 3 | 6-8 enemies spanning strength | 65 of 112 (hero, constellation) pairs have no fight → every hero covered | seed script (`create_enemy`) | seed only |
| 4 | Nerf hero 204: no skill Heal 10, burst Heal 15, HP 120 | 75.3% → 64.3% team score; 25/25 → 14/25 of the top 25 | seed script (heroes are frozen on-chain: reseed) | seed only |
| 5 | Pull price 10 → 18 MONO | worst-case 5★ 90 → 162 USDC; featured 180 → 324 | `BannerInput.price` | seed only |
| 6 | Deck ×8 per 1,000 monthly players (5,632 cards, recommended mix), a new banner every 3 weeks | 200 → 3,665 USDC a cycle at 6% payers | `BannerInput` slots and `start_ts` / `end_ts` | seed only |
| 7 | Top-up tiers with first-purchase double | part of the 3,665 | `buy_mono(tier)`; `Player.topup_tiers_used: u8` bitmask; bonus minted to the player | instruction + account field |
| 8 | Moon Card: 5 USDC for 300 MONO over 30 days | part of the 3,665 | `buy_moon_card` (USDC to treasury, 50 MONO now) + `claim_moon_card` (10 MONO a day); PDA `["moon", player]` with `start_ts` and `claimed` | 2 instructions + account |
| 9 | Season pass, 500 MONO, burned | 5,083 MONO burned a cycle | `buy_season_pass`; PDA `["pass", season, player]` | instruction + account |
| 10 | Market fee to the season vault | about 2,700 MONO a month per 1,000 players (derived) | `buy`: fee destination `["season_vault"]` token account (on `v4-mono`, the fee goes to a treasury MONO account); admin `pay_season_rewards` from it | instruction + account |
| 11 | Fuse sink for 3★/4★ duplicates (burns copies, pays Stardust for cosmetics, **never MONO**) | 3★ -20% → +3% a month (assumed model) | `fuse(rarity, n)` closes `n` duplicate `Character`s and bumps `slot.burned`; `Player.stardust` | instruction + account field |
| 12 | Banner deck mix 7/2/1/1, 15/15/15/14/14/14, 101 ×6 | 5★ share of the last 100 pulls 40% → 7% | `BannerInput` slots | seed only |

Changes 1, 2 and 4 matter for the demo. The rest are the income and market roadmap.

## Appendix: v3 (`programs/monomons`, commit `1b7afbe`)

Run with `cargo run --release` in `sim/`. All results are measured; seed 42.

- **Odds:** 1M rolls land within 1.1 sd of 70/20/8/2. Stat rolls stay inside their ranges.
- **Cost of a first character:** a first Legendary takes 49.9 pulls (49.89 USDC, or 40.75 after the grant).
- **Banner sell-out:** the 1,000-card Genesis banner sells out with 11.6 lower-tier and 8.3 higher-tier fallbacks per banner. 66% of banners mint a Legendary in their last 100 pulls.
- **PvP:** every tier beats the tier below it 99.5-100% of the time. The first mover wins 55-58% of same-tier duels, and 100% of mirror matches. The exact-solver policy matches Greedy 100% of the time, and Guard is never optimal.
- **PvE:** the deployed `reward_bps` give the vault +0.2% to +6.8% against optimal play. Because stats are rolled and public, each enemy's best characters win 100% of the time. Sharp players drain the vault to 0 in every configuration (1.85M MONO short-paid over 100k battles). The flat recommended `reward_bps` (9,982 / 6,922 / 7,393 / 7,157) restore 7.5% on average, but they can't stop sharp play.
- **Money:** the Genesis banner alone earns 196 USDC at launch and then about 0. That is the original "200 USDC per banner" figure.
