# Wallet: register and buy MONO

## Sub-features
- Burner or Phantom wallet connect; SOL airdrop button.
- `register`: creates the player record and lends the three loaner heroes. The starter grant is 0 (free wallets would farm it). The seeded demo and rival players are already registered.
- `buy_mono`: 50 MONO for 5 USDC (1 MONO = 0.10 USDC), USDC goes to the treasury. This is the only place the UI shows USDC (the shop's `You pay` line and its not-enough message).

## How to get to it (user POV)
Open the app as demo, click the **Wallet** tab, then **Buy 50 MONO**.

## Driving it with Playwright
`tab(p, "Wallet")`, then `act(p, p.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO")`. `act` waits for `.status` to read `<label>: done`.

Proof: the page shows `150.00` MONO; on chain, `spl-token -u http://127.0.0.1:8999 accounts --owner <player>` shows 150 MONO and 995 USDC.

## Gotchas
- `seed-v4.mjs` funds both players with SOL and 1,000 test USDC. A fresh wallet without that cannot buy MONO (the shop reads `Not enough USDC`).
