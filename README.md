# Monomons

A gacha game on Solana where players own what they pull. Characters drop from banners with a fixed supply per rarity tier, Switchboard On-Demand randomness decides each pull, and characters change hands only through the built-in USDC marketplace. Version 3 adds fully on-chain PvP and PvE battles with MONO wagers.

Turbin3 Q4 2026 Builders Cohort capstone, Collectibles track. The spec is in [CLAUDE.md](CLAUDE.md) and the requirement-to-test map in [REQUIREMENTS.md](REQUIREMENTS.md).

Program ID: `CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG`


Project status, decisions and next steps are in [`docs/STATUS.md`](docs/STATUS.md). The UI design is in [`docs/design/`](docs/design). Devnet keys are in [`keys/devnet/`](keys/devnet) and are for devnet only.

## Instructions

| IX | Instruction | What it does |
|---|---|---|
| 01 | `initialize` | Creates the config, the MONO mint and the arena vault |
| 02 | `create_banner` | Admin creates a banner with four tiers whose odds sum to 10,000 bps |
| 03 | `register` | Creates the player record, lends the three loaners and mints the starter grant (0 in the shipped config) |
| 04 | `buy_mono` | Pays USDC to the treasury and mints MONO |
| 05 | `pull` | Burns the pull price and reserves a character against a fresh randomness account |
| 06 | `reveal` | Anyone reveals; awards the tier (with sold-out fallback) and rolls stats to the puller |
| 07–09 | `list`, `cancel`, `buy` | USDC marketplace with a resale fee to the treasury |
| 10 | `create_enemy` | Admin creates a PvE enemy |
| 11–14 | `create_challenge`, `cancel_challenge`, `accept_challenge`, `take_turn` | PvP: escrowed wagers, alternating moves, payout on KO |
| 15–17 | `start_pve`, `commit_pve_turn`, `resolve_pve_turn` | PvE: each round commits a move with fresh randomness, then anyone resolves |
| 18 | `claim_timeout` | After a turn's deadline, anyone settles the battle; the side that had to act loses |

## Layout

- `programs/monomons/src/gacha.rs` and `combat.rs` hold the pure rules (tier bands, fallback, stat rolls, damage), unit-tested on their own.
- `programs/monomons/src/randomness.rs` reads Switchboard randomness accounts. The `switchboard-on-demand` crate does not build for SBF with Anchor 1.2 (its `getrandom` dependency has no SBF backend), so this file mirrors its `RandomnessAccountData` layout, discriminator, owner check and slot rules. There is no CPI into Switchboard.
- `programs/monomons/tests/` holds the LiteSVM suites. The tests write accounts with the Switchboard owner and layout, so the program runs the same code path it runs on devnet. There is no test-only feature flag.
- `sim/` simulates PvE battles off-chain to tune enemy rewards.

## Build and test

Requires Agave (`cargo-build-sbf`) and a Rust toolchain.

```sh
cd programs/monomons && cargo-build-sbf && cd ../..
cargo test --release
```

`cargo test` does not rebuild the `.so`. Build first.

| Suite | Tests | Covers |
|---|---|---|
| unit (`gacha`, `combat`) | 8 | Tier bands, fallback, stat ranges, damage, turn order |
| `core.rs` | 43 | REQ-01 to REQ-40, one Given/When/Then test each, plus 3 extras |
| `fuzz.rs` | 5 | REQ-41 to REQ-45 invariants, 500 seeded actions each, checked after every action |
| `battle.rs` | 81 | Every battle instruction and error, payouts, rent, and invariants B1 to B7 by fuzzing |
| `smoke.rs` | 1 | Pull, reveal, list, cancel and a full PvP battle end to end |

## Deployment

The program is live on devnet at [`CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG`](https://explorer.solana.com/address/CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG?cluster=devnet). `setup.ts` has initialized it with Circle's devnet USDC, the Genesis banner and the four enemies.

Switchboard's devnet randomness oracles are offline as of 2026-12-11: none of the oracles on any devnet queue has sent a heartbeat in about 63 days. Pulls and PvE rounds therefore cannot complete on devnet until Switchboard restores them. The randomness path is covered by the LiteSVM tests, which write Switchboard-owned randomness accounts directly.

## Screenshots

Shots 01 to 11 come from `app/e2e/e2e.mjs`: two burner players on a local validator. Shots 12 and 13 show the app reading the program deployed on devnet.

**Banner: odds, supply and the pull button.**

![Banner: odds, supply and the pull button](docs/screenshots/01-banner.png)

**Wallet: register, balances and the MONO shop.**

![Wallet: register, balances and the MONO shop](docs/screenshots/02-wallet.png)

**Collection: a character listed for sale.**

![Collection: a character listed for sale](docs/screenshots/03-collection-listed.png)

**Marketplace from the second player's view.**

![Marketplace from the second player's view](docs/screenshots/04-marketplace.png)

**After buying the listed Epic.**

![After buying the listed Epic](docs/screenshots/05-bought.png)

**Arena: an open PvP challenge to accept.**

![Arena: an open PvP challenge to accept](docs/screenshots/06-open-challenge.png)

**PvP duel in progress (Special already used).**

![PvP duel in progress (Special already used)](docs/screenshots/07-pvp-duel.png)

**PvP result.**

![PvP result](docs/screenshots/08-pvp-result.png)

**PvE fight against the Slime.**

![PvE fight against the Slime](docs/screenshots/09-pve-battle.png)

**PvE turn timed out.**

![PvE turn timed out](docs/screenshots/10-pve-timeout.png)

**PvE timeout claimed and settled.**

![PvE timeout claimed and settled](docs/screenshots/11-pve-settled.png)

**The app on devnet, reading the deployed program.**

![The app on devnet, reading the deployed program](docs/screenshots/12-devnet-banner.png)

**Devnet arena with the four enemies.**

![Devnet arena with the four enemies](docs/screenshots/13-devnet-arena.png)

## Devnet

```sh
solana program deploy target/deploy/monomons.so --program-id target/deploy/monomons-keypair.json -u devnet
cd scripts/devnet && npm install
npx tsx setup.ts   # test USDC mint, initialize, Genesis banner, four enemies (safe to rerun)
npx tsx play.ts    # two players register, buy MONO, pull and reveal with Switchboard, then a PvP duel and a PvE fight
```

`python3 scripts/build-idl.py` regenerates `idl/monomons.json` without the anchor CLI.

## Web app

`app/` is a Vite + React client for all four screens: Banner (pull and reveal), Collection (your monomons and the marketplace), Arena (PvP challenges, PvE enemies, live battles) and Wallet (register, buy MONO, devnet SOL airdrop). It connects Phantom, or a burner wallet kept in the browser so the game runs without an extension.

```sh
cd app && npm install
npm run dev                                        # devnet
VITE_RPC_URL=http://127.0.0.1:8899 npm run dev     # local validator
```

Pulls and PvE rounds need Switchboard, so they only run on devnet. `app/e2e/` drives two burner players through Chromium against a local validator: `fixtures.mjs` writes preloaded characters for `solana-test-validator --account-dir`, then `e2e.mjs` registers both players, buys MONO, lists and buys a character, plays a PvP duel to the end and starts a PvE fight.

## PvE enemies

A higher tier beats a weaker enemy almost every time, so each enemy has a `max_tier` and `start_pve` refuses stronger characters with `TierTooHigh`. `sim/` tunes each enemy so its capped tier wins about half the time with the best of three strategies, and prices the reward for a 10% vault edge.

| ID | Enemy | Max tier | HP/ATK/DEF/SPD | Capped tier wins | Reward |
|---|---|---|---|---|---|
| 0 | Slime | Common | 115/11/10/10 | 45% | 10,129 bps |
| 1 | Fox Spirit | Rare | 95/17/12/12 | 49% | 8,259 bps |
| 2 | Stone Golem | Epic | 130/18/14/14 | 51% | 7,584 bps |
| 3 | Wyrm | Legendary | 140/23/16/16 | 51% | 7,783 bps |

## Design decisions

- **MONO** has 6 decimals. `buy_mono(amount)` takes MONO base units, `cost = amount * mono_price / 10^6` with checked math, and a cost that rounds to 0 is refused with `ZeroCost`.
- **Exact errors.** `initialize`, `register`, `reveal`, `list` and the battle starts use `init_if_needed` so a repeat call reaches the handler and fails with the spec's error (`AlreadyInitialized`, `AlreadyRegistered`, `AlreadyRevealed`, `AlreadyListed`, `AlreadyInBattle`) instead of a generic "account in use". `buy` reads the listing after checking `listed`, so an unlisted character fails with `NotListed`.
- **Balance** stays in `constants.rs` as constants, not in `Config`.
- **`create_banner` tiers** are `[TierConfig; 4]` instead of the spec's `[(u16, u32); 4]`. The bytes are the same; the IDL cannot describe a tuple.
- **Enemies** have a `max_tier` (not in the spec), for the vault reason above.
- **Battle rent** is paid by the challenger and returned to the challenger when the battle settles or is cancelled.
- **Finished battles** are closed in the settling instruction and emit a `BattleFinished` event with the winner, turns and payout.
- **PvE turn order** follows speed like PvP: each resolve applies both moves, faster side first, the player on a tie.
- **PvE timeout.** In PvE the player always loses a timeout, including while waiting for randomness. A player who withholds a bad reveal therefore loses anyway.

## v4 randomness and trust model

v4 (`programs/monomons-v4`) reads randomness only from the SlotHashes sysvar; the Switchboard path is gone. A pull or a PvE round commits to a target slot 8 slots ahead (past the committing leader's 4-slot window), and its value is `sha256(hash of the target slot, pull PDA)`. A skipped target is re-rolled (`reroll_pull`), or for PvE resolved from the next produced slot. A target whose hash has aged out of the sysvar (512 slots) is forfeited. These risks are accepted:

- **The outcome is computable before reveal.** Once the target slot lands, anyone can compute the result before `reveal` runs. The app reveals automatically as soon as the slot passes, and a holder who withholds a bad reveal gains nothing: anyone may reveal for them, and an expired pull is forfeited with its MONO still burned.
- **Validator bias.** The leader producing the target slot can skip it, or grind the slot's contents, to bias that one hash. A skip only triggers a re-roll to a later slot, and grinding needs the target slot's leader to collude with the player. For a game currency with fixed supply, this is accepted.
- **Upgrade authority** is a single key on devnet. A multisig or a frozen program comes before mainnet.
