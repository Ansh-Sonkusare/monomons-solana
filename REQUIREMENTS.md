# Requirements and their tests

Each requirement has one Given/When/Then test named after its ID, for example `req_23_reveal_lands_rare_at_85pct`.
Numbering follows the build-order ranges in the Assignment 2 spec. The REQs called out explicitly in the spec (15, 20, 23, 25, 26, 34, 35, 38) sit at their spec numbers.

| ID | Requirement | Test file |
|---|---|---|
| REQ-01 | `initialize` stores admin, treasury, USDC mint, MONO price, starter grant and resale fee | core.rs |
| REQ-02 | `initialize` creates the MONO mint (6 decimals, authority = config PDA) and the arena vault | core.rs |
| REQ-03 | A second `initialize` fails with `AlreadyInitialized` and changes nothing | core.rs |
| REQ-04 | A resale fee above 2,000 bps fails with `FeeTooHigh` | core.rs |
| REQ-05 | A resale fee of exactly 2,000 bps is accepted | core.rs |
| REQ-06 | `create_banner` stores price, tiers and total supply (sum of tier supplies) | core.rs |
| REQ-07 | `create_banner` by a non-admin fails with `NotAdmin` | core.rs |
| REQ-08 | Odds summing to less than 10,000 bps fail with `BadOdds` | core.rs |
| REQ-09 | Odds summing to more than 10,000 bps fail with `BadOdds` | core.rs |
| REQ-10 | A new banner has `minted = 0` on every tier and `pending = 0` | core.rs |
| REQ-11 | A banner ID that already exists cannot be created again | core.rs |
| REQ-12 | Two banners keep separate supply | core.rs |
| REQ-13 | `register` creates the player record and grants 100 MONO | core.rs |
| REQ-14 | A second `register` fails with `AlreadyRegistered` and grants nothing | core.rs |
| REQ-15 | A player with 10 USDC buys 50 MONO, then holds 5 USDC, and the treasury gained 5 USDC | core.rs |
| REQ-16 | `buy_mono` without enough USDC fails with `NotEnoughUsdc` and moves nothing | core.rs |
| REQ-17 | `buy_mono` paying a treasury other than `config.treasury` fails with `WrongTreasury` | core.rs |
| REQ-18 | `pull` burns the banner price in MONO, adds 1 to `pending` and records the pull | core.rs |
| REQ-19 | `pull` without enough MONO fails with `NotEnoughMono` | core.rs |
| REQ-20 | A banner with 1 character left and 1 pending pull refuses another player's pull with `SoldOut`; their MONO is unchanged | core.rs |
| REQ-21 | `pull` with randomness that is already revealed fails with `RandomnessAlreadyRevealed` | core.rs |
| REQ-22 | One randomness account gives exactly one pull | core.rs |
| REQ-23 | A reveal whose roll is at 85% gives a Rare character | core.rs |
| REQ-24 | A roll on a sold-out Legendary tier gives an Epic (nearest lower tier with supply) | core.rs |
| REQ-25 | B reveals A's pull, and A owns the new character | core.rs |
| REQ-26 | Revealing in the same slot as the pull is refused with `RandomnessNotReady` | core.rs |
| REQ-27 | A pull that was already revealed cannot be revealed again (`AlreadyRevealed`) | core.rs |
| REQ-28 | `list` creates the listing and marks the character listed | core.rs |
| REQ-29 | `list` by a non-owner fails with `NotOwner` | core.rs |
| REQ-30 | Listing a listed character fails with `AlreadyListed` | core.rs |
| REQ-31 | Listing at price 0 fails with `ZeroPrice` | core.rs |
| REQ-32 | `cancel` closes the listing, refunds its rent to the seller and unlists the character | core.rs |
| REQ-33 | `cancel` by anyone but the seller fails with `NotSeller` | core.rs |
| REQ-34 | On a 40 USDC sale the seller gains 38 USDC | core.rs |
| REQ-35 | On a 40 USDC sale the treasury gains 2 USDC | core.rs |
| REQ-36 | A buy makes the buyer the owner, unlists the character and closes the listing | core.rs |
| REQ-37 | Buying your own listing fails with `BuyingOwnListing` | core.rs |
| REQ-38 | The listing goes from 40 to 60 (cancel and relist); a buy expecting 40 fails with `PriceChanged` and no USDC moves | core.rs |
| REQ-39 | Buying a character that is not listed fails with `NotListed` | core.rs |
| REQ-40 | A buy paying a fake treasury fails with `WrongTreasury` | core.rs |
| REQ-41 | Fuzz: a 5/3/1/1 banner, 500 random pulls and reveals across 10 players; no tier mints past its supply | fuzz.rs |
| REQ-42 | Fuzz: a 10-character banner, 500 random pulls and reveals, some revealed late or never; `minted + pending <= total_supply` | fuzz.rs |
| REQ-43 | Fuzz: 5 wallets, 500 random list / cancel / buy / reveal actions with wrong-wallet attempts; owners change only through a successful buy | fuzz.rs |
| REQ-44 | Fuzz: 500 random registrations, purchases and pulls; MONO supply = grants + bought - burned | fuzz.rs |
| REQ-45 | Fuzz: 500 random MONO purchases and character sales; USDC only moves to the treasury or a listing's seller, and every action nets to zero | fuzz.rs |

## Battle system (v3)

Battle tests live in `battle.rs`, one test per instruction error and one fuzz test per invariant B1 to B7 (`b1_` to `b7_`).
