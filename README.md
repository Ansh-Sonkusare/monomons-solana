# Monomons

Play on devnet: https://monomons-rho.vercel.app

Monomons is a hero-collecting game on Solana where players own what they pull. Every banner is a deck with a fixed supply per hero, a pull draws from the cards left in that deck, and a hero changes hands only through the program's own market. Heroes fight in on-chain 3v3 matches that use commit-reveal moves, and a ranked ladder rates the results with integer Elo.

This is version 4, the final build for the Turbin3 Q4 2026 Builders Cohort capstone (Collectibles track). Version 3 was the Assignment 2 program and stays on its own branch.

| Thing | Value |
|---|---|
| Program ID (devnet) | [`JAQCdpdYMFwXgSZGAmd52986gNteKSPVzJGg5JuxMcsu`](https://explorer.solana.com/address/JAQCdpdYMFwXgSZGAmd52986gNteKSPVzJGg5JuxMcsu?cluster=devnet) |
| Instructions | 46 |
| Account types | 18 |
| Errors | 95 |
| Events | 4 |
| Tests | 221 LiteSVM tests, plus a 26-test black-box suite that runs against any cluster |
| Randomness | The SlotHashes sysvar. No oracle. |
| Currency | MONO. USDC only buys MONO. Stardust is a free counter that cannot be transferred. |

Contents: [Architecture](#architecture), [Specification](#specification), [Randomness trust model](#randomness-trust-model), [Economy](#economy), [Ranked league result](#ranked-league-result), [Build and test](#build-and-test), [Devnet test suite](#devnet-test-suite), [Deployment](#deployment), [Known limits](#known-limits).

## Architecture

All game rules live in one Anchor program, `programs/monomons-v4`. The React app in `app/` builds transactions, the player's wallet signs them, and anyone can call the permissionless steps (reveal, timeouts, rating, close).

### Accounts and PDAs

Every account is a program-derived address. The arrows show which accounts an instruction reads or creates from another.

```mermaid
flowchart LR
  Config["Config<br/>seed: config"]
  MonoMint["MONO mint<br/>seed: mono_mint"]
  Vault["Season vault<br/>seed: season_vault"]
  Hero["HeroDef<br/>seed: hero, id"]
  Banner["Banner (the deck)<br/>seed: banner, id"]
  Pity["Pity<br/>seed: pity, banner, player"]
  Pull["Pull<br/>seed: pull, key"]
  Char["Character<br/>seed: character, pull, i"]
  Loaner["Loaner Character<br/>seed: loaner, player, i"]
  Player["Player<br/>seed: player, wallet"]
  Listing["Listing<br/>seed: listing, character"]
  Enemy["Enemy<br/>seed: enemy, id"]
  Battle["Battle (PvE)<br/>seed: battle, character"]
  Match["Match (3v3)<br/>seed: match, creator, nonce"]
  Escrow["Match escrow<br/>seed: match_escrow, match"]
  Season["Season and Leaderboard<br/>seed: season, id"]
  Profile["RankedProfile<br/>seed: rank, season, wallet"]
  Queue["Queue<br/>seed: queue, season, bucket"]

  Config --> MonoMint
  Config --> Vault
  Hero -->|frozen when listed in a banner| Banner
  Banner --> Pity
  Banner --> Pull
  Pull -->|reveal creates| Char
  Player -->|register creates| Loaner
  Char --> Listing
  Hero --> Enemy
  Char --> Battle
  Enemy --> Battle
  Char -->|brought, 3 to 6| Match
  Match --> Escrow
  Season --> Profile
  Profile --> Queue
  Queue -->|pair creates| Match
  Escrow -.->|rake share| Vault
  Listing -.->|5 percent fee| Vault
```

A `Character` stores only `hero_id`, a serial, a constellation level and four flags (listed, in battle, loaner, soulbound). Its stats and abilities live in the `HeroDef`, and no instruction can change a `HeroDef` after it is created, so nobody can change a card after someone pulled it.

### Summon with SlotHashes randomness

A pull commits to a future slot. The reveal reads that slot's hash from the SlotHashes sysvar, so no oracle can go offline.

```mermaid
sequenceDiagram
  participant P as Player
  participant G as Program
  participant S as SlotHashes sysvar
  participant R as Any wallet
  P->>G: pull(count 1 or 10, MONO or Stardust)
  G->>G: burn the price, reserve the supply, pity.in_flight = pull
  G->>G: target slot = current slot + 8
  Note over G,S: 8 slots pass
  R->>G: reveal
  G->>S: read the hash of the target slot
  S-->>G: hash, skipped, or aged out
  alt hash found
    G->>G: value = sha256(hash, pull key), then pity, deck odds, serials
    G-->>P: mint Characters owned by the puller (PullRevealed event)
  else target slot was skipped
    R->>G: reroll_pull, then reveal again
  else hash left the sysvar (512 slots)
    R->>G: forfeit_pull, the price stays burned
  end
```

The caller of `reveal` is a fee payer only. The cards always go to `pull.player`, and a player can have one pull in flight per banner, so nobody can discard bad results and retry.

### 3v3 commit-reveal match

Both sides commit a hash, then reveal. The reveal that completes the pair resolves the turn in the same transaction. A side that does not reveal forfeits.

```mermaid
sequenceDiagram
  participant A as Player A
  participant M as Match account
  participant B as Player B
  A->>M: create_match(opponent, stake) with 3 to 6 heroes
  B->>M: join_match(matching stake) with 3 to 6 heroes
  Note over A,B: Pick round
  A->>M: commit(hash of pick, ban, salt)
  B->>M: commit(hash of pick, ban, salt)
  A->>M: reveal_pick
  B->>M: reveal_pick, both bans apply, teams snapshot
  loop each turn until a team is down or 60 turns
    A->>M: commit(hash of action, salt)
    B->>M: commit(hash of action, salt)
    A->>M: reveal_turn
    B->>M: reveal_turn, turn resolves
    opt an active hero fainted
      M-->>A: choose_replacement
    end
  end
  Note over M: phase Finished, MatchSettled event with transcript hash
  A->>M: close_match, pays the winner and unlocks the heroes
```

The commitment is `sha256("monomons:arena:v1" || program || match || rules_hash || round || side || payload || salt)`, so a commit cannot be copied to another match, round or side. A commit window is 25 slots plus a per-player bank of 750 slots. A reveal window is 75 slots. Anyone can call `claim_match_timeout` after a window passes, and the side that missed it loses.

### Ranked queue to rating

```mermaid
flowchart TD
  CP["create_profile<br/>rating 1000, soft reset from the last season"] --> JQ["join_queue<br/>3 to 6 heroes locked, bucket = (rating - 800) / 100, capped at 5"]
  JQ --> Own{"Eligible entry in<br/>the own bucket?"}
  Own -->|yes| Pair["Pair on the spot<br/>Match created, ranked flag set"]
  Own -->|no| Wait["Wait in the queue<br/>entry expires after 1,500 slots"]
  Wait -->|300 slots pass| Widen["Neighbour buckets<br/>become eligible"]
  Widen --> Pair2["pair_queue, called by anyone"]
  Wait -->|leave_queue| Out["Heroes unlocked"]
  Pair --> Play["3v3 commit-reveal match"]
  Pair2 --> Play
  Play --> Fin["Finished"]
  Fin --> Rate["rate_match, once<br/>zero-sum Elo, K 40 under 10 games, else 20"]
  Rate --> Board["Leaderboard top 100<br/>and ranked profiles"]
  Rate --> Close["close_match<br/>unlocks the heroes"]
  Fin -->|"not rated by the grace end"| Close
  Board --> Pay["pay_season_rewards<br/>top 10 at end_ts share the season vault"]
```

Ranked matches carry no stake. A rematch of anyone from your last 32 opponents rates at K 0. A match can be rated until the season's grace ends (1 hour after `end_ts`); after that it closes unrated, so the board is final from the grace end. A match between a provisional and an established player uses the established player's K for both sides, so every result nets zero rating. If the result would raise the established side, it settles at half that K. Your shown tier rises as soon as you cross a line and drops only once you are 25 points under it. See docs/RANKED-TUNING.md.

### MONO, USDC and Stardust

```mermaid
flowchart LR
  USDC["Player USDC"] -->|buy_mono at 0.10 USDC each| Treasury["Treasury USDC<br/>the only USDC in the program"]
  Treasury -.->|mints| MONO["Player MONO"]
  MONO -->|pull price| Burn["Burned"]
  MONO -->|list and buy, 5 percent fee| Vault["Season vault"]
  MONO -->|wager stake| Escrow["Match escrow"]
  Escrow -->|winner, pot minus rake| MONO
  Escrow -->|60 percent of the rake| Burn
  Escrow -->|40 percent of the rake| Vault
  Vault -->|top 10 by rating, after the season| MONO
  Missions["claim_missions<br/>200 per 30 days"] --> SD["Stardust counter"]
  PvE["PvE win<br/>4 to 30, capped at 100 per 30 days"] --> SD
  SD -->|soft banner pull, 10 each| SDBurn["Burned"]
  Fuse["fuse a duplicate"] --> Shards["Shards counter"]
  Shards --> Cosmetics["Cosmetics"]
```

Stardust and shards are counters on the `Player` account, not tokens, so they cannot be sent to another wallet. Nothing converts either of them into MONO or USDC.

## Specification

### Instructions

The 46 instructions fall into nine areas. `scripts/build-idl.py monomons-v4` generates the IDL at `idl/monomons-v4.json` from the program.

| Area | Instructions |
|---|---|
| Admin setup (9) | `initialize`, `create_hero`, `create_banner`, `set_loaners`, `set_fuse_reward`, `create_enemy`, `create_cosmetic`, `create_season`, `pay_season_rewards` |
| Player and wallet (3) | `register` (creates the record and lends 3 loaner heroes), `buy_mono`, `claim_missions` |
| Summon (4) | `pull` (1 or 10, paid in MONO or Stardust), `reveal`, `reroll_pull`, `forfeit_pull` |
| Collection (3) | `ascend` (burn a duplicate for a constellation level, up to C6), `fuse` (burn a duplicate for shards), `buy_cosmetic` |
| Market (3) | `list`, `cancel`, `buy` (price in MONO, 5% fee) |
| 1v1 duels and PvE (8) | `create_challenge`, `cancel_challenge`, `accept_challenge`, `take_turn`, `start_pve`, `commit_pve_turn`, `resolve_pve_turn`, `claim_timeout` |
| 3v3 matches (9) | `create_match`, `join_match`, `cancel_match`, `close_match`, `commit`, `reveal_pick`, `reveal_turn`, `choose_replacement`, `claim_match_timeout` |
| Ranked (5) | `create_profile`, `join_queue`, `leave_queue`, `pair_queue`, `rate_match` |
| Names (2) | `claim_username`, `release_username` |

### Accounts

| Account | Seeds | Holds |
|---|---|---|
| `Config` | `config` | Admin, treasury, USDC mint, MONO price, fee, wager tables, rake cap, PvE cap, Stardust ledger, loaner trio, fuse rewards |
| `HeroDef` | `hero`, id | Rarity, base stats, three abilities of up to three effects each, element, six constellation steps |
| `Banner` | `banner`, id | Price, window, up to 16 hero slots with supply and minted counts, featured hero, odds, whether Stardust is accepted |
| `Pity`, `Pull` | `pity`, banner, player. `pull`, key | Pity counters and the in-flight pull. The pull's target slot |
| `Character` | `character`, pull, i. `loaner`, player, i | Owner, hero, serial, constellation, listed, in battle, loaner, soulbound |
| `Player` | `player`, wallet | Stardust, shards, PvE progress, mission period |
| `Listing` | `listing`, character | Seller and price |
| `Enemy`, `Battle` | `enemy`, id. `battle`, character | A PvE opponent and the duel state |
| `Match` | `match`, creator, nonce | Both brings, picks, team snapshots, field, commitments, clocks, transcript hash |
| `Season`, `Leaderboard` | `season`, id. `leaderboard`, id | The season window and the top 100 ratings |
| `RankedProfile`, `Queue` | `rank`, season, wallet. `queue`, season, bucket | Rating, record, recent opponents. Queued entries per bucket |
| `Username` | `username`, lowercase name. `name_of`, wallet | Owner, display name, claim time. The same record at both seeds |
| `Cosmetic`, `Wardrobe` | `cosmetic`, id. `cosmetics`, wallet | A cosmetic's prices and what a wallet owns |

Token accounts: the MONO mint (`mono_mint`), the season vault (`season_vault`) and one escrow per match (`match_escrow`, match) or duel (`battle_escrow`, battle).

### Errors and events

The program defines 95 errors, listed in `idl/monomons-v4.json` under `errors`. The four events are `PullRevealed`, `BattleFinished`, `MatchSettled` and `MatchRated`. `MatchSettled` carries the transcript hash, which lets anyone replay a match from its commitments.

## Randomness trust model

Pulls and PvE rounds take their randomness from the SlotHashes sysvar. A request records a target slot 8 slots ahead. The value is `sha256(hash of that slot || request key)`, so two requests aimed at the same slot still get different values.

- The 8-slot delay puts the target in a later leader's window than the commit. A leader who lands the commit cannot also grind or skip the target alone.
- A leader who produces the target slot can still choose between publishing the block or skipping it. That bias is real. It costs the leader the slot's rewards, and the player can see the skip, so the pull re-rolls to a fresh target.
- The pity counter moves only when cards are revealed, and only one pull can be in flight per banner, so a player cannot sample outcomes.
- If nobody reveals within 512 slots, the hash leaves the sysvar. Anyone can then call `forfeit_pull`, and the MONO stays burned, so abandoning a bad result never pays.

This is fine for devnet and a capstone. It is not enough for a mainnet launch with real money in the pot. The planned upgrade is a VRF oracle, either MagicBlock or Switchboard once its devnet oracles are alive again. The randomness code sits in one module (`programs/monomons-v4/src/randomness.rs`), so the swap does not touch the game rules.

Switchboard's devnet oracles had sent no heartbeat for about 63 days on 2026-12-11. That outage is why v4 moved to SlotHashes.

The admin also holds the program's upgrade authority. Before any mainnet use, that key belongs behind a multisig with a timelock.

## Economy

The numbers below are the ones the program is seeded with. `scripts/localnet/v4.mjs` holds the roster and the economy, and `scripts/devnet/setup.ts` writes them to a cluster.

| Item | Value |
|---|---|
| MONO | 6 decimals. 1 MONO costs 0.10 USDC. No starter grant. |
| Main banner (id 1) | 10 MONO or 10 Stardust per pull. A 10-pull is one request and costs 10 times the price. 704 cards: 44 five-star (8 of the featured hero), 180 four-star, 480 three-star. |
| Main odds | 5-star 0.6% base, soft pity from pull 74 (plus 6% a pull), hard pity at 90, 50% chance of the featured hero. 4-star soft pity at 9, hard at 10. |
| Premium banner (id 2) | 12 MONO, MONO only. 5-star 1.2% base, soft pity at 50, hard pity at 70, always the featured hero. |
| Market fee | 5% of the price, paid in MONO to the season vault. Set once at `initialize` (capped at 20%); no instruction changes it later. |
| Wager tables (stake per side, rake on the pot) | 10 MONO 8%, 50 MONO 7%, 200 MONO 5%, 1,000 MONO 4%, 3,000 MONO 3%. The rake is capped at 150 MONO. |
| Rake split | 60% burned, 40% to the season vault. A drawn match refunds both stakes with no rake. |
| Season payout | After the season's grace, ranks 1 to 10 take 15%, 10%, 7%, 5%, 4%, 3%, 2.5%, 1.5%, 1% and 1% of the season vault. Ranks use each row's rating decayed to the season's `end_ts`. A season can be paid only until the next season ends; an unpaid season's share stays in the vault. |
| Stardust | `claim_missions` pays 200 once per 30 days. A PvE win pays 4 to 30 by enemy, at most 100 per wallet per 30 days. Only the main banner accepts it. Heroes it summons are soulbound: they battle, ascend and fuse, but can't be listed. |
| Fuse | A duplicate pays 9, 28 or 280 shards for a 3-star, 4-star or 5-star. |
| Cosmetics | Three, priced in MONO, shards or both. |
| Ranked | Cost cap of 7 per team of three (3-star 1, 4-star 2, 5-star 3). One ban. Up to six heroes brought. Rating starts at 1,000. Tiers at 925, 1,015, 1,100, 1,180 and 1,300. |

Only `buy_mono` touches USDC, so the treasury's USDC is the program's whole income. Every other MONO movement is a sink or a transfer, and the fuzz tests check that MONO supply equals purchases minus burns after every action.

## Ranked league result

`docs/evidence/league-v4-final-20bots.json` is the report from 20 bots on a local validator running this build. Each bot registered, summoned, queued and played 3v3 commit-reveal matches with one of three policies (random, greedy, smart).

| Measure | Result |
|---|---|
| Matches played and rated | 114, each rated once |
| Rating conservation | The ratings sum to exactly 20,000 (zero-sum), with no match off by a point |
| Mean rating by policy | smart 1,083, greedy 1,018, random 911 |
| Smart minus greedy | 65 points (95% interval 21 to 112) |
| Timeouts | 18 matches ended by `claim_match_timeout` because a bot went idle |
| Leaderboard | Sorted, and every row matches its profile |

Rarity decides most uneven matches, and that is by design. Ranked uses the heroes a player owns, so pulling is how a player gets competitive. In this run the team with the higher rarity cost won 57 of 75 matches between unequal teams (76%). A larger earlier run on the `v4-merge` branch measured 83% (241 of 291). Skill still shows through, because smart play beats greedy play by 65 rating points with the same roster odds. The cost cap, the ban, the three free loaners and a constellation bonus of about 15% at most keep a free player in the game, but they do not make the ladder a pure skill contest. Bucketing by team cost is the obvious next step.

## Usernames

A player can claim one name, such as `Ansh_01`, and the app shows it instead of the wallet address on the ranked ladder, in 3v3 and duel opponents, and on marketplace listings. A wallet without a name still shows its short address.

`claim_username(name)` writes one `Username` record (owner, display name, claim time) at two PDAs:

- `["username", lowercase name]` makes the name unique regardless of case and resolves a name to its wallet.
- `["name_of", wallet]` caps each wallet at one name and lets the app read a player's name in one fetch.

The rules:

- The claiming wallet signs the transaction. That signature is the proof that the wallet owns the address the name points to. The program derives both PDAs from the signer, so no wallet can claim a name for another wallet or release another wallet's name.
- The wallet must be registered.
- A name is 3 to 16 characters of `A-Z`, `a-z`, `0-9` and `_`, and does not start or end with `_`. The display keeps the typed casing. Uniqueness uses the lowercase form.
- A short reserved list (`admin`, `monomons`, `mod`, `moderator`, `support`, `system`, `official`, `staff`, `team`, `root`) is refused in any casing.
- Errors: `NameTaken`, `BadName`, `NameReserved`, `AlreadyNamed`. An unregistered wallet fails Anchor's `AccountNotInitialized` check on its player record.

`release_username()` closes both PDAs and returns their rent to the owner. The name is free at once, and the wallet can claim a new one.

There is no cooldown after a release. A cooldown needs state that outlives the release, which means the rent could not come back, and it would not stop the harm it is usually meant to stop. Ranked rows, matches and listings are keyed by wallet, not by name, so a released name that moves to another wallet takes none of the old owner's history with it.

Names are not tradable. They are keyed by wallet, so they never move with a hero or a market sale. No instruction lets anyone other than the owner change or close a name, the admin included. A name is a player's identity, and an admin who could reassign it could impersonate any player on the ladder. Moderation, if it is ever needed, belongs in the app's display layer, where hiding a name does not change who owns it on-chain.

The app has no off-chain "sign in with wallet" check. Name ownership is public on-chain state that anyone can read, and the game has no backend that would need a signed session. A signed message would prove nothing the chain does not already show.

## Build and test

You need Agave (`cargo-build-sbf`, `solana-test-validator`), Rust, and Node 22 or newer.

```sh
cd programs/monomons-v4 && cargo-build-sbf && cd ../..
cargo test --release -p monomons-v4
python3 scripts/build-idl.py monomons-v4
```

`cargo test` does not rebuild the `.so`, so build first. The 221 tests are:

| Suite | Tests | Covers |
|---|---|---|
| Unit tests in `src/` | 83 | Gacha pity and deck draws, combat, the commit hash layout, rating, constellations, validation |
| `tests/v4.rs` | 48 | Heroes, banners, summon, the market, PvE, Stardust, fuse, cosmetics |
| `tests/ranked.rs` | 23 | Profiles, the queue, pairing, rating, the leaderboard, the season grace, season rewards |
| `tests/slot_hashes.rs` | 18 | Target slots, skipped slots, re-rolls, forfeits, aged-out hashes |
| `tests/arena.rs` | 16 | 3v3 matches, commit-reveal, bans, replacements, timeouts, escrow and rake |
| `tests/constellation.rs` | 16 | Ascension, fuse, the 15% power budget |
| `tests/market.rs` | 8 | List, cancel, buy, the fee, soulbound Stardust summons |
| `tests/username.rs` | 9 | Claim, case-insensitive uniqueness, bad and reserved names, one name per wallet, release and reclaim, wrong signer, names across a sale |

The LiteSVM tests also fuzz the MONO, USDC and Stardust invariants over seeded random action sequences.

To run the 3v3 match flow and the ranked queue end to end with bots, see `scripts/league/run.sh`.

## Devnet test suite

`scripts/devnet/tests/suite.test.ts` is a black-box suite. It talks to the deployed program over RPC, so it needs no Rust. It runs against any cluster through three environment variables: `RPC_URL`, `PROGRAM_ID` and `ANCHOR_WALLET` (the admin keypair). It creates two fresh burner wallets, funds them from the admin, and returns the SOL at the end.

It covers config and seed state, register and the loaner grant, `buy_mono`, summon x1 and x10 with the reveal sent by a different wallet, `PullInFlight`, Stardust missions and a Stardust summon, market list, cancel, buy and the 5% fee, ascend, fuse, a PvE battle that pays Stardust, a staked direct 3v3 match played to the end by commit-reveal with the 60/40 rake checked to the base unit, a ranked match from the queue through `rate_match` to `close_match`, and a username claimed, refused to a second wallet in other casing, released and reclaimed.

```sh
cd scripts/devnet && npm install
./local.sh                                   # throwaway local validator running the built .so
RPC_URL=<rpc> PROGRAM_ID=<id> ANCHOR_WALLET=<admin.json> npm run setup && npm test   # any cluster
```

Result on a local validator running this build: 26 of 26 tests pass. The username test needs the upgraded program, so devnet runs it only after the next upgrade. The full output is in [`docs/evidence/devnet-suite-localnet.txt`](docs/evidence/devnet-suite-localnet.txt) and a screenshot is in [`docs/screenshots/localnet-tests.png`](docs/screenshots/localnet-tests.png).

![Test suite passing on a local validator](docs/screenshots/localnet-tests.png)

Result on devnet: 26 of 26 tests pass against the deployed program. The full output is in [`docs/evidence/devnet-suite-devnet.txt`](docs/evidence/devnet-suite-devnet.txt). A recording of the 2026-12-13 run (13.5 minutes, replayed at about 2.4x with pauses capped at 10 seconds, RPC key masked) is in [`docs/demo/devnet-tests.mp4`](docs/demo/devnet-tests.mp4) ([gif](docs/demo/devnet-tests.gif)).

![Test suite passing on devnet](docs/screenshots/devnet-tests.png)

## Deployment

The program is live on devnet. The admin wallet `3M6b2yjhEFPnqmsWxbTzhACNbPMxDWTUDXa6wNWYHPY2` is the upgrade authority and the config admin.

| Thing | Value |
|---|---|
| Program ID | `JAQCdpdYMFwXgSZGAmd52986gNteKSPVzJGg5JuxMcsu` |
| Explorer | https://explorer.solana.com/address/JAQCdpdYMFwXgSZGAmd52986gNteKSPVzJGg5JuxMcsu?cluster=devnet |

`declare_id!` in `programs/monomons-v4/src/lib.rs` fixes the program ID at build time, and `idl/monomons-v4.json` carries the same address. The deploy keypair in `keys/v4/program.json` matches it. [`scripts/devnet/UPGRADE.md`](scripts/devnet/UPGRADE.md) has the deploy, initialize and test steps and the SOL they need.

The Assignment 2 program (version 3) is still live on devnet at `CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG`. It is a separate program with its own state.

## Known limits

- Randomness is biasable by a slot leader, as described above.
- Every pull, PvE resolve and missions claim writes the `config` account to update the Stardust ledger, so under heavy load those transactions queue behind one write lock. A dedicated ledger account would remove it.
- Seasons must be created with consecutive ids. A season's payout window ends when the season with the next id ends.
- Queue entries pair when a player joins. There is no crank button, and a pair across neighbouring buckets needs someone to call `pair_queue` once 300 slots have passed.
- The ranked ladder favors rarer rosters, as measured above.
- Character art is one sprite per hero. Art and metadata are out of scope for the program.
- Wager PvP raises legal questions that this project does not answer.

## Repository layout

- `programs/monomons-v4/` holds the program. `programs/monomons/` is the version 3 program.
- `app/` holds the React client. `idl/` holds both IDLs.
- `scripts/devnet/` holds the setup script, the black-box suite and the deploy guide. `scripts/localnet/` seeds a local validator, and `scripts/league/` runs the bot league.
- `docs/DESIGN-v4.md` and `docs/DESIGN-v4-arena.md` hold the design. `docs/ECONOMY.md` holds the economy model and `docs/evidence/` holds measured output.
- `slides/` holds the demo-day deck and the talk script. `docs/REFLECTION.md` is the individual reflection.
