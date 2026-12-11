# Collection and marketplace

## Sub-features
- Your characters (tier, stats, in-battle/listed flags).
- `list` at a USDC price, `cancel` a listing, `buy` another player's listing (5% fee to treasury).

## How to get to it (user POV)
**Collection** tab. Your cards are in the first panel; the marketplace is the second panel.

## Driving it with Playwright
Seller: `card(a, "Epic").getByLabel("Price in USDC").fill("5")`, then the card's **List** button; **Cancel listing** to withdraw. Buyer: `b.locator(".panel").nth(1).locator(".card").filter({ hasText: "Epic" })` then its **Buy** button.

Proof: after Buy, the Epic appears in B's first panel and disappears from A's; on chain the character's `owner` is B, the listing account is closed, A gained 4.75 USDC and the treasury 0.25.

## Gotchas
- Only player A has an Epic in the fixtures (`app/e2e/fixtures.mjs`).
- A character in a battle cannot be listed (`AlreadyInBattle`).
