---
name: verify
description: Drive the Monomons web app (app/, Vite + React) against a private local Solana validator running the monomons program, with two burner players in Chromium, and capture screenshots as proof. Use to prove any change to the program, IDL, or app works end to end (register, buy MONO, marketplace, PvP duel, PvE), or when asked to run, test, or screenshot the game.
---

# verify: Monomons on a local validator

The user-facing surface is the web app in `app/` (four tabs: Banner, Collection, Arena, Wallet). It talks to the on-chain program through `VITE_RPC_URL`. This skill stands up a **private** stack (own validator, own ports, own state dir), seeds it, and drives it with the existing Playwright harness `app/e2e/e2e.mjs`.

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

1. Picks the program binary: `$VERIFY_SO`, else `target/deploy/monomons.so`, else `solana program dump -u devnet` of the IDL's address into the state dir.
2. `node app/e2e/fixtures.mjs` in the state dir: two burner players A and B plus five preloaded `Character` accounts (A: Common, Rare, Epic, Legendary; B: Common), written as `accounts/*.json` and `wallets.json`.
3. `solana-test-validator --reset` on RPC `127.0.0.1:8999` (websocket 9000, gossip 9001, faucet 9999, dynamic 9099-9199) with `--bpf-program` and `--account-dir`. Ready = `getHealth` returns ok.
4. Fresh admin key, airdrop, then `scripts/devnet/setup.ts` with `RPC_URL`/`ANCHOR_WALLET` pointed at the local stack. It runs from the state dir, so its `deployment.json` lands there and the committed devnet one is untouched. Creates a test USDC mint, `initialize`, the Genesis banner and the four enemies. Ready = `setup done` in `setup.log`.
5. `fund.mjs`: 5 SOL and 1,000 test USDC to each player.
6. Vite on `localhost:5183` with `VITE_RPC_URL` set and `--bypass-lock` (Vite otherwise refuses a second dev server for the same project). Ready = the page serves `<div id="root">`.

Ports and paths are overridable: `VERIFY_RPC_PORT`, `VERIFY_APP_PORT`, `VERIFY_STATE` (default `$TMPDIR/monomons-verify`), `VERIFY_EVIDENCE` (default `.verify-evidence/`, gitignored), `CHROME`. `launch.sh` refuses to start if its ports are taken or its state dir already has a `pids` file, so it never drives someone else's validator or dev server (the user often has one on 8899/5173).

Requirements: Agave CLI at `~/.local/share/solana/install/active_release/bin`, `node`, `npm install` already done in `app/` and `scripts/devnet/`, Google Chrome.

## Doctor

Run `doctor.sh` first whenever anything looks off. It checks: each pid launch.sh recorded is alive, RPC healthy, the program account is executable, `setup.ts` finished, Vite serves, Chrome exists. Logs to read on failure: `$VERIFY_STATE/validator.log`, `ledger/validator*.log` (panics such as port binds), `setup.log`, `vite.log`.

## Drive

Default proof: `drive.sh` runs `app/e2e/e2e.mjs` from the state dir (it reads `wallets.json` from the cwd). The journey: both players register, A buys 50 MONO (balance 150.00), A lists / cancels / relists the Epic, B buys it, A challenges B (targeted then cancelled, then open), B accepts, the duel is played to Victory/Defeat, the PvE tier cap is shown, A fights the Slime and claims the timeout. It exits non-zero on any page error, console error, or failed transaction.

For a single feature, write a short Playwright script in the same style. Wallet injection (no extension): before page load set `localStorage["monomons-burner"] = JSON.stringify(secretKeyArray)` and `localStorage["monomons-wallet"] = "burner"` via `context.addInitScript`. Use one browser context per player. Stable handles the app exposes:

- Tabs: `getByRole("navigation").getByRole("button", { name: "Wallet" | "Collection" | "Arena" | "Banner" })`
- Actions finish in `.status` with `"<label>: done"` or `"<label>: failed"`; dismiss with the `Dismiss` button.
- Cards: `.card` filtered by tier text (`Common`, `Rare`, `Epic`, `Legendary`); price input label `Price in USDC`; buttons `List`, `Cancel listing`, `Buy`.
- Arena: label `Opponent address`; buttons `/Challenge with <Tier>/`, `Accept`, `Cancel`, `Attack`, `Guard`, `Special`, `Fight` (row `tr` by enemy name), `Claim timeout`; results in `.notice` matching `Victory|Defeat`.

See `features/` for each journey.

## Evidence

Each `drive.sh` run writes `$VERIFY_EVIDENCE/<YYYYMMDD-HHMMSS>/`: numbered full-page screenshots (`01-banner.png` ... `11-pve-settled.png`) and `run.log` (passed actions, duel result, collected errors). A proof needs the action and its resulting state: a screenshot after the step, plus the on-chain side effect where it matters, e.g. `solana -u http://127.0.0.1:8999 account <pubkey>` or `spl-token balance` for MONO/USDC. Do not prove behavior by calling the program directly from a script when the app has a button for it.

## Cleanup

`cleanup.sh` kills only the pids in `$VERIFY_STATE/pids` (and their children), then deletes the state dir. Evidence in `$VERIFY_EVIDENCE` survives. Run it after every failed launch too.

## Limits

- **Pulls (Banner tab) and PvE rounds need Switchboard on-demand randomness, which a local validator does not have.** Locally you can start a PvE fight and settle it by timeout (`turn_timeout_slots` = 150, about a minute), but not reveal a pull or resolve a PvE round. Prove those on devnet (`scripts/devnet/play.ts`, or the app with the default RPC).
- The binary is whatever `launch.sh` picked. If `target/deploy/monomons.so` is a devnet dump rather than a fresh `anchor build`, you are testing the deployed program, not your working tree. Build first when the program changed.
- v4 (heroes, banners with pity, ability combat) exists only as pure Rust in `programs/monomons/src/v4/` with unit tests (`cargo test -p monomons --lib v4`). No v4 instruction or screen exists yet, so this skill cannot drive it.
