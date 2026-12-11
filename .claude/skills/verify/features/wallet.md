# Wallet: register and buy MONO

## Sub-features
- Burner or Phantom wallet connect; SOL airdrop button.
- `register`: creates the player record and grants 100 MONO.
- `buy_mono`: 50 MONO for 5 USDC (1 MONO = 0.10 USDC), USDC goes to the treasury.

## How to get to it (user POV)
Open the app, click the **Wallet** tab, click **Register**, then **Buy 50 MONO**.

## Driving it with Playwright
`tab(p, "Wallet")`, then `act(p, p.getByRole("button", { name: "Register" }), "Register")` and `act(p, p.getByRole("button", { name: /^Buy 50 MONO$/ }), "Buy 50 MONO")`. `act` waits for `.status` to read `<label>: done`.

Proof: the page shows `150.00` MONO; on chain, `spl-token -u http://127.0.0.1:8999 accounts --owner <player>` shows 150 MONO and 995 USDC.

## Gotchas
- `launch.sh` funds both players with 5 SOL and 1,000 test USDC. A fresh wallet without that fails Buy with `NotEnoughUsdc`.
- Registering twice fails with `AlreadyRegistered`; launch with a fresh stack to re-run.
