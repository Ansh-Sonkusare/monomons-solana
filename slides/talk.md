# Monomons demo-day talk

Length 4:45 for 5 slides. Open `monomons-demo-day.html` in a browser, press F11, and advance with the right arrow. The times are cumulative. Speak about 150 words a minute, which is what the word counts below assume.

Before you start, fill the two placeholders: slide 3 shows `<DEVNET_PROGRAM_ID>` and slide 4 shows `TBD` for the devnet result. Replace both in the HTML once the deploy is done.

## Slide 1. Problem (0:00 to 0:40)

"Gacha games make billions, and players own nothing. The publisher sets the odds in private. It can print more of any hero, which makes your pull worth less. It can nerf the card you paid for. And you can't sell it to another player. I wanted to see what a gacha looks like when the rules are public and enforced by code."

## Slide 2. Solution (0:40 to 1:30)

"This is Monomons. Every banner is a deck with a fixed supply for each hero. A card is numbered, like number 17 of 107. A hero's stats freeze when a banner lists it, so nobody can nerf a card after you pull it. Pity works the way Genshin players expect. It is soft at pull 74, hard at 90, and a 50/50 for the featured hero.

The whole economy runs on one token, MONO. USDC only buys MONO. You sell heroes to other players in MONO, and the program sends 5% of each sale to a season vault that pays top ranked players. A new player gets three free loaner heroes, so they can fight on day one. And the heroes fight: 3v3 matches, on chain, with ranked Elo on top."

## Slide 3. Architecture (1:30 to 2:30)

"It is one Anchor program with 45 instructions and 17 account types. The React app builds transactions, and the player's wallet signs them.

Randomness comes from the SlotHashes sysvar. A pull commits to a slot 8 slots ahead, anyone can reveal it, and the cards go to the player who paid. I switched to this when Switchboard's devnet oracles went offline for 63 days. A skipped slot re-rolls. An unrevealed pull can be forfeited, and the MONO stays burned.

In a match, both players commit a hash of their move and a secret salt, then reveal. Nobody can copy a commit, and a player who doesn't reveal loses."

## Slide 4. Demo (2:30 to 4:00)

Switch to the live app for the first minute, then come back to the slide. If the app is not ready, stay on the slide and narrate the two screenshots.

1. Wallet tab (0:08). Click Register. Point at the three loaner heroes.
2. Summon tab (0:20). Click Summon x10 and reveal all. Say: "This is one random value for ten cards. The stock counter dropped on chain."
3. Collection tab (0:12). List a hero for 50 MONO. In the second browser profile, buy it. Say: "The seller gets 47.5, and 2.5 goes to the season vault."
4. Match tab (0:15). Show a 3v3 match and point at Lock in. Say: "My choice is hidden until both of us lock in."
5. Slide again (0:35).

"The program has 205 LiteSVM tests. A separate black-box suite talks to it over RPC, the way a real client does. It covers summon, the market, ascend, fuse, PvE, a staked 3v3 match and a ranked match. It passes 25 of 25 on a local validator, and `<N> of <N>` on devnet." Play the recorded devnet run here if you have one, cut to 20 seconds.

"I also ran 20 bots through 114 ranked matches. Ratings stay zero-sum and smart play beats random play. It also showed that the higher-rarity team wins 76% of uneven matches. That is by design, and it is a real cost."

## Slide 5. What's next (4:00 to 4:45)

"What you have to trust today: one slot leader could try to bias one slot's hash, and I hold the upgrade authority. That is fine on devnet. Before mainnet, I would move to a VRF oracle, put the upgrade key behind a multisig with a timelock, and get an audit. I would also make Stardust-minted heroes untradable, so free wallets can't mint supply to sell, and bucket ranked matches by team cost. Everything else, the supply, the odds, the pity and every match result, anyone can check on chain. Thank you."

## If you run long

Cut the Collection step in the demo (12 seconds) and the bot-league paragraph (20 seconds). The slide 5 script stays whole.
