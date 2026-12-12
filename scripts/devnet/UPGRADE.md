# Deploy Monomons v4 to devnet

This guide takes you from a built `.so` to a green test suite on devnet. It is a fresh deploy under a new program ID. Version 3 stays at `CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG` and is not touched.

Nothing in this guide has run against devnet. Steps 1 to 4 and 6 ran against a local validator (see [Rehearsal](#rehearsal)). Step 5, the deploy command, did not: `solana program deploy` fails on a local validator for this sbpf version, so check it on devnet and read [If the deploy fails](#if-the-deploy-fails).

## What you need

| Item | Amount |
|---|---|
| Program size | 1,143,624 bytes (`target/deploy/monomons_v4.so` built from this branch with `opt-level = 2`) |
| SOL kept as rent for the program data account | about 7.96 SOL |
| SOL held while the deploy runs (a buffer account of the same size, refunded when the deploy lands) | about 15.9 SOL at the peak |
| Admin SOL for initialize, seeding and test fees | about 1.5 SOL |
| SOL the admin wallet should hold before step 5 | 17.5 SOL |
| Test USDC | None if setup creates its own test mint (the default) |

The rent figure is `(1,143,624 + 45 + 128) bytes x 6,960 lamports`, the same as `solana rent 1143669`. The workspace release profile builds at `opt-level = 2`, which is 3.7% smaller than the default 3; `"s"` and `"z"` are smaller still but push the ranked join past the compute budget. It scales with the binary: rebuild, then recompute with `solana rent <size>`. The earlier estimate of about 4.6 SOL was for a 649 KB build that predates the arena, ranked and economy code.

Devnet airdrops give 1 to 5 SOL at a time and are rate-limited, so collecting 17.5 SOL takes several requests or the web faucet at https://faucet.solana.com. Release the SOL you do not need afterwards: the buffer refund returns about 8 SOL to the admin.

## Steps

1. Build the program and the IDL.

   ```sh
   cd programs/monomons-v4 && cargo-build-sbf && cd ../..
   python3 scripts/build-idl.py monomons-v4
   ```

2. Pick the admin wallet. It pays for everything and becomes the upgrade authority and the config admin. Use a fresh keypair stored outside the repository, not a key you use elsewhere.

   ```sh
   solana-keygen new -o ~/.config/solana/monomons-v4-admin.json
   solana config set -u devnet -k ~/.config/solana/monomons-v4-admin.json
   solana airdrop 5   # repeat until the balance reads 17.5 SOL
   ```

3. Check the program ID. `declare_id!` in `programs/monomons-v4/src/lib.rs` fixes it at build time, and `keys/v4/program.json` is the matching keypair.

   ```sh
   solana-keygen pubkey keys/v4/program.json   # must equal "address" in idl/monomons-v4.json
   ```

   If the two differ, the deployed program rejects every instruction with `DeclaredProgramIdMismatch`. To use a different ID, change `declare_id!` and rebuild.

4. Confirm the balance.

   ```sh
   solana balance
   ```

5. Deploy.

   ```sh
   solana program deploy target/deploy/monomons_v4.so --program-id keys/v4/program.json --max-len 1143624 -u devnet
   ```

   Copy the program ID from the output. Put it into `README.md` in place of `<DEVNET_PROGRAM_ID>`.

6. Initialize and seed the program. `setup.ts` is idempotent, so you can run it again after a failure. It creates the config, the MONO mint, the season vault, 16 heroes and 7 enemy heroes, banners 1 and 2, 7 PvE enemies, 3 cosmetics, the fuse rewards, the loaner trio and season 1.

   ```sh
   cd scripts/devnet && npm install
   export RPC_URL=https://api.devnet.solana.com ANCHOR_WALLET=$HOME/.config/solana/monomons-v4-admin.json
   npm run setup
   ```

   Setup creates a 6-decimal test USDC mint that the admin controls, so the suite can fund its own wallets. To use Circle's devnet USDC instead, set `USDC_MINT` before the first run and make sure the admin holds at least 70 USDC (get it from https://faucet.circle.com). The mint is fixed when `initialize` runs.

7. Run the suite.

   ```sh
   npm test
   ```

   It takes 5 to 10 minutes (9 minutes on the recorded local run): summons wait 8 slots each, the PvE battle plays several rounds, and the two 3v3 matches are played move by move. Expect `# pass 25` and `# fail 0`. Wait for the result, then take the README screenshot of the terminal and save it as `docs/screenshots/devnet-tests.png`. Save the output with `npm test 2>&1 | tee ../../docs/evidence/devnet-suite-devnet.txt`.

8. Fill in the README: the program ID, the Explorer link and the screenshot. Delete the `<DEVNET_TEST_SCREENSHOT>` line.

## If the deploy fails

- `insufficient funds for spend`: the admin needs the full amount above at the peak. Check `solana balance`, top up, and run the same command again. A failed deploy leaves a buffer account behind that holds SOL. List it with `solana program show --buffers`, and either resume with `--buffer <address>` or reclaim it with `solana program close <address>`.
- Transaction errors that mention the sbpf version, or `invalid ELF`: build with the `cargo-build-sbf` that ships with the same Agave release as `solana`. A mismatched build tool is the usual cause.
- Slow or dropped writes: add `--use-rpc` or retry. The deploy sends about 1,000 write transactions.
- `solana program deploy` rejects the program on a local validator for this build. That is why the local rehearsal loads the program with `--bpf-program` and does not use this command.

## Suite settings

| Variable | Default | Meaning |
|---|---|---|
| `RPC_URL` | `https://api.devnet.solana.com` | Cluster to test |
| `PROGRAM_ID` | the address in `idl/monomons-v4.json` | Program to test |
| `ANCHOR_WALLET` | `~/.config/solana/id.json` | Admin keypair. It must be the config admin. |
| `USDC_MINT` | a new test mint | Setup only. USDC mint used at `initialize`. |

The suite needs about 2 SOL in the admin wallet for funding the two burner wallets and returns what the burners do not spend. If the admin is not the USDC mint authority, it also needs about 70 USDC in its USDC account.

## Rehearsal

`scripts/devnet/local.sh` runs steps 6 and 7 against a throwaway `solana-test-validator` that loads the `.so` with `--bpf-program`. It uses ports from 9910 up (set `PORT` to move them), stops only the validator it started, and deletes its ledger. The recorded output is in `docs/evidence/devnet-suite-localnet.txt`.

```sh
cd scripts/devnet && npm install
OUT=../../docs/evidence/devnet-suite-localnet.txt ./local.sh
```

## Upgrading the program later

An upgrade keeps the program ID and the accounts. Build, then run `solana program deploy target/deploy/monomons_v4.so --program-id <id> -u devnet` with the admin wallet, which is the upgrade authority. If the binary grows, the deploy extends the program data account and the admin pays the extra rent. Run `npm test` again afterwards. An account layout change breaks existing accounts, so close or migrate them first.

## Recorded devnet deploy (Dec 12)

- Program `JAQCdpdYMFwXgSZGAmd52986gNteKSPVzJGg5JuxMcsu`, ProgramData `3Qp8XHM7UjLTapdb87R6doHMb1aHbjugc3uNer1saNB7`, upgrade authority `3M6b2yjhEFPnqmsWxbTzhACNbPMxDWTUDXa6wNWYHPY2`.
- The ProgramData account holds 2.95 SOL on devnet, well under the local estimate above. The admin went from 17.98 to about 15.03 SOL.
- The first deploy over the public RPC stopped with `Max retries exceeded` partway through the writes. Resuming with `--buffer <buffer address> --with-compute-unit-price 10000` finished it.
- The public RPC rate-limits the suite (HTTP 429). Use a dedicated devnet RPC (Helius free tier) through `RPC_URL`. The suite passed 25 of 25 that way.

## Recorded devnet upgrade (Dec 12): usernames and ranked tuning

- Build with `cargo-build-sbf --arch v3`. Devnet rejects the default sBPF v0 build with "Detected sbpf_version required by the executable which are not enabled"; the live program is v3 (ELF `e_flags` 3).
- The binary grew, so `solana program extend <program id> <bytes> -k <admin>` ran first. Wait a slot after extending: an upgrade in the same slot fails with `invalid account data`.
- Then `solana program deploy target/deploy/monomons_v4.so --program-id keys/v4/program.json --upgrade-authority <admin> --with-compute-unit-price 10000`.
- Season 1 stays open. Ranked profiles and queues changed layout (`recent` is now 32 short keys, plus `tier_held`); `rating` sits before the changed fields, so soft resets from old profiles still read correctly.
