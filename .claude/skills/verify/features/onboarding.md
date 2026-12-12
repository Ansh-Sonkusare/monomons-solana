# Onboarding, Codex and tips

Fresh browser profile (clear `localStorage`), a validator started by `launch.sh`, no wallet connected.

1. Load the app. After about a second the welcome dialog opens. Esc or "Skip for now" closes it. "Play instantly (burner)" connects the burner wallet.
2. The "Your first steps" panel (bottom left) ticks from chain state only. Fund the burner address with SOL (Wallet, Airdrop) and test USDC, press Register, buy MONO, press Summon x1, win a PvE fight. Each tick appears when the snapshot shows it. A lost fight does not tick.
3. `?` (bottom left) opens the help menu: How to play, Your first steps, Codex, Tip for this screen. Codex is ten pages. Arrow keys turn pages, Esc closes, Tab stays inside the dialog.
4. Each screen shows one dismissible tip the first time it opens. State lives in `localStorage["monomons-onboarding-v1"]`.
5. A player who is already connected and registered (the seeded demo and rival wallets) never sees the welcome, tips or checklist unless they open them from the `?` menu. Open it from code with `dispatchEvent(new CustomEvent("monomons:guide", { detail: "welcome" | "codex" | "steps" }))`.

A fresh burner has no test USDC on a local validator. Mint some to its address with the validator's USDC mint authority (`scripts/localnet/.keys/admin.json`) to stand in for the devnet faucet.
