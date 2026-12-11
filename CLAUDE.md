# Monomons — Turbin3 Capstone (Solana / Anchor)

> Current status, decisions and next steps: see `docs/STATUS.md`. Devnet keys: `keys/devnet/`.

## What this is
Monomons is a gacha game on Solana where players **own what they pull**. Characters drop from banners that have a **fixed supply per rarity tier**. Switchboard VRF decides each pull. A character can only change hands through **our own marketplace**.

This repo is the **on-chain program** for the Turbin3 Q4 2026 Builders Cohort capstone (Collectibles track). The source of truth is the Assignment 2 program spec: 9 use cases, 45 requirements, 9 instructions and 7 account types. Everything below comes from that spec. If the code needs to differ from it, **stop and ask**. Do not change the scope on your own.

An earlier prototype ran on Monad testnet (github.com/Ansh-Sonkusare/monomons). It is EVM code, so use it for game context only. Do not port it.

## Scope
**In scope:** platform setup, banners, registration with a starter grant, buying MONO with USDC, pull and reveal, and the list / cancel / buy marketplace.

**Also in scope (v3 addition, see "Battle system" below):** fully on-chain battles, both PvP and PvE. Battles are turn-based, use MONO wagers, and use character stats rolled at reveal.

**Out of scope. Do not build any of these:**
- Printing physical cards
- Character art and metadata
- Withdrawals (fees go straight to the admin's USDC token account)
- Metaplex NFTs (characters are **plain program accounts** with an `owner` field)
- Referee-signed battle rewards
- Changing a listing's price (the seller cancels and relists instead)
- Minting MONO as battle rewards (winners are paid from escrow and the arena vault, never from new mints)

> The battle system is **not** in the Assignment 2 spec I defended. It's a v3 extension. Build the core loop first (build order steps 1–5) and keep those tests green before you start on battles.

## Economics and test constants
| Thing | Value |
|---|---|
| Starter grant | 100 MONO |
| MONO price | 1 MONO = 0.10 USDC |
| Pull price (test banner) | 10 MONO |
| Resale fee | 5% (500 bps), max 20% (2,000 bps) |
| Test banner tiers | Common 70% / 700 · Rare 20% / 200 · Epic 8% / 80 · Legendary 2% / 20 |

- Pulls **burn** MONO.
- Resales are paid in **USDC**: the seller gets price − fee and the treasury gets the fee.
- Tier bands on the randomness roll (0–9,999 bps) are cumulative in tier order. Common is 0–6,999, Rare is 7,000–8,999, Epic is 9,000–9,799 and Legendary is 9,800–9,999. A roll at 85% gives Rare.

## Accounts (PDAs)
```rust
// ["config"]  created by IX-01, read by all
pub struct Config {
    pub admin: Pubkey,
    pub treasury: Pubkey,      // admin's USDC token account
    pub usdc_mint: Pubkey,
    pub mono_price: u64,       // USDC base units per 1 MONO
    pub starter_grant: u64,    // MONO base units
    pub resale_fee_bps: u16,   // max 2,000 (20%)
    pub bump: u8,
}

// ["mono_mint"]  SPL mint, authority = config PDA. Created by IX-01.

// ["banner", banner_id (u64 LE)]  created by IX-02, updated by IX-05 and IX-06
pub struct Banner {
    pub banner_id: u64,
    pub price: u64,            // MONO per pull
    pub tiers: [Tier; 4],      // Common, Rare, Epic, Legendary
    pub total_supply: u32,
    pub pending: u32,          // pulled but not revealed
    pub bump: u8,
}
pub struct Tier {
    pub odds_bps: u16,         // all four add up to 10,000
    pub supply: u32,           // fixed once created
    pub minted: u32,
}

// ["player", wallet]  created by IX-03
pub struct Player { pub wallet: Pubkey, pub bump: u8 }

// ["pull", randomness_account]  created by IX-05, updated by IX-06
// Seeding by the randomness account means one randomness request gives exactly one pull.
pub struct Pull {
    pub player: Pubkey,
    pub banner: Pubkey,
    pub randomness: Pubkey,
    pub revealed: bool,
    pub bump: u8,
}

// ["character", pull]  created by IX-06, updated by IX-07, IX-08, IX-09
pub struct Character {
    pub owner: Pubkey,
    pub banner: Pubkey,
    pub tier: u8,
    pub listed: bool,
    // v3 battle fields
    pub stats: Stats,          // rolled at reveal, never changes after that
    pub in_battle: bool,       // locked while in a battle; can't be listed or bought
    pub bump: u8,
}
pub struct Stats { pub hp: u16, pub atk: u16, pub def: u16, pub spd: u16 }

// ["listing", character]  created by IX-07, closed by IX-08 or IX-09
pub struct Listing { pub seller: Pubkey, pub price: u64 /* USDC base units */, pub bump: u8 }
```

## Instructions
| IX | Name & args | Signer | Key accounts | CPIs | Errors |
|---|---|---|---|---|---|
| 01 | `initialize(mono_price: u64, starter_grant: u64, resale_fee_bps: u16)` | Admin | config (init), mono_mint (init), usdc_mint, treasury | none (account creation only) | AlreadyInitialized, FeeTooHigh |
| 02 | `create_banner(banner_id: u64, price: u64, tiers: [(u16, u32); 4])` | Admin | config, banner (init) | none | NotAdmin, BadOdds |
| 03 | `register()` | Player | config, player_record (init), mono_mint (mut), player_mono (init_if_needed ATA) | ATA create; Token `mint_to`, signed by the config PDA | AlreadyRegistered |
| 04 | `buy_mono(amount: u64)` | Player | config, player_usdc, treasury, mono_mint, player_mono | Token `transfer` player → treasury; Token `mint_to`, signed by the config PDA | NotEnoughUsdc, WrongTreasury |
| 05 | `pull()` | Player | banner (mut), pull (init), randomness_account, mono_mint, player_mono | Token `burn`. Switchboard is **read only, no CPI** | SoldOut, NotEnoughMono, RandomnessAlreadyRevealed |
| 06 | `reveal()` | **Any wallet** | revealer, puller (must equal `pull.player`), banner, pull, randomness_account, character (init) | none | WrongPuller, RandomnessNotReady, AlreadyRevealed |
| 07 | `list(price: u64)` | Owner | character, listing (init) | none | NotOwner, AlreadyListed, ZeroPrice |
| 08 | `cancel()` | Seller | character, listing (close to seller) | none | NotSeller |
| 09 | `buy(expected_price: u64)` | Buyer | config, character, listing (close to seller), seller, buyer_usdc, seller_usdc, treasury | Token `transfer` ×2 (buyer → seller, buyer → treasury) | PriceChanged, BuyingOwnListing, NotListed, WrongTreasury |

## Behaviour that matters (from the requirements and the red team)
- **Treasury check:** IX-04 and IX-09 must check `treasury == config.treasury` and fail with `WrongTreasury` if it doesn't match. This is a real exploit the red team found: without the check, an attacker can buy MONO by paying themselves.
- **Anyone can reveal.** The character always goes to `pull.player`, whoever signs the reveal. This stops people from locking supply by never revealing.
- **Supply accounting:** `pull` checks `sum(minted) + pending < total_supply`, then does `pending += 1`. `reveal` does `pending -= 1` and `tier.minted += 1`.
- **Sold-out tier on reveal:** award the nearest **lower** tier that still has supply. If no lower tier has supply, award the nearest **higher** one. Example: Legendary is sold out, the roll lands on Legendary, so the player gets an Epic.
- **Randomness:** use Switchboard On-Demand.
  - `pull` rejects a randomness account whose value is already revealed. This follows the standard pattern of checking `seed_slot` against the current slot.
  - `reveal` rejects randomness that isn't ready yet (`get_value` fails).
  - `reveal` must use the same randomness account stored on the pull.
- **Buy:** fee = `price * fee_bps / 10_000`, rounded down. The seller gets `price - fee`. Reject the buy if `listing.price != expected_price`, if buyer == seller, or if the character isn't listed. On success, set `character.owner = buyer`, set `listed = false` and close the listing.
- **Re-init:** a second `initialize` must fail and change nothing.
- **Odds:** banner odds must add up to exactly 10,000 bps.

## Battle system (v3)

### Stats (rolled in `reveal`)
`reveal` takes the 32-byte VRF value and uses different slices of it for different things:
- `bytes[0..8]` picks the tier, exactly as before.
- `bytes[8..16]`, `[16..24]`, `[24..32]` and a hash of the value roll `hp`, `atk`, `def` and `spd`.
- Each stat is rolled uniformly within its tier's range.

Default ranges (tune these later; put them in a constants file):

| Tier | HP | ATK | DEF | SPD |
|---|---|---|---|---|
| Common | 80–100 | 10–14 | 8–12 | 8–12 |
| Rare | 95–115 | 13–17 | 10–14 | 10–14 |
| Epic | 110–130 | 16–20 | 12–16 | 12–16 |
| Legendary | 125–150 | 19–24 | 14–19 | 14–19 |

The tier rule is unchanged. If a tier is sold out and the character falls back to another tier, its stats use the tier it is actually **awarded**.

### Combat rules (same for PvP and PvE)
There are three moves:
- **Attack** deals `max(1, atk − def/2)` damage.
- **Special** deals `max(1, 2·atk − def/2)` damage. Each side can use it **once per battle**.
- **Guard** deals no damage and halves the next damage that side takes.

Turn order:
- Turns alternate. Higher `spd` goes first. If speed is tied, the challenger (or the player, in PvE) goes first.
- HP is copied from the character's stats into the battle at the start and only tracked in the battle account. The character's stats never change.
- When a side's HP reaches 0, the battle ends and settles in the same instruction.

Timeouts:
- Each turn has a deadline: `config.turn_timeout_slots` (default 150, about 60 seconds).
- After the deadline, **anyone** can call `claim_timeout`. The side that was supposed to move loses.
- This stops anyone from stalling a battle forever, the same reason anyone can call `reveal`.

### PvP: deterministic, no VRF
- Both players can see everything and moves alternate, so PvP needs no randomness and no commit/reveal.
- Wager flow: the challenger escrows `wager` MONO, and the accepter escrows the same amount.
- Payout: the winner gets `2·wager − fee`. The fee is `2·wager · config.battle_fee_bps / 10_000` and goes to the **arena vault**.

### PvE: needs randomness every turn
- The enemy's move is picked by VRF. Otherwise players could work out a winning line in advance and drain the vault.
- Each turn has two steps, following the same pattern as pull and reveal:
  1. `commit_pve_turn(move)`: the player locks in a move together with a fresh, unrevealed Switchboard randomness account.
  2. `resolve_pve_turn`: **anyone** can call this once the randomness is ready. It applies the player's move, then the enemy's move picked from the randomness.
- **Win:** the player gets their wager back plus a reward of `min(wager · enemy.reward_bps / 10_000, vault balance)`, paid from the arena vault.
- **Loss:** the wager goes to the arena vault.
- The vault is funded by PvP fees and PvE losses. It never mints MONO, so REQ-44 still holds without changes.

### New and changed accounts
```rust
// Config gets new fields (initialize takes them as extra args):
//   battle_fee_bps: u16 (max 2,000), turn_timeout_slots: u64

// ["arena_vault"]  MONO token account, authority = config PDA. Created by initialize.

// ["enemy", enemy_id]  created by create_enemy (admin only)
pub struct Enemy {
    pub enemy_id: u64,
    pub stats: Stats,
    pub reward_bps: u16,       // reward as a % of the wager on a win
    pub min_wager: u64,
    pub max_wager: u64,        // caps how much the vault can be drained per battle
    pub bump: u8,
}

// ["battle", challenger_character]  one active battle per character
pub struct Battle {
    pub mode: u8,              // 0 = PvP, 1 = PvE
    pub status: u8,            // Open, Active, AwaitingRandomness (PvE), Finished
    pub challenger: Pubkey,
    pub challenger_char: Pubkey,
    pub opponent: Pubkey,      // PvP: accepter (default = open challenge); PvE: default
    pub opponent_char: Pubkey, // PvP only
    pub target: Option<Pubkey>,// PvP: only this wallet may accept, if set
    pub enemy: Pubkey,         // PvE only
    pub wager: u64,            // per side
    pub hp: [u16; 2],          // [challenger, opponent/enemy]
    pub special_used: [bool; 2],
    pub guarding: [bool; 2],
    pub to_move: u8,           // 0 or 1
    pub turn: u16,
    pub deadline_slot: u64,
    pub pending_move: u8,      // PvE: move committed this turn
    pub pending_randomness: Pubkey, // PvE
    pub winner: u8,            // set when Finished
    pub bump: u8,
}

// ["battle_escrow", battle]  MONO token account, authority = config PDA
```

### New instructions
| IX | Name & args | Signer | Does | Errors |
|---|---|---|---|---|
| 10 | `create_enemy(enemy_id, stats, reward_bps, min_wager, max_wager)` | Admin | Creates an enemy | NotAdmin |
| 11 | `create_challenge(wager, target: Option<Pubkey>)` | Owner | Locks the character and escrows the wager | NotOwner, CharacterListed, AlreadyInBattle, NotEnoughMono, ZeroWager |
| 12 | `cancel_challenge()` | Challenger | Only while Open. Refunds the wager, unlocks the character, closes the battle | NotChallenger, NotOpen |
| 13 | `accept_challenge()` | Owner of the second character | Locks the character, escrows the wager, sets first mover and deadline | NotOpen, NotTarget, OwnChallenge, CharacterListed, AlreadyInBattle, NotEnoughMono |
| 14 | `take_turn(mv: u8)` | The player whose turn it is | PvP only. Applies the move; on KO, settles and unlocks both characters | NotYourTurn, TurnExpired, SpecialUsed, BadMove, NotActive |
| 15 | `start_pve(enemy, wager)` | Owner | Locks the character, escrows the wager, sets the deadline | NotOwner, CharacterListed, AlreadyInBattle, WagerOutOfRange, NotEnoughMono |
| 16 | `commit_pve_turn(mv: u8)` | Player | Stores the move and a fresh randomness account | NotYourTurn, TurnExpired, RandomnessAlreadyRevealed, SpecialUsed, BadMove |
| 17 | `resolve_pve_turn()` | Any wallet | Applies the player's move, then the enemy's VRF move; settles if a side is KO'd | RandomnessNotReady, WrongRandomness, NotAwaitingRandomness |
| 18 | `claim_timeout()` | Any wallet | After the deadline, the side to move loses and the battle settles | NotExpired, NotActive |

### Changes to existing instructions
- `reveal` now also rolls stats.
- `list` refuses with `AlreadyInBattle` if `character.in_battle`.
- `buy` never needs a new check: a character in a battle can't be listed, so it can't be bought.

### Battle invariants (fuzz the same way as REQ-41 to REQ-45)
- B1: MONO mint supply is still exactly grants + bought − burned. Battles never mint or burn.
- B2: For every battle, the escrow balance equals the wager × number of sides that have joined, until it settles. After it settles, the escrow is 0.
- B3: A character with `in_battle == true` is never listed, and a listed character never enters a battle.
- B4: A battle pays out exactly once. Its status goes Finished → closed and never goes back.
- B5: The arena vault never pays out more than its balance, and its balance never goes negative.
- B6: Every Active battle can be finished. Either a move is possible, or after `deadline_slot` a `claim_timeout` succeeds.
- B7: Battles never change a character's `owner`, so REQ-43 still holds.

### Battle open decisions: ask before assuming
1. **Stat ranges and damage formula.** The numbers above are placeholders. Should balance tuning live in `Config`, or stay as constants?
2. **PvE house edge.** What `reward_bps` and enemy stats keep the vault from draining over time? Suggestion: simulate 10,000 PvE battles off-chain before you pick values.
3. **Rent.** Who pays rent for a battle account, and who gets it back when the account closes? Suggestion: the challenger pays and gets it back.
4. **Spectating and history.** Should finished battles be closed for the rent, or kept on-chain as a record? Suggestion: close them and emit an event with the result.

## Invariants: fuzz-tested after every action
1. No tier ever has more characters than its `supply`.
2. For every banner, `minted + pending ≤ total_supply`.
3. A character's owner only changes through a successful `buy` of its listing.
4. MONO total supply always equals grants + MONO bought − MONO burned by pulls.
5. USDC only ever moves to the treasury or to the seller of a bought listing, and every USDC change in an action nets to zero.

The spec's fuzz setups:
- REQ-41: a 5/3/1/1 banner, 500 random pulls and reveals across 10 players.
- REQ-42: a 10-character banner, 500 random pulls and reveals, some revealed late or never.
- REQ-43: 5 wallets, 500 random list / cancel / buy / reveal actions, including list and buy attempts by the wrong wallet.
- REQ-44: 500 random registrations, purchases and pulls, checked against the MONO mint's supply.
- REQ-45: 500 random MONO purchases and character sales.

## Requirements → tests
Each requirement has exactly one Given/When/Then test. Name each test after its REQ ID (e.g. `req_23_reveal_lands_rare_at_85pct`). The full table is in the spec doc. These are the ones that are easy to get wrong:
- REQ-15: a player with 10 USDC buys 50 MONO, then holds 5 USDC, and the treasury gained 5 USDC.
- REQ-20: a banner with 1 character left and 1 pending pull. Another player's pull is refused and their MONO is unchanged.
- REQ-25: B reveals A's pull, and A owns the new character.
- REQ-26: revealing in the same slot as the pull is refused.
- REQ-34 and REQ-35: on a 40 USDC sale, the seller gains 38 and the treasury gains 2.
- REQ-38: the listing goes from 40 to 60 (cancel and relist). A buy expecting 40 is refused and no USDC moves.

## Open decisions: ask before assuming
1. **MONO decimals and price math.** The spec stores `mono_price` as USDC base units per 1 MONO. Suggested: MONO has 6 decimals, `buy_mono(amount)` takes MONO base units, and `cost = amount * mono_price / 10^6` with checked math. Also reject purchases where `cost == 0`.
2. **Mocking randomness in tests.** Switchboard is hard to run locally. Suggested: use LiteSVM or bankrun and inject a fake randomness account with the right owner and layout. If that doesn't work, add a `test-randomness` cargo feature. That feature must never ship in a release build.
3. **Toolchain.** Check the installed `anchor --version` and `solana --version` before you scaffold, and match the `anchor-lang`, `anchor-spl` and `switchboard-on-demand` crate versions to them.

## Suggested build order
1. `initialize` and `create_banner`, with their tests (REQ-01 to REQ-12).
2. `register` and `buy_mono` (REQ-13 to REQ-17).
3. `pull` and `reveal` with mocked randomness (REQ-18 to REQ-27).
4. `list`, `cancel` and `buy` (REQ-28 to REQ-40).
5. The invariant fuzz tests (REQ-41 to REQ-45).
6. Devnet deploy with real Switchboard randomness.
7. Battles: stats in `reveal`, then `in_battle` locking, then PvP (IX-10 to 14, 18), then PvE (IX-15 to 17), then invariants B1 to B7.
8. Redeploy to devnet and play a full PvP and PvE match end to end.

## Conventions
- Anchor, with checked arithmetic everywhere (no bare `+`, `-` or `*` on balances or counters).
- One error variant per error listed above. Keep the names exactly as written.
- Use `has_one` and `constraint` for ownership, admin and treasury checks.
- Every PDA stores its `bump`.
- Commit after each step of the build order.

## Building on this machine
- No anchor CLI. Agave is at `~/.local/share/solana/install/active_release/bin` (add it to PATH).
- Build: `cd programs/monomons && nix shell nixpkgs#rustup -c cargo-build-sbf`.
- Test: `nix shell nixpkgs#rustup -c cargo test` from the repo root. `cargo test` does not rebuild the `.so`, so build first.
- The `switchboard-on-demand` crate does not build for SBF here (its `getrandom` dependency has no SBF backend). `src/randomness.rs` mirrors its `RandomnessAccountData` layout, discriminator, owner check and slot checks instead.
