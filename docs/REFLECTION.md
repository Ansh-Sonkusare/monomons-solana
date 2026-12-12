# Monomons: individual reflection

Ansh Sonkusare. Turbin3 Q4 2026 Builders Cohort, Collectibles track.

## What I built

I built Monomons alone. It is a hero-collecting game on Solana where players own what they pull. I wrote the Anchor program, the LiteSVM tests, the devnet setup script and black-box test suite, the React app, the bot league that measures the ranked ladder, and the design docs.

Version 3 was the Assignment 2 spec. It had 18 instructions and 138 passing tests, and it is still live on devnet at `CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG`. Version 4 is the final product, at `JAQCdpdYMFwXgSZGAmd52986gNteKSPVzJGg5JuxMcsu`. It has 46 instructions, 18 account types and 95 errors. It adds ability-based heroes, deck banners with pity, constellations, three free loaner heroes, a 3v3 commit-reveal arena, ranked Elo, and an economy with MONO, Stardust and shards. 221 LiteSVM tests pass, and a 26-test black-box suite passes against a local validator and on devnet (26 of 26).

I directed the work and AI coding agents wrote most of the code. I set the scope and the rules the program enforces, broke the work into units, and ran agents in parallel on separate branches. For each unit I read what came back, reran the tests myself, and decided what to merge. Two independent AI reviews (GPT and Opus) audited the program, and I chose which findings to fix and which to list as known limits. My job was closer to a lead engineer's than a typist's: design, judgment and verification.

## Key decisions and why

**Fixed supply gives real ownership.** A banner is a deck of hero slots, each with its own supply. A card stores only a hero id, a serial and a constellation level. A hero's stats freeze when a banner first lists it, so nobody can nerf a card after someone pulled it.

**Switchboard went down, so I moved to SlotHashes.** On 2026-12-11, no devnet Switchboard oracle had sent a heartbeat in about 63 days, so no pull could finish. I replaced it with the SlotHashes sysvar. A pull commits to a slot 8 slots ahead, and the reveal reads that slot's hash. If a slot is skipped, anyone can re-roll the pull. If nobody reveals before the hash leaves the sysvar, anyone can forfeit it and the MONO stays burned, so dropping a bad result never pays. A slot leader can still bias one slot's hash. That is acceptable on devnet and not on mainnet, and the README says so.

**Commit-reveal stops move-copying in 3v3.** Both players commit a hash of their action and a 32-byte salt, then reveal. The hash binds the program, the match, the round and the side, so a commit cannot be copied. A player who does not reveal loses, so quitting after seeing the other move always costs the match.

**Ranked uses owned heroes.** My first draft let anyone draft from the full roster. I changed it so that pulling is what makes a player competitive, because that is the point of a collecting game. The cost is that rarity decides most uneven matches. My 20-bot league measured 76% for the higher-cost team (57 of 75), and an earlier 100-bot run measured 83%. I kept the design and wrote the number in the README. I added a team cost cap, one ban, three free loaners, and a cap of about 15% on constellation power to keep free players in the game.

**MONO is the only token.** USDC appears only in `buy_mono`. The 5% market fee goes to a season vault in MONO, and the rake from wager matches is 60% burned and 40% to the same vault. Stardust and shards are counters that cannot be transferred. With one token, one invariant covers the economy: supply equals purchases minus burns. The fuzz tests check it after every action.

## What was hard

The randomness outage. Three days before the deadline, the program could not run its core action on devnet. I had to redesign the reveal path without breaking the supply and MONO invariants, then test every forfeit and re-roll edge.

The arena was second. Simultaneous moves need a replayable transcript, a chess clock, and a timeout out of every phase. Writing the black-box suite taught me a third lesson: a mirror match where both sides use the same moves ends in a 60-turn draw, so the suite has one side play better to get a decisive result.

The hardest part for me was making the economy pay without making it unfair. A price rise on pulls alone did not move revenue, so I ran simulations over thousands of seeded runs to compare rarity tiers, a premium banner, market fees, wager tables and cosmetics, and locked the mix that earned the most per player. Then a review found that free Stardust could be farmed with throwaway wallets and sold as paid supply. The fix (Stardust heroes are soulbound) cost about 10% of modelled revenue. I took that trade, because an economy that can be farmed is worth nothing.

## What I learned

- Design for the dependency that fails. Randomness sat behind one module, so the swap did not touch the game rules.
- Write the invariants first and fuzz them.
- On-chain anti-cheat comes from making the cheating move cost more than the fair one. Forfeit on no-reveal and burn on forfeit both work this way.
- A measurement can contradict the design. The league showed rarity winning most matches, and I would rather report that than tune it away.
- Account design is the game design. Keeping a card down to a hero id, a serial and a level, with stats in one frozen `HeroDef`, made supply, trading and balance all simple to reason about.
- Randomness on Solana does not need an oracle for a devnet game, but every free source has a bias. Knowing exactly who can bias SlotHashes, and by how much, matters more than hiding it.
- LiteSVM makes tests fast enough to fuzz invariants after every action. A separate black-box suite on a real validator caught timing bugs LiteSVM never would.
- Working with AI agents is a management skill. The agents were fast, but they reported work as done when it was not. Reading the evidence myself, not the summary, was the part that mattered.

## What I would do next

- Move to a VRF oracle before any mainnet use.
- Put the upgrade authority behind a multisig with a timelock, then get an audit.
- Bucket ranked matches by team cost as well as rating.
- Ship seasons and tournaments, and get legal advice on wager matches.
