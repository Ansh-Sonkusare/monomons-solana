# Status and handoff

Where the project stands on 2026-12-12 (version 4, branch `v4`). Start here when picking the work back up. The spec is `README.md`, the working notes are `CLAUDE.md`.

## State

| Part | State |
|---|---|
| On-chain program (`programs/monomons-v4`) | Done. 46 instructions, 17 account types. SlotHashes randomness, no oracle. |
| Tests | 221 LiteSVM tests (`cargo test --release -p monomons-v4`). Black-box suite `scripts/devnet/tests/suite.test.ts`: 26 of 26 pass on devnet. |
| Devnet | Program `JAQCdpdYMFwXgSZGAmd52986gNteKSPVzJGg5JuxMcsu`, upgraded on 2026-12-12 with usernames and the ranked tuning. |
| Ranked | Tuned per `docs/RANKED-TUNING.md` (tiers, 6 buckets, provisional 10, recent window 32, half K over provisional opponents). |
| Web app (`app/`) | Summon, Collection, Arena, Match, Ranked, Wallet, usernames, onboarding Codex with a Lore page, and hero lore on every card (`app/src/lore.ts`). |
| Lore | `docs/lore/`: world, 5-star and 4-star heroes, familiars and strays, Season I (The Ashen Crown). |
| Repository | https://github.com/Ansh-Sonkusare/monomons-solana |

Version 3 (Switchboard, `CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG`) is the Assignment 2 program and is kept on its own branch.

## Remaining

- **Grader access.** Make sure the grader can open the repository and the devnet app.
- **Reflection.** `docs/REFLECTION.md` still has `[PERSONAL]` markers that only the author can fill in.
- **Hero art redo.** Each hero still uses one sprite; the planned redo is not done.
- **Before mainnet.** A VRF oracle (MagicBlock, or Switchboard once its devnet oracles return) and the upgrade authority behind a multisig with a timelock.
- **After season 1.** Re-derive the tier thresholds from the live rating quantiles (see `docs/RANKED-TUNING.md`).

## Devnet

The admin wallet `3M6b2yjhEFPnqmsWxbTzhACNbPMxDWTUDXa6wNWYHPY2` is the upgrade authority and config admin. Keys are in `keys/` and never go in a commit. The upgrade and test steps are in `scripts/devnet/UPGRADE.md`. Do not upgrade devnet again without asking.

## Working on this machine

- `PATH` needs `~/.cargo/bin` first, then `~/.local/share/solana/install/active_release/bin`.
- Build with `cd programs/monomons-v4 && cargo-build-sbf`, and with `--arch v3` for devnet. Test with `cargo test --release -p monomons-v4` after building.
- Develop on localnet (`scripts/devnet/local.sh`, `scripts/localnet/`). App checks: `cd app && npx tsc --noEmit && npx vite build`. Browser e2e: `app/e2e/e2e.mjs` with `CHROME` set.
