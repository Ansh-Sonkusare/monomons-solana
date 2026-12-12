# Wallet: register and buy MONO

## Sub-features
- Connect modal (header **Connect wallet**): Wallet Standard wallets found in the browser (Phantom, Solflare, Backpack and others), "Not installed" links, **Play instantly (burner)**, and on a local chain the Demo player and Rival. Connected header: sigil, short address, balances, menu (copy address, Explorer, switch wallet, disconnect). The last wallet is remembered (`localStorage["monomons-wallet"]`, plus `monomons-adapter` for the adapter's choice) and reconnects on load.
- Banners: wrong network (RPC genesis hash is not devnet; a milder note on a local chain), a wallet that does not list `solana:devnet`, and low SOL (under 0.05) with a faucet.solana.com link and, for burners, the Airdrop button.
- **Get 50 test USDC** (Wallet balances row, and under the MONO shop when USDC is short): devnet or local only, one click a minute. It mints with `keys/devnet/usdc-faucet.json`, the test USDC mint authority; `seed-v4.mjs` hands the local mint's authority to that key.
- SOL airdrop button (burner and demo wallets).
- `register`: creates the player record and lends the three loaner heroes. The starter grant is 0 (free wallets would farm it). The seeded demo and rival players are already registered.
- `buy_mono`: 50 MONO for 5 USDC (1 MONO = 0.10 USDC), USDC goes to the treasury. This is the only place the UI shows USDC (the shop's `You pay` line and its not-enough message).

## How to get to it (user POV)
Open the app as demo, click the **Wallet** tab, then **Buy 50 MONO**.

## Driving it with Playwright
`tab(p, "Wallet")`, then `act(p, p.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO")`. `act` waits for `.status` to read `<label>: done`.

Proof: the page shows `150.00` MONO; on chain, `spl-token -u http://127.0.0.1:8999 accounts --owner <player>` shows 150 MONO and 995 USDC.

## Gotchas
- `seed-v4.mjs` funds both players with SOL and 1,000 test USDC. A fresh wallet without that cannot buy MONO (the shop reads `Not enough USDC`).

## Wallet Standard path without an extension
`app/e2e/wallet.mjs` registers a dev-only test wallet (`app/src/devwallet.ts`, only in `vite dev`, query `?devwallet=new|demo|rival`, optional `&devchains=mainnet`, `&devreject=1`) and takes a brand-new player through connect, faucet, register, buy MONO and a summon, then checks the rejected-signature message:

```sh
APP_URL=http://localhost:5183/ RPC_URL=http://127.0.0.1:8999 SHOTS=.verify-evidence/wallet CHROME="$CHROME" node app/e2e/wallet.mjs
```
Run it on a fresh `launch.sh` stack (it uses the app on the same port).
