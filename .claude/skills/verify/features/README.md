# Monomons feature map

One file per user-facing feature of the web app (`app/`). Each says how a player reaches it, how to drive it with Playwright (`app/e2e/e2e.mjs` style, burner wallets injected via localStorage), and what end state proves it. `../drive.sh` covers all of them except a revealed pull and a resolved PvE round, which need devnet.

| Feature | File | Local? |
|---|---|---|
| Wallet: register, buy MONO | [wallet.md](wallet.md) | yes |
| Collection and marketplace | [marketplace.md](marketplace.md) | yes |
| Arena PvP duel | [pvp.md](pvp.md) | yes |
| Arena PvE fight | [pve.md](pve.md) | start + timeout only |
| Banner pull and reveal | [banner.md](banner.md) | devnet only |
