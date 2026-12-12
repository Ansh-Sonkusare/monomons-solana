---
name: verify
description: Drive the Monomons v4 web app (app/, Vite + React) against a private local Solana validator running the monomons-v4 program, with two seeded players in Chromium, and capture screenshots as proof. Use to prove any change to the program, IDL, or app works end to end (collection, marketplace, MONO shop, summon deck), or when asked to run, test, or screenshot the game.
---

# verify: Monomons on a local validator

The user-facing surface is the web app in `app/` (six tabs: Summon, Collection, Arena, Match, Ranked, Wallet). It talks to the on-chain program through `VITE_RPC_URL`. This skill stands up a **private** stack (own validator, own ports, own state dir), seeds it, and drives it with the existing Playwright harness `app/e2e/e2e.mjs`.

All helpers live next to this file and are executable. Run them from anywhere:

```sh
S=.claude/skills/verify
$S/launch.sh     # fresh stack, ~60-90 s; prints "ready: app http://localhost:5183/ ..."
$S/doctor.sh     # read-only health check; last line HEALTHY or UNHEALTHY
$S/drive.sh      # full two-player journey; prints "evidence: <dir>"
$S/cleanup.sh    # stops what launch.sh started; keeps evidence
```

## Launch

`launch.sh` does, in order (settings in `env.sh`):

1. Picks the program binary: `$VERIFY_SO`, else `target/deploy/monomons_v4.so` (build `programs/monomons-v4` first).
2. `node scripts/localnet/fixtures-v4.mjs` writes preloaded `Character` accounts into the state dir: demo owns 6 heroes, rival owns 3 (reveal cannot mint on a plain validator).
3. `solana-test-validator --reset` on RPC `127.0.0.1:8999` (websocket 9000, gossip 9001, faucet 9999, dynamic 9099-9199) with `--bpf-program` and `--account-dir`. Ready = `getHealth` returns ok.
4. `node scripts/localnet/seed-v4.mjs <rpc>` (log in `setup.log`): initialize, 16 heroes, banner 1, then registers and funds demo and rival (5-10 SOL, 1,000 test USDC, of which 10 buys 100 MONO; the starter grant is 0), makes `keys/devnet/usdc-faucet.json` the USDC mint authority (for the app's test-USDC button) and writes `app/public/demo-player.json`. Ready = `[seed-v4] done`.
5. Vite on `localhost:5183` with `VITE_RPC_URL` set and `--bypass-lock` (Vite otherwise refuses a second dev server for the same project). Ready = the page serves `<div id="root">`.

Ports and paths are overridable: `VERIFY_RPC_PORT`, `VERIFY_APP_PORT`, `VERIFY_STATE` (default `$TMPDIR/monomons-verify`), `VERIFY_EVIDENCE` (default `.verify-evidence/`, gitignored), `CHROME`. `launch.sh` refuses to start if its ports are taken or its state dir already has a `pids` file, so it never drives someone else's validator or dev server (the user often has one on 8899/5173).

Requirements: Agave CLI at `~/.local/share/solana/install/active_release/bin`, `node`, `npm install` already done in `app/` and `scripts/devnet/`, Google Chrome.

## Doctor

Run `doctor.sh` first whenever anything looks off. It checks: each pid launch.sh recorded is alive, RPC healthy, the program account is executable, `setup.ts` finished, Vite serves, Chrome exists. Logs to read on failure: `$VERIFY_STATE/validator.log`, `ledger/validator*.log` (panics such as port binds), `setup.log`, `vite.log`.

## Drive

Default proof: `drive.sh` runs `app/e2e/e2e.mjs` from the state dir (it reads `wallets.json` from the cwd). The journey: demo sees the 16-hero deck on Summon and 6 hero cards with kits on Collection, buys 50 MONO (balance 150.00), summons ×1 (reveal overlay, balance 140.00), claims missions (200 Stardust) and summons ×1 with Stardust (MONO unchanged), summons ×1 on the premium banner (128.00, its pity 1/70), lists / cancels / relists Ilyth, rival buys it (the 5% fee lands in the season vault), then a PvP duel at the 10 MONO table and an unstaked PvE fight against Slime paying Stardust, a summon ×10, an ascension and a fuse, a direct 3v3 match staked at 10 MONO (payout and rake checked on-chain), a ranked match (profile, queue, play, rating change, ladder), and a free friendly that ends in a timeout claim and moves no MONO. It exits non-zero on any page error, console error, or failed transaction.

For a single feature, write a short Playwright script in the same style. Wallet injection (no extension): before page load set `localStorage["monomons-wallet"]` to `demo`, `rival` or `burner` via `context.addInitScript`; the app then loads that player's key from `/demo-player.json`. Use one browser context per player. Stable handles the app exposes:

- Tabs: `getByRole("navigation").getByRole("button", { name: "Summon" | "Collection" | "Arena" | "Wallet" })`
- Actions finish in `.status` with `"<label>: done"` or `"<label>: failed"`; dismiss with the `Dismiss` button.
- Hero cards: `.tcg[data-hero="<id>"]`; price input label `Price in MONO`; buttons `List`, `Cancel listing`, `Buy`. Summon deck rows: `.sm-row`.

See `features/` for each journey.

## Evidence

Each `drive.sh` run writes `$VERIFY_EVIDENCE/<YYYYMMDD-HHMMSS>/`: numbered full-page screenshots (`01-banner.png` ... `25-ladder-rival.png`) and `run.log` (passed actions, duel result, collected errors). A proof needs the action and its resulting state: a screenshot after the step, plus the on-chain side effect where it matters, e.g. `solana -u http://127.0.0.1:8999 account <pubkey>` or `spl-token balance` for MONO/USDC. Do not prove behavior by calling the program directly from a script when the app has a button for it.

## Cleanup

`cleanup.sh` kills only the pids in `$VERIFY_STATE/pids` (and their children), then deletes the state dir. Evidence in `$VERIFY_EVIDENCE` survives. Run it after every failed launch too.

## Limits

- Pulls and PvE rounds read the SlotHashes sysvar, so they reveal on a plain local validator about 8 slots (a few seconds) after the commit.
- Owned heroes locally are fixtures, not pulls. `seed-v4.mjs` against a validator that was not started with `fixtures-v4.mjs` output gives players with no heroes.
- The app's chain picker (`?rpc=<url>`, sticky in localStorage) lets a dev server point at another local chain, e.g. the user's demo chain on 8901.
