# Monomons (v4): Solana / Anchor

> Current status and next steps: `docs/STATUS.md`. Full spec: `README.md`. Design: `docs/DESIGN-v4.md`, `docs/DESIGN-v4-arena.md`. Economy: `docs/ECONOMY.md`. Ranked tuning: `docs/RANKED-TUNING.md`. Devnet deploy and upgrade: `scripts/devnet/UPGRADE.md`. Lore: `docs/lore/`.

## What this is
Monomons (the game name stays "Monomons") is a hero-collecting game on Solana for the Turbin3 Q4 2026 capstone (Collectibles track). Players own what they pull: banners are decks with a fixed supply per hero, and heroes change hands only through the program's own market. Heroes fight in on-chain 3v3 commit-reveal matches, and a ranked ladder rates them with integer Elo. Everything is one Anchor program, `programs/monomons-v4` (46 instructions, 18 account types), with a React client in `app/`.

Branch `v4` is the live line. v3 (Switchboard VRF, stats rolled at reveal, MONO-wagered PvE paying MONO) is the Assignment 2 program, kept on its own branch and at `CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG`. Do not port v3 rules into v4.

If code needs to differ from the README or design docs, stop and ask before changing scope.

## How v4 works
- **Randomness:** the SlotHashes sysvar, no oracle. A pull fixes a target slot 8 ahead, `reveal` reads its hash (value = `sha256(hash, pull key)`), anyone may reveal, and cards always go to `pull.player`. `reroll_pull` handles a skipped slot, `forfeit_pull` a hash aged out after 512 slots. One pull in flight per banner. Code lives in `src/randomness.rs` and `src/gacha.rs`.
- **Heroes:** stats and abilities live in an immutable-once-banked `HeroDef`. A `Character` stores only hero id, serial, constellation (C0-C6 via `ascend`) and flags (listed, in battle, loaner, soulbound). Rarity 3/4/5 star.
- **Currencies:** MONO (6 decimals, 1 MONO = 0.10 USDC, no starter grant). Only `buy_mono` touches USDC. Stardust and shards are counters on `Player`, not tokens. Stardust (missions 200 per 30 days, PvE wins 4-30 capped 100 per 30 days) buys main-banner pulls only, and those heroes are soulbound. Fuse a duplicate for shards, spend shards on cosmetics.
- **Summon:** main banner 10 MONO or Stardust (5-star 0.6%, soft pity 74, hard 90, 50/50 featured); premium banner 12 MONO only (1.2%, soft 50, hard 70, always featured).
- **Market:** MONO only, 5% fee (set at initialize, capped at 20%, not changeable after) to the season vault. Loaners and Stardust heroes cannot be listed.
- **PvE:** free duels against `Enemy` accounts, paying Stardust, no MONO.
- **3v3 matches:** bring 3-6, draft 3 picks, 1 reserve, 1 ban. Moves are sha256 commit-reveal; a missed window loses via `claim_match_timeout`. Staked matches use wager tables with a rake (60% burned, 40% to the vault, capped at 150 MONO).
- **Ranked:** unstaked, cost cap 7 per team (3/4/5 star cost 1/2/3). Rating starts at 1,000, zero-sum integer Elo, one `rate_match` per match, top 100 leaderboard, top 10 share the season vault after grace. Tuned values (tiers 925/1,015/1,100/1,180/1,300, 6 queue buckets, 300-slot widen, recent-opponent window 32, provisional 10 games) are in `docs/RANKED-TUNING.md`.
- **Usernames:** `claim_username` / `release_username`, unique case-insensitively, one per registered wallet.
- **Invariants (fuzzed in LiteSVM):** MONO supply equals bought minus burned; no deck over-minted; a character's owner changes only by a market `buy`; USDC only reaches the treasury.

## Out of scope
Metaplex NFTs, physical cards, withdrawals, minting MONO as rewards, an oracle-based VRF before mainnet (planned: MagicBlock or Switchboard), and a multisig for the upgrade authority (needed before mainnet).

## Repository
`programs/monomons-v4/` (program; `programs/monomons/` is v3), `app/` (React/Vite client, `app/e2e` Playwright), `idl/`, `scripts/devnet/` (setup, 26-test black-box suite, UPGRADE.md), `scripts/localnet/` (seed), `scripts/league/` (bot league), `docs/`, `marketing/`, `keys/` (never commit new secrets).

## Rules
- Checked arithmetic everywhere; no bare `+ - *` on balances or counters.
- One error variant per failure; `has_one`/`constraint` for ownership, admin and treasury checks; every PDA stores its bump.
- Develop and test on localnet. Do not touch devnet (deploys, upgrades, setup) unless asked; devnet is for finalized builds.
- Commit in small steps. No `Co-Authored-By` trailers.

## Building on this machine
- `PATH` needs `~/.cargo/bin` first, then Agave at `~/.local/share/solana/install/active_release/bin`. There is no anchor CLI.
- Build: `cd programs/monomons-v4 && cargo-build-sbf`. For a devnet upgrade build with `cargo-build-sbf --arch v3` (see `scripts/devnet/UPGRADE.md`).
- Test: `cargo test --release -p monomons-v4` from the repo root (LiteSVM, 221 tests). It does not rebuild the `.so`, so build first.
- IDL: `python3 scripts/build-idl.py monomons-v4`.
- `switchboard-on-demand` does not build for SBF here; v4 does not use it.
- App: `cd app && npm install && npx tsc --noEmit && npx vite build`. The dev server is `npx vite` (another project server may already hold the lock; pick a free port, add `--bypass-lock`, and stop only what you started).
