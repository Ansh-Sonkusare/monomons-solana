# Monomons v4: heroes, abilities and pity

Status: **proposed, awaiting owner sign-off.** This merges four independent candidates (Opus, Sonnet, Haiku, GPT). Opus is the base. The grafts are listed in section 7.

The core shape, in one paragraph. A hero is a **frozen** `HeroDef` PDA holding fixed base stats and three
abilities (basic, skill, burst), each a list of up to three typed `Effect`s. A banner is a **deck**. It holds up to 16 hero slots, each with its own supply and minted count. A draw picks a rarity using the player's pity, then picks a card from that rarity's remaining stock, weighted by stock. A `Character` stores only `hero_id` and `serial`. It has no rolled stats, because the HeroDef is the single source of truth and it can't change once a banner uses it. Pity sits in a per-(player, banner) PDA. That PDA also allows **one in-flight pull at a time**, so reveal order can't be chosen to game pity. A 10-pull is one pull with `count = 10`, one randomness account and one reveal. Each sub-draw's seed comes from `hashv(value, i)`. Duplicates are separate tradable copies, numbered by serial. Combat is fully deterministic in both PvP and PvE. VRF only picks the PvE enemy's move.

---

## 1. Caller usage

### Flow A: admin creates heroes and a limited banner
```ts
// 1. Heroes are data. Editable until a banner uses them, then frozen forever.
await program.methods.createHero(101, {
  rarity: { five: {} },
  stats: { hp: 130, atk: 24, def: 14, spd: 16 },
  kit: {
    basic: { cooldown: 0, cost: 0, effects: [{ damage: { pctAtk: 100, pierceBps: 0, lifestealBps: 0 } }, { none: {} }, { none: {} }] },
    skill: { cooldown: 2, cost: 0, effects: [{ damage: { pctAtk: 80, pierceBps: 0, lifestealBps: 0 } }, { dot: { pctAtk: 40, turns: 3 } }, { none: {} }] },
    burst: { cooldown: 0, cost: 80, effects: [{ damage: { pctAtk: 150, pierceBps: 0, lifestealBps: 0 } }, { dot: { pctAtk: 80, turns: 3 } }, { none: {} }] },
  },
}).accounts({ admin, config, hero: heroPda(101) }).rpc();
// ...repeat for the roster (section 4)...

// 2. Banner = deck of hero slots. Every HeroDef is passed (writable) so the banner can check rarity and lock it.
await program.methods.createBanner(new BN(2), {
  price: new BN(10 * MONO), startTs: new BN(t0), endTs: new BN(t0 + 21 * DAY),
  featured: 101,                                   // must be a 5★ slot in this banner
  slots: [{ heroId: 101, supply: 107 }, { heroId: 102, supply: 18 }, { heroId: 103, supply: 18 }, { heroId: 104, supply: 17 },
          /* 4★ */ { heroId: 201, supply: 217 }, /* … ×6 = 1300 */  /* 3★ */ { heroId: 301, supply: 1424 } /* … ×6 = 8540 */],
}).accounts({ admin, config, banner: bannerPda(2) })
  .remainingAccounts(heroIds.map(id => ({ pubkey: heroPda(id), isWritable: true, isSigner: false })))
  .rpc();
```

### Flow B: a player does a 10-pull with pity
```ts
// tx 1, slot N: create the Switchboard randomness request, then pull.
// Pull burns 10 × 10 MONO, reserves 10 of the banner's supply and sets pity.in_flight = pull.
await program.methods.pull(10).accounts({ player, banner, pity: pityPda(banner, player), pull: pullPda(rng),
  randomnessAccount: rng, monoMint, playerMono }).preInstructions([sbCommitIx]).rpc();

// tx 2, later: the oracle reveals, and anyone calls reveal in the same slot.
// 10 character PDAs are passed as remaining accounts: ["character", pull, i] for i in 0..10.
await program.methods.reveal().accounts({ revealer, puller: player, banner, pity, pull, randomnessAccount: rng })
  .remainingAccounts(range(10).map(i => ({ pubkey: charPda(pull, i), isWritable: true, isSigner: false })))
  .preInstructions([sbRevealIx]).rpc();
// Emits PullRevealed { pull, heroes: [u16; 10], serials: [u32; 10], pity_after: { since_five, since_four, guaranteed } }

// If Switchboard never reveals (devnet today): after ABANDON_SLOTS, anyone can release the pull.
await program.methods.abandonPull().accounts({ caller, banner, pity, pull, randomnessAccount: rng }).rpc();
```

### Flow C: a PvP turn that uses a skill
```ts
// Ilyth (5★ tempo duelist) vs Korrath (5★ tank). Ilyth is faster, so she moves first.
await program.methods.takeTurn({ skill: {} }).accounts({
  player: ilythOwner, config, battle, escrow, arenaVault,
  challengerChar, opponentChar,
  challengerHero: heroPda(103), opponentHero: heroPda(102),   // seeds come from each character's hero_id
  challengerMono, opponentMono, challenger, tokenProgram,
}).rpc();
// The skill is Damage 70% plus ExtraTurn. to_move stays Ilyth, a fresh deadline is set,
// and the client prompts her again. Her next turn can't grant another ExtraTurn.
```

---

## 2. Accounts and types

```rust
// ---------- heroes ----------
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, InitSpace)]
pub enum Rarity { Three, Four, Five }               // ordered: the fallback walks by Ord

/// Closed set of primitives. Each variant has a fixed target, so an illegal "heal the foe" can't be written.
/// Only Modify and Energy can point at either side.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace)]
pub enum Effect {
    None,
    /// atk·pct/100 − def·(1 − pierce)/2, min 1. Hits the shield first, and guard halves it.
    /// Lifesteal heals the actor by a share of the HP actually removed.
    Damage   { pct_atk: u16, pierce_bps: u16, lifesteal_bps: u16 },
    /// Foe burn: atk·pct/100 per foe turn start, ignores DEF. One slot, refreshed to the stronger one.
    Dot      { pct_atk: u16, turns: u8 },
    Heal     { pct_max_hp: u8 },                     // self
    Shield   { pct_max_hp: u8 },                     // self; adds to the shield, capped at max_hp/2
    Stun     { turns: u8 },                          // foe skips turns; then 1 turn of stun immunity
    Modify   { target: Who, stat: BuffStat, bps: i16, turns: u8 },
    Energy   { target: Who, amount: i8 },
    Cleanse,                                         // self: drops DoT, stun and negative mods
    ExtraTurn,                                       // self: act again, but never from an extra turn
    DispelShield,                                    // foe: shield = 0 (anti-tank; graft from GPT)
}
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace)] pub enum Who { Me, Foe }
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace)] pub enum BuffStat { Atk, Def }

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, InitSpace)]
pub struct Ability { pub cooldown: u8, pub cost: u8, pub effects: [Effect; 3] }   // 2 + 3·7 = 23 B
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, InitSpace)]
pub struct Kit { pub basic: Ability, pub skill: Ability, pub burst: Ability }     // 69 B

/// ["hero", hero_id u16 LE]. Admin-created. Frozen once `locked` (set by the first create_banner that lists it).
#[account] #[derive(InitSpace)]
pub struct HeroDef {
    pub hero_id: u16,
    pub rarity: Rarity,
    pub stats: Stats,           // hp, atk, def, spd: the stats every copy fights with
    pub kit: Kit,
    pub locked: bool,
    pub bump: u8,
}                               // 8 + 2+1+8+69+1+1 = 90 B
// Name, class, element, weapon and 64×64 portrait are off-chain, keyed by hero_id.

// ---------- banners and pity ----------
pub const MAX_SLOTS: usize = 16;

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, InitSpace)]
pub struct HeroSlot { pub hero_id: u16, pub rarity: Rarity, pub supply: u32, pub minted: u32 }  // 11 B
impl HeroSlot { pub fn left(&self) -> u32 { self.supply - self.minted } }   // minted ≤ supply by construction

/// ["banner", banner_id u64 LE]
#[account] #[derive(InitSpace)]
pub struct Banner {
    pub banner_id: u64,
    pub price: u64,                 // MONO base units per single pull
    pub start_ts: i64,              // pulls allowed in [start_ts, end_ts); reveals any time
    pub end_ts: i64,
    pub featured: Option<u16>,      // a 5★ hero_id present in `slots`
    pub slots: [HeroSlot; MAX_SLOTS],
    pub slot_count: u8,             // slots[slot_count..] are zeroed and ignored
    pub pending: u32,               // reserved by unrevealed pulls (sum of their counts)
    pub bump: u8,
}                                   // 8 + 8+8+8+8+3+176+1+4+1 = 225 B
impl Banner {
    pub fn slots(&self) -> &[HeroSlot];          // &self.slots[..slot_count]
    pub fn total_supply(&self) -> u32;           // derived: Σ supply. No stored copy to drift.
    pub fn minted(&self) -> u32;                 // Σ minted
}

/// ["pity", banner, player]. init_if_needed on first pull, paid by the player. One per player per banner.
#[account] #[derive(InitSpace)]
pub struct Pity {
    pub since_five: u8,             // pulls since the last 5★ *awarded* (0..=HARD_FIVE)
    pub since_four: u8,             // pulls since the last 4★-or-better awarded (0..=HARD_FOUR)
    pub guaranteed: bool,           // the last 5★ wasn't the featured one
    pub in_flight: Option<Pubkey>,  // the one unrevealed Pull, if any
    pub bump: u8,
}                                   // 8 + 1+1+1+33+1 = 45 B

/// ["pull", randomness_account]. Unchanged except `count`.
#[account] #[derive(InitSpace)]
pub struct Pull { pub player: Pubkey, pub banner: Pubkey, pub randomness: Pubkey,
                  pub count: u8, pub pulled_slot: u64, pub revealed: bool, pub bump: u8 }

// ---------- characters ----------
/// ["character", pull, index u8]. Stats and kit come from HeroDef[hero_id], which is frozen.
#[account] #[derive(InitSpace)]
pub struct Character {
    pub owner: Pubkey,
    pub banner: Pubkey,
    pub hero_id: u16,
    pub serial: u32,                // "#17 of 107": slot.minted right after this copy was awarded
    pub listed: bool,
    pub in_battle: bool,
    pub bump: u8,
}                                   // 8 + 32+32+2+4+1+1+1 = 81 B (v3: 86 B)

// ---------- combat ----------
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq)]
pub enum Move { Basic, Skill, Burst, Guard }        // an IDL enum arg, not a u8

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace)]
pub struct Mod { pub bps: i16, pub turns: u8 }

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace)]
pub struct SideState {
    pub hp: u16, pub shield: u16, pub energy: u8, pub skill_cd: u8,
    pub stun: u8, pub stun_immune: bool, pub guarding: bool,
    pub dot_dmg: u16, pub dot_turns: u8,
    pub atk: Mod, pub def: Mod,
}                                   // 19 B

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, InitSpace)]
pub struct Duel { pub sides: [SideState; 2], pub to_move: u8, pub in_extra_turn: bool }   // 40 B

// Battle: `hp`, `special_used`, `guarding` and `to_move` become `duel: Duel`. The rest is unchanged.
// It grows by about 28 B, to roughly 330 B.

/// ["enemy", enemy_id]. An enemy is a HeroDef that's on no banner, plus economics.
#[account] #[derive(InitSpace)]
pub struct Enemy { pub enemy_id: u64, pub hero_id: u16, pub reward_bps: u16,
                   pub min_wager: u64, pub max_wager: u64, pub max_rarity: Rarity, pub bump: u8 }
```

Constants (`constants.rs`; the pity math is tuned against them, so they aren't per-banner config):
```rust
pub const BASE_FIVE_BPS: u16 = 60;   pub const SOFT_FIVE: u8 = 74;  pub const STEP_FIVE_BPS: u16 = 600;  pub const HARD_FIVE: u8 = 90;
pub const BASE_FOUR_BPS: u16 = 510;  pub const SOFT_FOUR: u8 = 9;   pub const STEP_FOUR_BPS: u16 = 5_100; pub const HARD_FOUR: u8 = 10;
pub const MULTI: u8 = 10;            pub const ABANDON_SLOTS: u64 = 216_000;   // ~1 day
pub const ENERGY_MAX: u8 = 100;      pub const GAIN_BASIC: u8 = 20; pub const GAIN_SKILL: u8 = 30;
pub const GAIN_GUARD: u8 = 15;       pub const GAIN_HIT: u8 = 10;
```

### Instructions (new and changed)

| IX | Name and args | Signer | Notes | Errors |
|---|---|---|---|---|
| 19 new | `create_hero(hero_id: u16, def: HeroInput)` | Admin | Validates the kit (below) | NotAdmin, BadAbility |
| 20 new | `update_hero(hero_id: u16, def: HeroInput)` | Admin | Only while `!locked` | NotAdmin, HeroLocked, BadAbility |
| 02 changed | `create_banner(banner_id, BannerInput { price, start_ts, end_ts, featured: Option<u16>, slots: Vec<SlotInput{hero_id, supply}> })` + remaining = HeroDefs (writable), in slot order | Admin | Copies rarity into the slot and sets `locked = true` on each HeroDef | NotAdmin, BadRoster, WrongHeroDef, BadWindow |
| 05 changed | `pull(count: u8)` | Player | `count ∈ {1, 10}`. Checks the window, `in_flight.is_none()` and `minted+pending+count ≤ total`. Burns `price·count`. Sets `pending += count` and `in_flight = Some(pull)` | BadPullCount, BannerNotOpen, PullInFlight, SoldOut, NotEnoughMono, RandomnessAlreadyRevealed |
| 06 changed | `reveal()` + remaining = `count` character PDAs | Any wallet | Runs `draw` `count` times, inits the characters, sets `pending -= count` and `in_flight = None` | WrongPuller, RandomnessNotReady, AlreadyRevealed, WrongCharacterAccount |
| 21 new | `abandon_pull()` | Any wallet | After `pulled_slot + ABANDON_SLOTS`. Releases `pending`, clears `in_flight`, marks the pull revealed. **No refund** (see section 6) | AlreadyRevealed, NotAbandonable |
| 10 changed | `create_enemy(enemy_id, hero_id, reward_bps, min, max, max_rarity)` | Admin | The HeroDef is passed and locked | NotAdmin, WrongHeroDef |
| 14 changed | `take_turn(mv: Move)` + both HeroDefs | Mover | `combat::act` | NotYourTurn, TurnExpired, NotActive, SkillOnCooldown, NotEnoughEnergy, WrongHeroDef |
| 13, 15 changed | `accept_challenge`, `start_pve` + HeroDefs | | Seed the `Duel` from HeroDef stats. `start_pve` checks `hero.rarity ≤ enemy.max_rarity` | as v3; RarityTooHigh replaces TierTooHigh |
| 16, 17 changed | `commit_pve_turn(mv: Move)`, `resolve_pve_turn()` + HeroDefs | | Checks legality at commit. Resolve runs the loop in section 3 | as v3 |

`SpecialUsed` and `BadMove` are removed, because the typed `Move` replaces the u8. `BadOdds` and `BadTier` are removed too.

**Kit validation (`BadAbility`, at the trust boundary; the combat code trusts it afterwards):**
- `pct_atk ≤ 300`, `pierce_bps ≤ 10_000` and `lifesteal_bps ≤ 5_000`.
- Heal and Shield `pct ≤ 40`.
- `Stun.turns == 1`, and `Dot/Modify.turns ∈ 1..=3`.
- `|Modify.bps| ≤ 5_000` and `|Energy.amount| ≤ 60`.
- `basic.cooldown == 0 && basic.cost == 0`.
- `skill.cost == 0 && skill.cooldown ∈ 1..=5`.
- `burst.cooldown == 0 && burst.cost ∈ 40..=100`.
- At most one ExtraTurn per kit, and never in `basic`.
- `None` only appears after the real effects (no gaps).
- Stats are non-zero, `hp ≤ 400`, and `atk`, `def` and `spd` are each `≤ 60`.
- **Rarity power budget** (graft from Sonnet). `hp + 4·(atk + def + spd)` and a kit score from a fixed per-effect weight table must both fall inside that rarity's band. A 3★ can't be written stronger than a 4★. This is enforced on-chain, not just by convention.

**Roster validation (`BadRoster`):**
- `1 ≤ slots ≤ 16`, with no duplicate hero_id and every `supply > 0`.
- The HeroDef behind each remaining account must match the slot's hero_id, checked through the PDA.
- `featured`, if set, must be a 5★ slot.
- Each rarity must have at least one slot. This rule isn't strictly needed, because the fallback handles empty pools, but it catches typos.

---

## 3. Pure functions

### `gacha.rs`
```rust
pub struct Award { pub slot: usize, pub serial: u32 }

/// Per-pull probability of the rarity (bps), given the counter *after* incrementing for this pull.
pub fn five_rate_bps(since_five: u8) -> u16 { unimplemented!() }
//  n ≥ HARD_FIVE → 10_000;  n ≥ SOFT_FIVE → min(10_000, BASE + STEP·(n − SOFT_FIVE + 1));  else BASE
pub fn four_rate_bps(since_four: u8) -> u16 { unimplemented!() }   // same shape with the FOUR constants

/// Independent 32-byte seed for sub-draw i of a multi-pull: hashv(&[value, &[i]]). Cheap syscall.
pub fn sub_seed(value: &[u8; 32], i: u8) -> [u8; 32] { unimplemented!() }

/// One draw. Mutates the deck (minted) and the pity track. None only if the whole banner is empty,
/// which pull's reservation rules out, so reveal maps None to SoldOut as an unreachable guard.
pub fn draw(slots: &mut [HeroSlot], featured: Option<u16>, pity: &mut Pity, seed: &[u8; 32]) -> Option<Award> {
    unimplemented!()
}
```
Pseudocode for `draw`:
```
r_rarity = word(seed,0) % 10_000;  r_pick = word(seed,8);  coin = word(seed,16) & 1
n5 = pity.since_five + 1;  n4 = pity.since_four + 1          // this pull counts
p5 = five_rate_bps(n5);  p4 = four_rate_bps(n4)
wanted = if r_rarity < p5 { Five } else if r_rarity < p5 + p4 { Four } else { Three }
         // At hard 4★ pity, p4 = 10_000, so anything that isn't a 5★ is a 4★.

// v3 sold-out rule, per rarity: wanted, then lower rarities descending, then higher ones ascending.
rarity = [wanted, below(wanted).rev().., above(wanted)..].find(|r| stock(slots, r) > 0)?

pool = match rarity {
  Five if featured.is_some() =>
     prefer_featured = pity.guaranteed || coin == 0
     feat   = slots where hero_id == featured && left > 0
     others = 5★ slots where hero_id != featured && left > 0
     if prefer_featured { feat.or_if_empty(others) } else { others.or_if_empty(feat) }
  r => slots of rarity r with left > 0
}
slot = weighted pick over pool by `left`, using r_pick % Σleft    // deck semantics: each remaining copy is one card
slots[slot].minted += 1;  serial = slots[slot].minted

match slots[slot].rarity {                                        // pity moves on what was AWARDED, not what was rolled
  Five  => { pity.since_five = 0; pity.since_four = 0;
             pity.guaranteed = featured.is_some() && Some(slots[slot].hero_id) != featured }
  Four  => { pity.since_five = min(n5, HARD_FIVE); pity.since_four = 0 }
  Three => { pity.since_five = min(n5, HARD_FIVE); pity.since_four = min(n4, HARD_FOUR) }
}
```
Edge cases, decided:
- **Hard pity lands on sold-out 5★s.** The walk falls back to a 4★, or to a 3★ if no 4★ is left. `since_five` stays pinned at 90, so every later pull keeps asking for a 5★ and keeps falling back. Pity guarantees odds against luck, not against supply. Nothing is owed, and the counter does no harm.
- **Featured sold out.** A won coin, or `guaranteed`, takes a standard 5★ instead. `guaranteed` is then set to true, which doesn't matter because the featured hero can never come back. The player isn't "owed" anything that the deck can't pay.
- **Coin lost but standard 5★s sold out.** The player gets the featured hero and `guaranteed = false`. This is a lucky outcome.
- **A 3★ is rolled but 3★s are sold out.** The walk falls to the next higher rarity, as in v3. This only happens late in a banner, and it's the reason supplies must track the effective rates (section 5).

`reveal` handler (thin shell):
```
require !pull.revealed;  value = randomness.value(slot)?
require remaining.len() == pull.count
for i in 0..count:
   seed  = if count == 1 { value } else { sub_seed(&value, i) }
   award = draw(&mut banner.slots[..n], banner.featured, &mut pity, &seed).ok_or(SoldOut)?
   init PDA ["character", pull, i] from remaining[i] (WrongCharacterAccount if address mismatch)
   write Character { owner: pull.player, hero_id: slots[award.slot].hero_id, serial: award.serial, .. }
banner.pending -= count;  pity.in_flight = None;  pull.revealed = true;  emit PullRevealed
```

### `combat.rs`
```rust
pub struct Fighter<'a> { pub stats: Stats, pub kit: &'a Kit }   // from HeroDef; the shell checks the PDA

pub fn new_duel(a: &Fighter, b: &Fighter) -> Duel { unimplemented!() }
// hp = stats.hp, energy 0, to_move = first_mover(spd) (challenger on a tie)

/// Errors with SkillOnCooldown or NotEnoughEnergy. No side effects on error.
pub fn check_legal(duel: &Duel, f: &Fighter, side: u8, mv: Move) -> Result<()> { unimplemented!() }

/// The whole turn: legality, cast, energy, then advance to whoever acts next.
/// Deterministic: same inputs → same Duel.
pub fn act(duel: &mut Duel, f: [&Fighter; 2], side: u8, mv: Move) -> Result<()> { unimplemented!() }

/// One effect. `dealt` collects HP removed by Damage this cast (for lifesteal and the energy-on-hit gain).
fn apply_effect(duel: &mut Duel, f: [&Fighter; 2], actor: usize, e: &Effect, extra: &mut bool) { unimplemented!() }

/// Hands the turn on: the extra turn, or the other side. Runs that side's turn-start ticks and skips it while stunned.
fn advance(duel: &mut Duel, f: [&Fighter; 2], actor: usize, extra: bool) { unimplemented!() }

pub fn winner(duel: &Duel) -> Option<u8> { unimplemented!() }

/// PvE policy from the round seed. It only ever picks a legal move.
pub fn enemy_move(duel: &Duel, enemy: &Fighter, seed: &[u8; 32]) -> Move { unimplemented!() }
//  r = seed[0] % 100
//  burst legal → r < 70 ? Burst : fallthrough
//  skill legal → r < 50 ? Skill : fallthrough
//  r % 4 == 0  ? Guard : Basic
```
Pseudocode:
```
act(duel, f, side, mv):
  check_legal(duel, f[side], side, mv)?             // cd == 0 for Skill; energy ≥ cost for Burst
  me = &mut duel.sides[side]
  me.guarding = false                               // a guard lasts until your next action or the next hit
  ability = match mv { Basic => kit.basic, Skill => kit.skill, Burst => kit.burst,
                       Guard => { me.guarding = true; gain(me, GAIN_GUARD); goto advance } }
  if Skill { me.skill_cd = ability.cooldown }
  if Burst { me.energy -= ability.cost } else { gain(me, GAIN_BASIC or GAIN_SKILL) }
  extra = false
  for e in ability.effects.take_while(!None):
      apply_effect(duel, f, side, e, &mut extra)
      if winner(duel).is_some() { return Ok(()) }   // the shell settles in the same IX, as in v3
  advance(duel, f, side, extra && !duel.in_extra_turn)

apply_effect:
  eff_atk(s) = stats.atk · (10_000 + s.atk.bps) / 10_000   (bps clamped to ≥ −9_000)
  eff_def(s) = same with s.def
  Damage{p, pierce, ls}:
     raw  = eff_atk(me)·p/100
     mit  = eff_def(foe)·(10_000 − pierce)/10_000/2
     dmg  = max(1, raw − mit);  if foe.guarding { dmg = max(1, dmg/2); foe.guarding = false }
     absorbed = min(foe.shield, dmg); foe.shield -= absorbed; lost = min(foe.hp, dmg − absorbed); foe.hp -= lost
     me.hp = min(max_hp(me), me.hp + lost·ls/10_000);  gain(foe, GAIN_HIT)
  Dot{p, t}:      d = eff_atk(me)·p/100; if d ≥ foe.dot_dmg || foe.dot_turns == 0 { foe.dot_dmg = d }; foe.dot_turns = max(foe.dot_turns, t)
  Heal{p}:        me.hp = min(max_hp, me.hp + max_hp·p/100)
  Shield{p}:      me.shield = min(max_hp/2, me.shield + max_hp·p/100)
  Stun{t}:        if !foe.stun_immune { foe.stun = t }
  Modify{who,stat,bps,t}: tgt.<stat> = Mod{ bps, turns: t }      // latest overwrites: one slot per stat, no stacking math
  Energy{who,n}:  tgt.energy = clamp(tgt.energy + n, 0, ENERGY_MAX)
  Cleanse:        me.dot_turns = 0; me.stun = 0; if me.atk.bps < 0 { me.atk = 0 }; if me.def.bps < 0 { me.def = 0 }
  ExtraTurn:      *extra = true

advance(duel, f, actor, extra):
  if extra { duel.in_extra_turn = true; return }    // same side moves again; mods don't tick
  duel.in_extra_turn = false
  next = 1 − actor
  loop at most 2 times:                             // bounded: stun is 1 turn and then gives immunity
     s = &mut duel.sides[next]
     if s.dot_turns > 0 { s.hp -= min(s.hp, s.dot_dmg); s.dot_turns -= 1; if s.hp == 0 { break } }
     tick s.atk.turns and s.def.turns (zeroing bps at 0); s.skill_cd = s.skill_cd.saturating_sub(1)
     if s.stun > 0 { s.stun -= 1; s.stun_immune = true; next = 1 − next; continue }
     s.stun_immune = false;  break
  duel.to_move = next
```
**PvE `resolve_pve_turn` loop.** The same `act` is used, and the enemy's moves come from VRF.
```
enemy_acts(k): while to_move == ENEMY && no winner && k < 4 { act(enemy, enemy_move(duel, enemy, sub_seed(value, k))); k += 1 }
k = 0; enemy_acts(k)                    // the enemy may be faster, or the player may have been stunned
if no winner { act(PLAYER, pending_move) }   // legality was re-checked at commit; if a DoT changed it, fall back to Basic
if no winner { enemy_acts(k) }
then settle as in v3, or set status = Active and wait for the next commit.
```
**Turn cap** (graft from GPT and Sonnet): after `MAX_TURNS = 120` actions, the battle ends and the side with the higher `hp / max_hp` wins (compared by cross-multiplication; an exact tie goes to the challenger). This stops endless heal and shield stalls, so B6 holds even when both players keep moving.
**Burn** bypasses guard and shield (graft from GPT). Burn is the answer to tanks, and DispelShield is the other.

PvP has no randomness anywhere. Damage is integer math on public state, and there are no crits or proc chances. VRF never touches an effect, only the choice of enemy move.

CU budget: `act` is a few hundred integer ops. A turn IX costs about the v3 cost plus two HeroDef deserializations (about 90 B each), comfortably under 50k CU. A 10-pull reveal costs 10 `hashv` (~150 CU each), 10 draws over ≤16 slots, and 10 `create_account` CPIs plus serialization. That's about 80–120k CU, about 2 KB of account metadata, and 17 accounts, which is well inside 1.4M CU and the transaction account limit.

---

## 4. Starter roster

Notation: `Dmg(pct, pierce%, lifesteal%)`, `DoT(pct×turns)`, `Mod(who stat ±%, turns)`, `En(who ±n)`. Basic is `Dmg(100)` unless stated. Base stats rise with rarity: the HP+ATK+DEF+SPD budget is about 130 for 3★, about 165 for 4★ and about 205 for 5★. Each hero spends that budget differently.

**5★ (humanoid heroes)**
| id | Name | Class / element / weapon | Role | HP/ATK/DEF/SPD | Skill (cd) | Burst (cost) |
|---|---|---|---|---|---|---|
| 101 | Seravine Ashcourt | Pyromancer / fire / ember staff | DoT attrition: wins by outlasting | 130/24/14/16 | cd2: Dmg 80 + DoT 40×3 | 80: Dmg 150 + DoT 80×3 |
| 102 | Korrath the Unbroken | Warden / stone / tower shield | Tank: out-sustain, then stun | 175/17/26/9 | cd3: Shield 25 + Mod(Me Def +40%, 2). Basic: Dmg 90 + Shield 5 | 100: Dmg 120 + Stun 1 + Shield 20 |
| 103 | Ilyth Vey | Duelist / wind / twin sabers | Tempo burst: double turns, glass cannon | 112/28/10/24 | cd2: Dmg 70 + ExtraTurn | 70: Dmg 220 (pierce 50%) |
| 104 | Maelis of the Low Tide | Oracle / water / silver chalice | Control and sustain: drains enemy energy | 145/19/17/15 | cd3: Heal 25 + Cleanse. Basic: Dmg 90 (ls 30%) | 80: Dmg 110 + En(Foe −50) + Mod(Foe Atk −30%, 2) |

**4★ (humanoid heroes)**
| id | Name | Class / element / weapon | Role | HP/ATK/DEF/SPD | Skill (cd) | Burst (cost) |
|---|---|---|---|---|---|---|
| 201 | Brannoc Grimtally | Berserker / blood / greataxe | Risk for reward: lowers own DEF | 140/22/9/12 | cd2: Dmg 160 + Mod(Me Def −30%, 2) | 60: Dmg 120 (ls 50%) |
| 202 | Quill Saradane | Hexblade / shadow / rune sword | Debuffer: shreds DEF first | 118/18/12/16 | cd2: Mod(Foe Def −35%, 2) + Dmg 60 | 80: Dmg 130 (pierce 30%) + Mod(Foe Atk −25%, 2) |
| 203 | Tamsin Rook | Ranger / frost / crossbow | Anti-tank: true-damage skill | 115/20/11/19 | cd3: Dmg 90 (pierce 100%) | 70: Dmg 80 + DoT 50×3 |
| 204 | Oskar Venn | Alchemist / poison / flasks | Self-healing poisoner | 135/16/14/14 | cd2: DoT 60×2 + Heal 10 | 80: Heal 30 + Cleanse + Shield 15 |
| 205 | Ysolde Marr | Battle-priest / light / flanged mace | Buff-then-stun | 150/17/16/11 | cd3: Shield 20 + Mod(Me Atk +30%, 2) | 90: Dmg 130 + Stun 1 |
| 206 | Kael Duskmere | Spellthief / void / chakram | Energy thief: fast bursts | 112/19/11/20 | cd2: Dmg 80 + En(Foe −30) + En(Me +30) | 60: Dmg 100 + ExtraTurn |

**3★ (creatures and companions; skill only, with a slow 100-cost burst)**
| id | Name | Creature | Role | HP/ATK/DEF/SPD | Skill (cd) | Burst (100) |
|---|---|---|---|---|---|---|
| 301 | Emberpup | fire hound | Chip burn | 92/14/9/13 | cd2: DoT 50×2 + Dmg 50 | Dmg 150 |
| 302 | Mossback | moss turtle | Wall | 120/9/16/5 | cd3: Shield 20 | Dmg 100 + Shield 20 |
| 303 | Glimmermoth | lantern moth | Weakener | 88/11/9/16 | cd3: Mod(Foe Atk −20%, 2) | Dmg 60 + Stun 1 |
| 304 | Bristlefang | tusked boar | Big swing | 100/16/10/8 | cd2: Dmg 140 + Mod(Me Def −20%, 1) | Dmg 180 |
| 305 | Puddlewisp | water sprite | Sustain | 96/10/10/14 | cd3: Heal 15 | Heal 20 + Cleanse |
| 306 | Galeling | gust fox kit | Disruptor | 90/12/9/17 | cd3: Dmg 60 + Mod(Me Atk +20%, 2) | Dmg 90 + En(Foe −40) |

The playstyles really do differ:
- Seravine wins through DoT, and Maelis's Cleanse hard-counters her.
- Korrath stalls with shields, and Tamsin's pierce-100 skill ignores his DEF.
- Ilyth can deal Dmg 70 → ExtraTurn → Burst 220 in one "turn" once she has energy. Korrath's Shield and Ysolde's stun-immunity window blunt that.
- Kael and Maelis fight over energy.

Seed PvE enemies as locked HeroDefs with ids 9xx (Slime, Fox Spirit, Stone Golem, Wyrm), using the same primitives and `max_rarity` gates. Re-run the `sim/` crate against `combat::act` before setting `reward_bps`.

---

## 5. Odds, pity and supply

| | Base | Soft pity | Hard pity |
|---|---|---|---|
| 5★ | 0.60% | from pull 74, +6.0% per pull | pull 90 = 100% |
| 4★ | 5.10% | pull 9 = 56.1% | pull 10 = 100% |
| featured | 50/50 on each 5★; a loss sets `guaranteed`, so the next 5★ is featured | | |

Exact expectation from the 5★ survival function (computed: Σ n·P(first 5★ at n) over n = 1..90):
- **E[pulls per 5★] = 62.3**, so the effective 5★ rate is about 1.61%.
- E[pulls per 4★-or-better] ≈ 7.7, so the effective 4★ rate is about 13%.
- **E[pulls per featured] = 1.5 × 62.3 ≈ 93.4.** The worst case is 180 pulls (90 + 90).
- At 10 MONO per pull (1 USDC), a 5★ costs about **62 USDC**. The featured hero costs about **93 USDC** on average and at most 180 USDC. A 10-pull is always one guaranteed 4★ or better.

**How fixed supply works with pity.** The deck drains at the effective rates, so supply should be set to match them. Then all three rarities run out together *in expectation*.
- An even split looks like 1.6% / 13% / 85.4%. On a 10,000-card banner that's 160 five-stars, 1,300 four-stars and 8,540 three-stars.
- The featured hero gets ⅔ of the 5★ pool, which is 107. The 50/50 plus the guarantee yields the featured hero in ⅔ of 5★ awards: each cycle gives one 5★ half the time and two the other half, with one featured either way, so 1 featured per 1.5 five-stars.

If 5★ stock is set *below* 1.6%:
- 5★s run out early.
- Late pullers' pity turns into 4★s.
- Their pity counters stay pinned at 90 but can't pay out.

That's the intended scarcity lever, made explicit. Pity insures against bad luck, not against a sold-out deck. Early pullers have higher expected value, which pushes demand forward and gives sold-out heroes a resale premium on the marketplace.

The client must show live per-rarity stock next to the pity counter, so nobody pulls into a dead pity unknowingly. `create_banner` doesn't enforce the ratio. It's a business choice, so the admin picks it.

**Sybil and resale checks.**
- A fresh wallet starts at pity 0, so splitting across wallets only resets pity and never helps.
- Pity can't be moved to another wallet: it's a PDA keyed by the player.
- Weighting the pick by remaining copies is equivalent to drawing from a physical deck, so the 107 featured copies are consumed at exactly the pity-driven rate.

---

## 6. Rationale

**Frozen `HeroDef` plus `hero_id` on Character (no stat roll).**
- The HeroDef is the only source of truth for stats and kit, so nothing can drift.
- A tradable asset's power can't be patched out from under its owner after sale. The lock goes on at banner creation, which is the moment copies can exist.
- PvP is fair: same hero, same numbers. Copies differ only by `serial`, a collectible axis that doesn't affect power.
- *Rejected:* per-copy stat rolls ("IVs"). They turn fixed supply into a hidden-quality lottery, they make PvP partly pay-to-reroll, and they need stats stored on the Character, which is a second copy of the truth.
- *Rejected:* a mutable kit with versioning. It breaks resale trust, and you'd need to pick a version per battle.
- *Risk:* a broken hero is broken forever. Mitigation: the `sim/` gate before `create_banner`, and `max_rarity` on enemies limits PvE damage. A future banner can ship a new hero_id. Old copies keep their kit, and that's part of their identity.

**Duplicates = separate tradable characters.**
- *Rejected:* constellations, meaning burning a duplicate to upgrade.
  - With fixed supply, merging destroys circulating copies. The issued count stops matching the supply that actually exists, and the "#17 of 107" serial loses meaning.
  - It creates a power axis you buy on the marketplace (buy 6 copies and stack them), which is pay-to-win in PvP.
  - It forces Character state to change after reveal, which reopens B7-style questions.
- Separate copies keep the invariants as they are, and each copy is one card in the deck.

**One in-flight pull per (player, banner).**
- Switchboard's value is public on-chain once the oracle reveals. With two pending pulls, a player could watch both values and pick which to reveal first. Because pity is order-dependent, that is real manipulation.
- Serializing removes the choice structurally, so no runtime heuristic is needed.
- The 10-pull covers the "I want many at once" need. Pity is per-actor state, so different players never contend. The only shared write is the banner deck, which is already serialized by Solana's write lock.

**`abandon_pull` with no refund.**
- Needed because a dead oracle (devnet today) would otherwise freeze a player's pity track and reserved supply forever.
- No refund, because refunding means minting, which breaks MONO accounting (invariant 4 / B1).
- No incentive to abuse it:
  - Abandoning only loses the MONO you already burned.
  - Pity counters never advanced, because draws happen at reveal. So abandoning a bad 10-pull just throws away 100 MONO and gives no pity benefit.
  - Anyone can reveal it before the deadline anyway.

**Pity constants, not per-banner config.**
- The cost figures in section 5 only hold for one curve.
- Banners vary in roster, supply, price, window and featured hero. Odds no longer vary, so `BadOdds` goes away.
- *Rejected:* a per-banner `PityRules`. That's config for values nobody should be changing.

**No 4★ rate-up.** It isn't needed for identity and it adds a second 50/50 state bit. Add it when a banner actually wants one: `featured_four: Option<u16>` plus one bool on `Pity`.

**Effects: a closed typed enum with per-variant targets, validated once at `create_hero`.**
- Heal can't target the foe, and Stun can't target yourself.
- Lifesteal and pierce are parameters of `Damage`, not separate effects, so there's no cross-effect accumulator state.
- *Rejected:* a generic `(opcode u8, target u8, a u16, b u16)` tuple. It's smaller, but every handler would re-validate it, and the IDL would lose meaning.
- *Rejected:* elements on-chain and elemental advantage. There's no rule that needs them, they would add a matrix to tune, and they stay as off-chain metadata.
- *Rejected:* crits and proc chances. They would break PvP determinism or need VRF in PvP.

**Anti-lock rules, built into the types and flow.**
- Stun is always 1 turn, and it's followed by 1 turn of `stun_immune`.
- An ExtraTurn can't come from an extra turn.
- So `advance` loops at most twice, B6 still holds (a side always eventually has to move), and `claim_timeout` keeps working on `to_move`.

### How the invariants survive
1. **Tier cap → per-slot cap.** `draw` only picks slots with `left > 0`. That's stronger than v3, which capped per rarity.
2. **`minted + pending ≤ total`.** `pull` reserves `count` against the derived `total_supply()`, and `reveal` / `abandon` release exactly `count`.
3. **Owner changes only via buy.** Reveal writes `owner = pull.player`. Battles and abandon never touch `owner`.
4. **B1, MONO supply.** Pulls burn `price·count`. Abandon mints nothing. Battles are as in v3.
5. **USDC.** `buy_mono` is the only instruction that moves USDC, and only from player to treasury. The marketplace trades in MONO: `list(price)` is in MONO base units, `buy` pays the seller `price − fee` and the admin's MONO account `fee = price · resale_fee_bps / 10,000` (5%, cap 20%). A sale transfers MONO and never mints or burns it, so supply = grants + bought − burned still holds.
6. **B2–B5 and B7.** Escrow and settlement code is untouched, and only the `combat` internals changed.
7. **B6.** Every state has a legal move: Basic and Guard are always legal, and stun skipping is bounded. The deadline is reset on every `to_move` change, including extra turns.
8. **New P1.** `since_five ≤ 90` and `since_four ≤ 10`.
9. **New P2.** At most one unrevealed pull per (player, banner).
10. **New P3.** Every 5★ award had `since_five ≤ 90` before it, unless 5★ stock was 0.

All of these should be added to the fuzz harness, with a 5★ stock below 1.6% to exercise the sold-out-pity path.

### Migration: new program id, no data migration
- Every core account changes layout: Banner (slots), Pull (count), Character (`hero_id`/`serial` replace `tier`/`stats`, and the PDA gains an index), Battle (`Duel`) and Enemy.
- The devnet v3 holds no real value: test USDC, and Switchboard has been dead since about October, so almost nothing has been pulled.
- An in-place upgrade would leave undeserializable v3 accounts under the same id, plus a Config/mint pair that a fresh start doesn't need.
- **Deploy v4 under a new program id.** Keep the v3 deployment untouched as the defended Assignment-2 artifact, and re-run `setup.ts` with the roster script.
- Code moves in place: `gacha.rs` gets the rewritten `draw` (`award` and `roll_stats` are deleted, and so are `STAT_RANGES`), `combat.rs` is rewritten around `Duel`, and `battle.rs` changes only where it gathers stats (from HeroDef) and calls `act`.
- The wallet instructions are unchanged. The marketplace now prices and pays in MONO (`buy` takes MONO accounts and the admin's MONO ATA, not USDC and the treasury). `Config` keeps `resale_fee_bps`, and `initialize` also creates the admin's MONO ATA.
- The app swaps the tier sprites for hero portraits at `/heroes/{hero_id}.png` (see section 8).

**Spec note.** This is v4 scope, beyond Assignment 2 and v3. Per CLAUDE.md, the owner signs off before code starts. The binding decisions in the brief count as that sign-off for the shape above, but not for the specific roster numbers, which are `sim/`-gated.

---

## 7. Synthesis: what came from where

| Decision | Source | Why it won |
|---|---|---|
| Deck banner (≤16 hero slots, stock-weighted pick, derived totals) | Opus, Haiku | One truth for supply. Weighting by stock makes featured supply drain at the pity rate. |
| One in-flight pull per (player, banner); a 10-pull is one randomness request | Opus | Removes reveal-order manipulation of pity structurally. GPT's FIFO ticket queue does the same thing with more state. |
| Frozen HeroDef, Character = `hero_id + serial`, no per-copy stat rolls | Opus, Haiku, GPT | Fair PvP, a tradable asset can't be nerfed after sale, and no second copy of stats. |
| Duplicates are separate tradable copies (no constellations) | All four agreed | Merging destroys fixed-supply copies and creates a pay-to-win axis. |
| Pity counters move on the rarity **awarded**; pity on a sold-out 5★ falls back and stays pinned | Opus, GPT | Pity insures against luck, not against an empty deck. The UI must show live stock. |
| On-chain rarity power budget at `create_hero` | Sonnet | Rarity ordering is enforced, not just intended. |
| Turn cap with an HP% decision | GPT, Sonnet | Liveness against heal stalls. |
| DispelShield effect, burn bypasses shield | GPT | Gives every archetype a counter. |
| `abandon_pull` after ~1 day, no refund | Opus, GPT | Devnet's oracle is dead today. A refund would mean minting, which breaks MONO accounting. |
| New program id, no data migration | All four agreed | Every core account layout changes, and v3 stays as the defended artifact. |

Rejected:
- GPT's 10× stat scale (400 HP). Keeping v3's scale lets `sim/` and the enemy tuning carry over.
- Haiku's earlier soft pity (60/80). It is cheaper per 5★, which shrinks MONO burn.
- Sonnet's ordering by `seq` across several in-flight pulls. One in-flight pull is simpler, and the 10-pull covers the use case.

## 8. Art direction (from the owner's references)

- Full-body standing heroes in a front or 3/4 idle pose, about 1.5× taller than wide, with dark 1px outlines and a muted, limited palette with dithering. Original designs only.
- Generated with GPT image (through Codex), using the owner's reference sheet as a **style** reference. A strict 64×96 downscale lost the faces in testing, so sprites keep the generator's native pixel detail. They are cleaned to a transparent background and a fixed 2:3 canvas.
- 3★ creatures use the same style at companion scale.
- The UI shows them in a gold-framed navy card, as in the reference. The frame colour can be keyed to rarity (gold 5★, violet 4★, steel 3★).
- Art and metadata (name, class, element, weapon, lore) stay off-chain, keyed by `hero_id`. On-chain data is only numbers.

## 9. Randomness source (decided 2026-12-12)

- **Now: SlotHashes.** Pulls and PvE use the SlotHashes sysvar (`sha256(slot_hash || pull/battle address)` at a target slot after the commit). No oracle and no request fee; players pay only normal transaction fees. The app reveals right after the target slot, and a pull nobody reveals before the hash leaves SlotHashes is forfeited (MONO stays burned, stock returns to the banner), so skipping a bad result never pays. Built and tested on v3 branch `devnet-rng`; v4 keeps randomness behind `randomness::commit` / `randomness::value`, so the same source drops in.
- **Known weakness, stated in the README:** the leader of the target slot could in theory try to influence that slot's hash. Acceptable for devnet and the capstone; not for mainnet stakes.
- **Later: evaluate a VRF oracle** (MagicBlock VRF, ORAO VRF; Switchboard if its devnet oracle returns) before any mainnet launch. Check devnet liveness, per-request fee and latency; switching replaces only the randomness module.
