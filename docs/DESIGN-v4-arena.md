# Monomons v4 Arena: team battles, ranked, wagers, revenue, cheat-proof outcomes

Status: **proposed, awaiting owner sign-off** (per CLAUDE.md, v4 scope needs sign-off before code).

Owner decisions, 2026-12-12:
- **Approved:** 3v3 with switching and simultaneous commit-reveal turns (1.3), the 6-element chart and roster mapping (1.1), Quick replacing ExtraTurn (1.2).
- **Wagers on** (6.1): wager PvP and paid tournaments ship enabled. `Config.wagers_enabled` stays as a switch. The legal exposure in section 6 is accepted by the owner for now.
- **Duplicates: constellations + cosmetics** (overrides DESIGN-v4 §6, which rejected merges). See "Duplicates" below.
- **Ranked uses owned heroes only** (2.1, overrides the full-roster draft below): a ranked team is picked from Characters the player owns, so pulling is what gets you competitive. The cost cap of 7 and one ban stay. Section 2's draft and section 4's "No pay-to-win in ranked" are superseded; the trade-off is that ranked is now partly pay-to-win, and new players need a free starter team (open decision 2.5).

Grounded in:
- `docs/DESIGN-v4.md`: frozen `HeroDef`, three abilities of typed `Effect`s, deck banners with pity, the 1v1 alternating `Duel`, PvE with VRF enemy moves.
- `programs/monomons/src/v4/types.rs`, `combat.rs`, `gacha.rs`: pure logic only (22 combat tests + 8 gacha tests = 30). `v4/mod.rs` says "instructions wire it in later", so **no v4 account is deployed yet**. Every layout change below is free.
- `CLAUDE.md` and `programs/monomons/src/state.rs`: `Config.battle_fee_bps`, `turn_timeout_slots`, the `arena_vault`, v3 `Battle`, invariants B1 to B7, and "never mint MONO as battle rewards".

The core shape, in one paragraph. A match is one `Match` PDA that holds a **snapshot** of both teams' frozen hero data, the per-hero battle state, two move commitments and a running transcript hash. Each turn both sides commit `hash(action, salt, match, turn, side)`, then both reveal. The reveal that completes the pair runs `resolve_turn` in the same transaction. Nothing in a turn is random except a speed-tie coin, which comes from both salts. A player who does not reveal **forfeits the match**, so the last revealer's "see and abort" option is worth less than losing. Ranked uses a draft from the full roster (ownership not required), so it can't be bought. Wagers use owned characters, escrow MONO, and pay a 5% rake. Revenue is counted in USDC only, because every MONO sink is just the reason someone buys MONO.

---

## 1. Pokemon-style battles

### What changes against the current Duel/Effect model

| Today (`v4/combat.rs`, `v4/types.rs`) | Arena | Why |
|---|---|---|
| `Duel { sides: [SideState; 2], to_move, in_extra_turn, turns }`, alternating turns | `Field { team: [[HeroState; 3]; 2], active: [u8; 2], turn: u16, quick: [bool; 2] }`. There is no `to_move` | Simultaneous selection has no "whose turn". |
| `SideState` is per side | Renamed `HeroState`, one per team slot (same 18 B layout) | HP, energy, cooldown and burn must survive a switch-out. |
| `act(duel, f, side, mv)` runs one action, then `advance` | `resolve_turn(field, snaps, [Action; 2], coin) -> Outcome` runs both actions, then end-of-turn | One tx per turn. |
| `Move { Basic, Skill, Burst, Guard }` | `Action { Use(Move), Switch(u8) }`. `Move` is unchanged | A switch is an action, as in Pokemon. |
| `Effect::ExtraTurn`: act again now | Same variant, new meaning: **Quick**. The hero's next action gets priority +1 | "Act again" has no meaning when both act once per turn. Ilyth (103) and Kael (206) keep a tempo identity. Kit validation is unchanged (max one per kit, never in basic). |
| Guard halves the next hit and lasts until your next action | Guard has priority +2 and halves every hit **this turn**, then clears | Protect-style. Guard can't be "banked" across turns any more. |
| Stun: the foe's next turn is skipped | If the stunned hero hasn't acted this turn, its action is cancelled. Otherwise its next action is. Then 1 turn of `stun_immune` | Same anti-lock rule (stun 1, then immunity), mapped onto simultaneous turns. |
| Ticks (burn, mod turns, cooldown) run at the start of a side's turn | Ticks run at **end of turn** for both actives, faster hero first | Pokemon's end-of-turn residual damage. A 2-turn mod lasts the turn it lands plus the next one. |
| Elements are off-chain metadata (DESIGN-v4 §6 rejected them: "no rule needs them") | `HeroDef.element: Element` (1 B) and a 6×6 chart | A type chart is now a rule. Reversing that rejection costs one byte because nothing is deployed. |
| `MAX_TURNS = 120` actions, decided on HP% | `MAX_TURNS = 60` turns (two actions each), decided by heroes left, then total HP% | Same liveness bound in actions. |
| `apply_effect(duel, f, actor, e, extra)` | `apply_effect(me: &mut HeroState, foe: &mut HeroState, fm: &Snap, ff: &Snap, mult_bps, e, quick)` | The damage, DoT, heal, shield, modify, energy, cleanse and dispel math is **reused unchanged**. Only the indexing changes, plus one `mult_bps` multiply in `Damage`. |

PvE keeps the alternating `Duel` and `act` for now (the 22 combat tests stay green). Moving PvE to teams is open decision 1.4.

### Types

```rust
#[derive(.., Clone, Copy, PartialEq, Eq, InitSpace)]
pub enum Element { Fire, Water, Wind, Earth, Light, Shadow }

/// Attacker element (row) vs defender element (column), in bps. Applied to Damage only; DoT stays neutral.
/// Cycle: Water > Fire > Wind > Earth > Water. Light and Shadow hit each other super-effectively.
pub const CHART: [[u16; 6]; 6] = [
//            Fire    Water   Wind    Earth   Light   Shadow
/* Fire   */ [10_000,  7_500, 15_000, 10_000, 10_000, 10_000],
/* Water  */ [15_000, 10_000, 10_000,  7_500, 10_000, 10_000],
/* Wind   */ [ 7_500, 10_000, 10_000, 15_000, 10_000, 10_000],
/* Earth  */ [10_000, 15_000,  7_500, 10_000, 10_000, 10_000],
/* Light  */ [10_000, 10_000, 10_000, 10_000, 10_000, 15_000],
/* Shadow */ [10_000, 10_000, 10_000, 10_000, 15_000, 10_000],
];

/// Frozen hero data copied into the match at team lock. HeroDef is frozen, so the copy can't drift.
pub struct Snap { pub hero_id: u16, pub element: Element, pub stats: Stats, pub kit: Kit }   // 2+1+8+69 = 80 B

pub enum Action { Use(Move), Switch(u8) }   // Switch(slot 0..3)

pub struct Field {
    pub team: [[HeroState; 3]; 2],   // HeroState = today's SideState (hp 0 = fainted)
    pub active: [u8; 2],
    pub quick: [bool; 2],            // set by ExtraTurn ("Quick"); consumed by the hero's next action
    pub turn: u16,
}

pub enum Outcome { Continue, Replace([bool; 2]), Win(u8), Draw }

/// Pure. Deterministic given (field, snaps, actions, coin).
pub fn resolve_turn(f: &mut Field, s: &[[Snap; 3]; 2], a: [Action; 2], coin: bool) -> Outcome;
```

Roster element mapping (proposed, balanced 3/3/3/3/2/2): Fire 101, 201, 301. Earth 102, 302, 304. Wind 103, 206, 306. Water 104, 203, 305. Shadow 202, 204. Light 205, 303.

### Resolution order (inside `resolve_turn`)
1. **Order.** Each action gets `(priority, spd, coin)`. Switch = 3, Guard = 2, Use = 0, plus 1 if `quick[side]`. Higher speed breaks a priority tie. An exact tie goes to `side = coin as u8`.
2. **Switches** in that order. Switching out clears the outgoing hero's `atk`/`def` mods, `shield`, `guarding`, `stun` and `stun_immune`. It keeps `hp`, `energy`, `skill_cd` and burn (`dot_*`), like Pokemon's major status. Switching to a fainted or the same slot is illegal and is coerced to Basic at reveal (section 5).
3. **Guard** sets `guarding` for this turn.
4. **Abilities** in order. A hero is skipped if it fainted earlier this turn, if it is stunned (then `stun = 0`, `stun_immune = true`), or if the foe's active has fainted (no target; no energy spent). Otherwise it runs today's `act` body: cooldown, energy, effects in order.
5. **End of turn**, faster active first: burn tick, mod tick, `skill_cd -= 1`, `guarding = false`, clear `stun_immune` if it was set before this turn.
6. **Outcome.** All three of a side fainted: the other side wins. Both wiped in the same turn: `Draw`. An active fainted with backups left: `Replace`. `turn == MAX_TURNS`: more heroes alive wins, then higher Σhp·Σmax_hp cross-multiplied, then `Draw`.

`Replace` phase. If only one side must replace, it picks in the clear with `choose_replacement(slot)`. Nothing is hidden, because the other side hasn't chosen its next action yet (Pokemon does the same). If both must replace, they use the normal commit-reveal with `Action::Switch`.

### Accounts and instructions

```rust
pub enum Format { Ranked, Wager, Tournament }
pub enum Phase { Open, PickCommit, PickReveal, TurnCommit, TurnReveal, Replace, Finished }

/// ["match", creator, creator_nonce u64 LE]. No global counter, so no write-lock hotspot.
#[account] pub struct Match {
    pub format: Format, pub phase: Phase,
    pub players: [Pubkey; 2], pub sessions: [Pubkey; 2],  // session keys may sign commit/reveal only
    pub season: u16, pub tournament: Option<Pubkey>,
    pub wager: u64,                                         // per side; 0 unless Wager
    pub bring: [[Pubkey; 6]; 2], pub bring_len: [u8; 2],   // Wager: owned Character PDAs, locked
    pub snaps: [[Snap; 3]; 2],                              // filled at PickReveal
    pub field: Field,
    pub commits: [[u8; 32]; 2], pub committed: [bool; 2],
    pub revealed: [Option<Action>; 2], pub salts: [[u8; 32]; 2],
    pub phase_start: u64, pub bank: [u32; 2],               // chess-clock slots, section 3
    pub rules_hash: [u8; 32],                               // pinned at init, section 5
    pub transcript: [u8; 32],                               // running hash, section 5
    pub winner: Option<u8>, pub bump: u8,
}   // ≈ 1,480 B → rent ≈ (128 + 1,450) · 6,960 lamports ≈ 0.011 SOL, refunded at close
```

| IX | Args | Signer | Does | Errors |
|---|---|---|---|---|
| `commit_pick` | `hash: [u8; 32]` | player or session | Stores the team commitment (section 2 draft, section 3 bring-6) | NotInMatch, WrongPhase, AlreadyCommitted, PhaseExpired |
| `reveal_pick` | `pick: Pick, salt` + remaining = HeroDefs | player or session | Checks the hash and the team rules. The second reveal snapshots both teams into `snaps` and moves to TurnCommit | BadReveal, BadTeam, WrongHeroDef |
| `commit_turn` | `hash` | player or session | As `commit_pick`, for turn `field.turn` | as above |
| `reveal_turn` | `action, salt` | player or session | Checks the hash. An illegal action is coerced to `Use(Basic)`. The second reveal runs `resolve_turn`, folds the transcript and settles on Win/Draw | BadReveal |
| `choose_replacement` | `slot: u8` | player or session | One-sided replace | WrongPhase, BadSwitch |
| `claim_timeout` | none | anyone | After a deadline, settles as a forfeit (section 5) | NotExpired |

CU: `resolve_turn` is at most 2 × 3 effects plus 2 ticks, a few thousand CU. Deserialize and serialize of 1.45 KB plus one `sha256` plus a settle with 2–3 token CPIs comes to about 60–90k CU. That is well under the 1.4M limit, so a turn is one transaction with no realloc (1.45 KB < the 10 KB init limit).

### Worked example
Ilyth (103, Wind, 112/28/10/24) leads against Korrath (102, Earth, 175/17/26/9).
- **Turn 1.** Ilyth: Basic. Korrath: Skill (Shield 25 + Def +40% for 2). Both priority 0. Ilyth is faster.
  - Ilyth Basic: raw 28, mit 26/2 = 13, dmg 15, Wind→Earth ×1.5 = **22**. Korrath 175 → 153.
  - Korrath: shield 175·25/100 = 43, def mod +4,000 bps for 2 turns.
  - End of turn: Korrath's def mod 2 → 1.
- **Turn 2.** Ilyth: Switch(Seravine 101, Fire, 130/24/14/16). Korrath: Basic (Dmg 90 + Shield 5).
  - Switch first (priority 3). Seravine comes in.
  - Korrath Basic hits Seravine: raw 17·90/100 = 15, mit 14/2 = 7, dmg 8, Earth→Fire neutral. Seravine 130 → 122. Korrath shield 43 + 8 = 51 (cap 87).
  - End of turn: Korrath's def mod expires.

Ilyth read the defensive turn and switched out instead of attacking into +40% DEF. Under alternation, the second mover sees the first mover's choice, so this kind of read is impossible.

### Rejected alternatives
- **Per-move element** (Pokemon's typed moves). It changes `Effect::Damage` (+1 B × 3 × 3 per kit) and the kit power budget, for a nuance the roster doesn't need yet. The attacker's element is the move's element.
- **Crits, accuracy, damage rolls.** They need randomness in every turn, and that randomness becomes something to bias (section 5). Determinism keeps a full replay trivial.
- **Passing the six HeroDefs to every turn** instead of snapshotting. It works (6 extra accounts), but it makes every turn tx bigger and makes a replay depend on six accounts rather than one.
- **Alternating turns with hidden info** (keep `Duel`, hide the move). Alternation gives the second mover full information, which is why Pokemon is simultaneous.
- **Speed stat buffs** (`BuffStat::Spd`). Add when a kit needs speed control.

### Open decisions
1.1 The 6-element chart and the roster mapping above. Multipliers 1.5× / 0.75×?
1.2 Quick replaces ExtraTurn. Is that the identity you want for Ilyth and Kael, or should those kits change before any banner locks them?
1.3 Team size 3 and `MAX_TURNS = 60`.
1.4 PvE on teams (VRF picks the enemy's `Action`) now, or keep 1v1 `Duel` PvE until the arena ships?
1.5 ~~Constellation cap in ranked~~ decided: full C6.

### Duplicates: constellations and cosmetics (owner decision, 2026-12-12)
- `ascend(main, dup)`: owner signs; both Characters have the same `hero_id`, neither is listed or in battle. `dup` is closed (rent to the owner) and `main.constellation += 1`, max 6.
- **HeroDefs stay frozen.** `create_hero` stores all six constellation bonuses up front (`HeroDef.constellations: [Bonus; 6]`), checked against the rarity power budget like the kit. A Character's level only selects which ones apply, so a sold card can't be nerfed later.
- Bonuses are small and typed, e.g. `Stat(Atk, +5%)`, `Cooldown(-1)`, `EnergyCost(-10)`, `EffectPct(+10)`. C6 is worth at most about +15% total power, so a C0 can still win.
- **Cosmetics ride on the level:** C1+ star border, C3 animated frame, C6 alternate art. Shown in every mode.
- **Supply:** a burned duplicate stays counted in `minted` (invariant 1 still holds); a new `burned` counter per hero slot gives live circulating supply. Each ascension shrinks supply, so scarcity rises.
- **Market:** a Character sells with its constellation, so a C6 card is priced above a C0.
- **Ranked:** constellations apply in ranked and wager (owner chose owned-only teams to drive pulls). Owner decision: full C6 applies in ranked and wager.

---

## 2. Ranked and competitive

> **Superseded by the owner, 2026-12-12:** ranked teams come from owned Characters ("bring 6, pick 3", as in wager, plus the cost cap and one ban). The rest of this section (rating, queue, seasons, tournaments) is unchanged.

Ranked has **no wager** and **no ownership requirement**. You draft from the whole frozen roster, so a wallet with zero characters plays the same game as a whale (section 4 explains why this is the no-pay-to-win rule).

### Draft (one commit-reveal round, 2 tx per player)
```rust
pub struct Pick { pub ban: u16, pub picks: [u16; 3], pub reserve: u16 }   // hero_ids; picks[0] leads
```
- Team cost cap: 5★ = 3, 4★ = 2, 3★ = 1, `cost(picks) ≤ 7`. So at most two 5★s, and 3★s get picked.
- `rarity(reserve) ≤ min rarity(picks)`, so swapping in the reserve can never break the cap.
- At reveal: if the opponent banned one of your picks, the reserve takes its slot. Mirror picks are allowed.
- An invalid revealed team forfeits (a hash can't be checked at commit).

### Rating: Elo, integer, table-driven
Glicko-2 needs `exp`, `ln`, `sqrt` and an iterative volatility solve. An integer port is possible, but it's about 30–50k CU and hard to audit, and its main benefit (rating confidence for rare players) is covered here by provisional K and seasonal soft resets.

```rust
/// E(d) for the lower-rated side, bps, d = |ra − rb| in steps of 50; linear interpolation; d ≥ 800 → 99.
pub const ELO_E: [u16; 17] = [5000, 4285, 3599, 2966, 2403, 1917, 1510, 1177, 909, 698, 532, 405, 307, 232, 175, 132, 99];
pub fn expected_bps(me: u16, opp: u16) -> u16;
pub fn delta(me: u16, opp: u16, score_bps: u16 /* 10_000 win, 5_000 draw, 0 loss */, k: u16) -> i16;
//  K = 40 while games < 10 (provisional), else 20; a mixed match uses the established side's K for both sides. Round half away from zero.
```
- Start at 1,000. Season soft reset: `1000 + (old − 1000) / 2`.
- **Superseded by docs/RANKED-TUNING.md:** the tier lines, provisional length, decay floor, buckets, widen window, recent window and the provisional-opponent rule below carry the pre-tuning values.
- Tiers are derived, never stored: Bronze < 1,100, Silver 1,100–1,299, Gold 1,300–1,499, Platinum 1,500–1,699, Diamond 1,700–1,899, Master ≥ 1,900. Each 200-point tier has 4 divisions of 50 (IV to I). Bronze is split at 950/1,000/1,050.
- **Repeat-opponent rule.** If the opponent is in either player's `recent[10]` (their last 10 opponents), the game counts but K = 0. This blunts win-trading.
- **Provisional opponents.** When exactly one side is provisional, a result that would raise the established side's rating is a no-contest (K = 0 for both). The provisional side can still take rating from the established one. Free new accounts can't feed an established account. Any other result rates both sides at the established player's K (20), so one zero-sum delta moves both ratings and the established player never risks a provisional K of 40.
- **Season end.** Matches must form before `end_ts`, and `rate_match` is accepted until the 1-hour grace window ends. After it, rating is refused and `close_match` closes the match unrated, so the board is final from the grace end and a payout can't run ahead of a pending rating.
- **Decay.** At ≥ 1,700, each full idle week after 7 days costs 25, floored at 1,700. It's applied lazily to the profile at the next `join_queue`. Leaderboard rows keep the rating and time of the last rated game, and `pay_season_rewards` decays every row to the season's `end_ts`, so nobody can reorder the payout by choosing whom to decay or when.

### Accounts
```rust
/// ["season", season_id u16]
#[account] pub struct Season { pub id: u16, pub start_ts: i64, pub end_ts: i64,
    pub rewards: [TierReward; 6], pub claim_until_ts: i64, pub bump: u8 }
pub struct TierReward { pub mono: u64, pub badge: u8 }

/// ["rank", season, player]
#[account] pub struct RankedProfile { pub player: Pubkey, pub rating: u16, pub peak: u16,
    pub games: u16, pub wins: u16, pub fresh_games: u16 /* games with K > 0 */,
    pub recent: [Pubkey; 5], pub recent_i: u8, pub last_played_ts: i64,
    pub nonce: u64, pub claimed: bool, pub bump: u8 }   // ≈ 230 B

/// ["queue", season, bucket u8]  bucket = min(rating / 100, 24)
#[account] pub struct Queue { pub entries: [QEntry; 8], pub len: u8, pub bump: u8 }
pub struct QEntry { pub player: Pubkey, pub session: Pubkey, pub rating: u16, pub since_slot: u64 }   // 74 B

/// ["leaderboard", season]  top 100 by rating, insertion-sorted on every settle: ≈ 3.4 KB
#[account] pub struct Leaderboard { pub rows: [(Pubkey, u16); 100], pub len: u8, pub bump: u8 }

/// ["season_vault", season]  MONO token account, authority = config. Funded by the rake share (section 3).
/// ["badge", season, player]  non-transferable cosmetic record.
```

| IX | Signer | Does |
|---|---|---|
| `create_season(id, start, end, rewards)` | Admin | |
| `join_queue(session)` + own bucket + one neighbour bucket | Player | Applies decay. Pairs with the oldest eligible entry (not in `recent`) in its own bucket, or in the neighbour bucket if that entry has waited > 600 slots (~4 min). On a pair, it inits the `Match` (Ranked, PickCommit) seeded by the joiner's nonce. Otherwise it appends itself. Entries expire after 1,500 slots. |
| `leave_queue` | Player | |
| settle (inside the final `reveal_turn` / `claim_timeout`) | n/a | Updates both profiles, `recent`, the leaderboard and pass XP (section 4), then closes the match to its payer |
| `claim_season_reward` | Player | After `end_ts`, before `claim_until_ts`. Needs `games ≥ 50` and `fresh_games ≥ 30`. Inits the badge and pays `rewards[tier].mono` from the season vault (fails cleanly if the vault is short; it never mints) |

### Matchmaking: an on-chain queue, no server
Buckets of 100 rating points with 8 slots each, 25 buckets. Pairing is a pure function of on-chain state, so anyone can check it. The rating gap is bounded by construction (same or neighbour bucket, so < 200). At 1,000 MAU with perhaps 30 concurrent queuers, a pair forms within seconds in the middle buckets. The tails (Master, deep Bronze) wait up to 4 minutes before widening.

### Tournaments
```rust
/// ["tournament", id u64]  single elimination, 32 players, ranked draft rules
#[account] pub struct Tournament { pub entry_fee: u64 /* MONO, may be 0 */, pub rake_bps: u16 /* 1_000 */,
    pub start_ts: i64, pub players: [Pubkey; 32], pub len: u8,
    pub bracket: [u8; 31] /* winner index per node */, pub round: u8,
    pub prize_split_bps: [u16; 3] /* 6_000, 3_000, 1_000 */, pub bump: u8 }   // ≈ 1.1 KB
/// ["tournament_escrow", tournament]  MONO token account
```
- `register` escrows the entry fee.
- `start_round` (anyone, after `start_ts`) seeds by ranked rating (ties by pubkey) and inits that round's `Match` accounts with `format = Tournament`.
- `advance(match)` (anyone) reads a Finished match and writes the winner into `bracket`. A no-show loses via `claim_timeout`.
- After the final, `payout` pays 60/30/10% of `pot − rake`. The rake goes to the season vault. Tournament matches use the K = 0 rule (they don't touch rating), so they can't be used to farm.

### Worked example
- **Draft.** A commits `{ban 103, picks [101, 202, 201], reserve 205}` (cost 3+2+2 = 7). B commits `{ban 101, picks [103, 203, 302], reserve 301}` (cost 3+2+1 = 6). After the bans: A = [205, 202, 201], leading with Ysolde. B = [301, 203, 302], leading with Emberpup.
- **Rating.** A is 1,420 (Gold III), B is 1,310 (Gold IV), d = 110. E_B = 3,599 − (10/50)·(3,599 − 2,966) = 3,473 bps, so E_A = 6,527. A wins with K = 20: ΔA = 20 · 3,473 / 10,000 = 6.95 → **+7**, and B gets **−7**.

### Rejected alternatives
- **Off-chain matchmaker with ed25519-signed queue tickets.** Lower latency, but the server picks pairings, and that's a trust point. The bucket queue has no operator.
- **Glicko-2.** Above.
- **Ranked with owned teams and normalized stats.** Kits still differ by rarity (the kit power band in DESIGN-v4 §2), so normalized stats don't remove the edge. A new player with only 3★s still can't field the meta.
- **On-chain double elimination / Swiss.** Doubles the bracket state for 32 players. Add it when there's demand.

### Open decisions
2.1 Cost cap 7 and one ban each.
2.2 Season length: 8 weeks proposed (matches a battle pass cycle).
2.3 Reward table: Gold badge; Platinum + 50 MONO; Diamond + 150; Master + 400; top 100 title. The budget check is in section 4.
2.4 Rake split between the arena vault (PvE) and the season vault: 50/50 proposed.
2.5 ~~Starter team~~ decided: `register` grants three loaner 3★ heroes (`Character.loaner = true`). Loaners can't be listed, bought, wagered or ascended, and don't count toward banner supply. They play ranked and PvE only.

---

## 3. Wager PvP

Wager uses **owned characters** with their real HeroDef stats. That's where owning a 5★ pays, and it's the reason the escrow exists. It is separate from ranked: no rating change, no pass XP.

### Flow and accounts
- **Bring 6, pick 3** (VGC-style). The challenger locks 3 to 6 owned characters in `create_wager`. The accepter sees them and locks 3 to 6 of its own. Then both commit-reveal `Pick { picks: [u8; 3] /* indices into own bring */ }`, with no bans. The accepter's counter-pick advantage is limited to the 6-pool, because the challenger chooses its 3 blind.
- **Escrow.** Reuses v3: `["battle_escrow", match]`, authority = config PDA (`instructions/battle.rs` already does pot, fee via `bps_of(pot, battle_fee_bps)` and the arena vault).
- **Rake.** `battle_fee_bps = 500` (5% of the pot), split by a new `Config.season_share_bps = 5_000`. Half goes to the arena vault and half to the current season vault.
- **Draw** (both wiped, or both timed out): full refund, no rake.

```rust
// Config gains:
pub wager_min: u64,          // 10 MONO   (1 USDC)
pub wager_max: u64,          // 1,000 MONO (100 USDC) per side
pub daily_wager_cap: u64,    // 5,000 MONO escrowed per wallet per UTC day
pub season_share_bps: u16,   // 5_000
pub minted_paid: u64, pub minted_grants: u64, pub burned: u64,   // makes invariant 4 checkable on chain

/// ["wager_profile", player]  public record shown in the lobby
#[account] pub struct WagerProfile { pub player: Pubkey, pub day: u32, pub staked_today: u64,
    pub games: u32, pub wins: u32, pub forfeits: u32, pub net: i64, pub bump: u8 }
```

| IX | Signer | Does | Errors |
|---|---|---|---|
| `create_wager(wager, target: Option<Pubkey>, rating_band: Option<(u16, u16)>, session)` + 3–6 Characters | Owner | Checks limits and the daily cap. Locks the characters (`in_battle`), escrows the wager, inits the Match (Open) | WagerOutOfRange, DailyCapReached, NotOwner, CharacterListed, AlreadyInBattle |
| `cancel_wager` | Challenger | Only while Open. Refunds and unlocks | NotOpen |
| `accept_wager(session)` + 3–6 Characters + their HeroDefs + the challenger's HeroDefs | Owner | Same checks. If `rating_band` is set, the accepter's current-season `RankedProfile.rating` must fall in it. Escrows and moves to PickCommit | NotTarget, OutOfBand, OwnChallenge |
| pick/turn commit/reveal, `claim_timeout` | as section 1 | Settle: winner gets `2w − fee`, unlocks all characters, updates both WagerProfiles | |

A rematch is just `create_wager` with `target = previous opponent`. No extra instruction.

### Timeouts and the chess clock
- A **commit** phase gives each player 25 free slots (~10 s) plus its own time bank. The bank starts at 750 slots (~5 min) per match. Committing late spends `slot − phase_start − 25` from the bank.
- A **reveal** phase is a fixed 75 slots (~30 s). Reveals are automatic in the client, using the session key.
- Miss either one: **forfeit** the match. Both miss: draw.
- So the worst stall for a ~10-turn match is about 10 × (10 s + 30 s) + 5 min ≈ 12 min, not unbounded. B6 holds: every non-Finished phase has a deadline.

### Defences

| Threat | Defence | What's left |
|---|---|---|
| **Collusion / wash trading** (two wallets pass MONO through wagers) | MONO is already freely transferable, so a wager gives nothing a transfer doesn't, except that it costs 5%. Wager volume earns nothing: no XP, no rating, no rewards | None worth fixing. Never add volume-based rewards to wagers. |
| **Wash trading for rank/rewards** | Wagers don't touch rating or the pass. Ranked has the K = 0 repeat rule, the `fresh_games ≥ 30` gate, and Elo is zero-sum (feeding one account drains the feeders; gains vanish beyond a ~400 gap) | Queue sniping (section 5). |
| **Smurfing** (a strong player on a new wallet hustles weaker players) | The lobby shows `WagerProfile` and the ranked rating. `rating_band` lets a challenger refuse anyone above a rating. `target` makes private matches | Off-chain identity isn't checkable. A smurf with no history is visible as "no history". |
| **Bots** (a solver plays the deterministic game perfectly) | Daily cap per wallet. Public records. Nothing on chain can tell a bot from a human | **High.** See section 5. |
| **Griefing by stalling** | Chess clock plus forfeit | A griefer can waste ~5 min of bank per match, but loses the match. |
| **Character dumping mid-match** | `in_battle` blocks `list` (v3 B3) | None. |
| **Rematch farming between two wallets** | `["pair", min(a,b), max(a,b), day]` counter: at most 5 wager matches per pair per UTC day | Many-wallet rings. Same answer as collusion: wagers earn nothing but the rake cost |
| **Over-staking** | `wager_max` 100 USDC per side, `daily_wager_cap` 500 USDC per wallet | Multi-wallet bypasses the daily cap. It's a harm-reduction limit, not a control. |

### Worked example
Each side stakes 200 MONO. The pot is 400. The fee is 400 · 500 / 10,000 = 20. 10 goes to the arena vault and 10 to the season vault. The winner receives 380. B2 holds: escrow is 400 until settle, 0 after.

### Rejected alternatives
- **Wager on the ranked draft** (no ownership). Then owning heroes would be worth nothing anywhere. Owned teams are the natural wager format. Ranked is the fair format.
- **Open matchmaking queue for wagers.** Explicit challenges with visible records and bands let players choose whom they risk money against.
- **Default move on non-reveal** instead of forfeit. Section 5 explains why.

### Open decisions
3.1 Stake limits (10 to 1,000 MONO per side, 5,000 MONO per day).
3.2 Rake 5% and the 50/50 split.
3.3 Should wager matches be eligible for rating at all? Proposed: no.

---

## 4. Revenue (Genshin mapping)

### Mapping
| Genshin | Monomons | Mechanism |
|---|---|---|
| Genesis Crystals (paid) → Primogems | MONO bought with USDC at 0.10 (`buy_mono`, exists) | Unchanged |
| Wishes, 50/50, 90 pity | Pulls burn 10 MONO; DESIGN-v4 pity (soft 74, hard 90, 50/50 with guarantee) | Built (`v4/gacha.rs`) |
| Welkin Moon, Battle Pass | **Dropped.** Both sold MONO below the top-up rate for USDC, which would be a second USDC path. `buy_mono` is the only one. Season rewards stay free (section 2.3) | n/a |
| Outfits | **Skins** (per hero_id) and card frames, priced in MONO, non-transferable | `["skin", skin_id, player]`. Art stays off-chain (DESIGN-v4 §8). The price is burned. |
| No player market | **Marketplace**, priced in MONO with a 5% fee in MONO (`resale_fee_bps = 500`, cap 2,000; `instructions/market.rs`) | The seller gets 95%. The fee is transferred to the admin's MONO account, not burned, so a sale never changes MONO supply. |
| n/a | **Wager rake** 5% of the pot, in MONO | Section 3 |
| n/a | **Tournament entry**, MONO, 10% rake | Section 2 |

**Invariant 4.** MONO supply = `minted_grants + minted_bought − burned`. The marketplace only moves MONO, and nothing else mints it. USDC moves in exactly one place: `buy_mono`, player to treasury. No other instruction takes or pays USDC.

**Count revenue once.** The only income is the USDC that `buy_mono` sends to the treasury. Pull burns, skin burns, rake, entry fees and the marketplace fee are **MONO sinks**: they are why players top up, not extra money. Adding them to the USDC line would double-count. The marketplace fee also leaves the treasury with MONO, which is a reserve for season rewards, not income.

### Worked monthly estimate, 1,000 MAU

Assumptions (stated, not measured):
- Spend per month: 80% non-payers; 12% minnows at 10 USDC; 6% dolphins at 60; 2% whales at 400. Gross player spend = 120·10 + 60·60 + 20·400 = **12,800 USDC** (ARPPU 64, ARPU 12.8). All of it is `buy_mono`.
- Marketplace: 600 trades a month at 150 MONO average (≈ 15 USDC).
- Wagers: 150 active wager players × 30 matches / 2 = 2,250 matches at 80 MONO per side.
- Tournaments: 4 per month × 32 players × 20 MONO.
- New players: 150 a month × 100 MONO starter grant.

| Line | Calculation | USDC / month |
|---|---|---|
| MONO top-ups | 12,800 / 0.10 = 128,000 MONO | 12,800 |
| Marketplace fee | none in USDC (paid in MONO, see the next table) | 0 |
| **Treasury USDC** | | **≈ 12,800** |

MONO balance check (sinks, not revenue):

| MONO in | per month | MONO out | per month |
|---|---|---|---|
| Top-ups | 128,000 | Pull burns (≈ 16,000 pulls) | 160,000 |
| Grants 150 × 100 | 15,000 | Wager rake 2,250 × 160 × 5% | 18,000 |
| | | Tournament rake 4 × 640 × 10% | 256 |
| | | Marketplace fee to treasury MONO 600 × 150 × 5% (transferred, not burned) | 4,500 |
| **Total** | **143,000** | **Total (burned + moved)** | **182,756** |

The out side exceeds the in side because players also spend MONO they held from earlier months. The table shows flows, not a closed balance.

**Conservative case**: 6% of MAU pay anything (40 light at 6 USDC, 15 mid at 60, 5 high at 400) and 1,800 USDC of marketplace volume.

| Line | Calculation | USDC / month |
|---|---|---|
| MONO top-ups | 240 + 900 + 2,000 | 3,140 |
| **Treasury USDC** | | **≈ 3,140** |

- Plan on the conservative case. The optimistic table above needs 20% of MAU paying, which is high for a new title.
- **Concentration.** In the conservative case 5 high spenders are 64% of cash. Losing them cuts revenue by about two thirds.
- **Sensitivity.** 3% paying gives about 1,800; 10% gives about 6,000.
- **Banner supply caps revenue.** About 2,000 pulls a month at this scale sell 20% of a 10,000-card banner over 21 days. Size banner supply to the population, or the cap binds before conversion does.
- **Revenue is not profit.** Not counted: Switchboard fees, SOL rent and fees, on-ramp processor fees, hosting, art.
- **Pity disclosure.** When a banner's 5★ stock sells out, pity falls back to a 4★ (DESIGN-v4 §5). The summon screen must show live 5★ stock next to the pity counter, or the guarantee misleads.
- In the conservative case the season vault takes in far less rake, so the section 2.3 reward table must shrink or be funded by a one-time treasury MONO purchase (open decision 4.3).

The rake is not destroyed. The arena-vault half pays PvE winners and the season-vault half pays season rewards. Season budget check: 18,000 × 50% × 56/30 ≈ 16,800 MONO per season into the season vault. If 45 players (15% of ~300 ranked players) reach Platinum+ at an average 120 MONO, that's ≈ 5,400. The vault covers it 3×, and the surplus seeds free tournaments.

### No pay-to-win in ranked
1. **Draft from the full roster.** Ownership is never checked, so money buys nothing in a ranked game. This is Pokemon Showdown's rule.
2. **Cost cap 7** (section 2), so the draft itself can't stack 5★s.
3. **Frozen HeroDefs.** No levels, constellations or upgrades exist (DESIGN-v4 §6 rejected them), so there's no stat axis to buy.
4. Owning a hero gives ranked a **cosmetic** only: your serial ("#17 of 107") and skin show when you pick a hero you own.
5. Pass XP is capped per day, and the premium track gives MONO and cosmetics, never power.

Paying matters in wagers (owned teams) and PvE. That's the honest trade: the money mode is opt-in, and the competitive mode is clean.

### Rejected alternatives
- **Free-track MONO.** Every free MONO is farmable by bot wallets (ranked games are cheap) and is an unpaid mint.
- **Pass XP from wagers.** It turns wash trading into XP.
- **USDC-priced pulls.** Kills the MONO sink, which is the top-up engine, and complicates invariant 4.

### Open decisions
4.1 Card value 4× vs Genshin's ~10×, and the pass at 10 USDC per 8 weeks.
4.2 Whether skins are tradable (more market fees, more real-money exposure).
4.3 Season rewards: shrink them to what the rake funds in the conservative case, or seed the season vault from the treasury.

---

## 5. Cheat-proof outcomes

### Commit-reveal
```
commit = sha256("monomons:arena:v1" || program_id || match_pubkey || rules_hash || turn u16 LE || side u8 || borsh(action) || salt[32])
```
- `rules_hash` is `sha256` of the type chart, cost table and arena constants, pinned into `Match` at init. A rules change between seasons can't change how an in-flight match resolves, and a commit made under old rules can't be revealed under new ones. `program_id` stops replay against a fork or a redeploy.
- Binding `match`, `turn` and `side` stops replay across matches and turns. It also stops **mirroring**: without `side`, a player could copy the opponent's commit hash, then copy their reveal.
- `salt` is 32 bytes. There are only 6 possible actions, so a short or missing salt is brute-forced instantly. The client derives `salt = HMAC-SHA256(session_secret, match || turn || side)`, so a page reload can recover it without storage and nothing is sent anywhere.
- **No reveal before both commits.** `reveal_*` requires `committed == [true, true]` (phase TurnReveal).
- **Legality is checked at reveal, and an illegal action becomes Basic.** The commit already fixed the action, so coercing it gives the revealer no choice to exploit, and a client bug (a skill that went on cooldown from a stun) doesn't cost the whole match. An illegal *switch* becomes Basic too. Only a non-reveal forfeits.

### Non-reveal = forfeit
A default move (say Basic) on non-reveal would still hand the last revealer a free option. It sees the opponent's revealed action, then picks between its own committed move and the default by revealing or not. Forfeiting the match makes withholding always worse than revealing. The cost lands on honest players with bad connections, so the reveal is automatic (session key, no wallet popup) and the window is 30 s.

### Randomness: combined salts, not VRF
The only random input is the speed-tie coin: `coin = sha256(salt0 || salt1 || turn)[0] & 1`.
- Neither salt is known to the other side before both commits.
- The last revealer can compute the coin before revealing. The only way to "use" that is to not reveal, which forfeits. So the coin can't be biased for less than the whole match.
- **Why not VRF.** Switchboard adds a third tx and 1–2 slots per turn, plus an oracle dependency that is dead on devnet today (DESIGN-v4 §6 `abandon_pull`). It buys nothing here, because nothing worth more than the match rides on a single coin.
- If crits or accuracy are ever added (rejected in section 1), this choice must be revisited. Then a single turn's randomness could be worth more than a forfeit at the end of a lost match, and only VRF (committed before moves) would be unbiasable.

### Who can settle
- Settlement happens **inside** the completing `reveal_turn`, or in `claim_timeout`, which **anyone** may call after a deadline. Same rule as v3's `reveal` and `claim_timeout`.
- Deadlines are disjoint: a reveal is valid at `slot ≤ deadline`, a claim at `slot > deadline`. A leader can't land both in a way that matters.
- Payouts go to `players[winner]` from the escrow PDA. The caller's identity never affects the result.

### What anyone can re-verify
- `transcript = sha256(prev || turn || action0 || action1 || salt0 || salt1)`, folded at every resolve. It's emitted in `MatchSettled { transcript, winner, snaps }` before the account closes.
- A verifier fetches the match's transactions, decodes the reveal args, replays `resolve_turn` from `snaps`, and checks both the transcript and the winner. The `snaps` came from frozen HeroDef PDAs (checked at reveal_pick), so they can be checked again against current chain state.
- Rating changes are a pure function of the two profiles before the match and the winner.

### Front-running, MEV and RPC leaks
- **Commit phase.** The tx carries only a hash. Leaders, Jito searchers and RPC nodes learn nothing except timing (how long you took to choose).
- **Reveal phase.** A leader sees a reveal before it lands, but the opponent's commit is already fixed, so there's nothing to front-run.
- **Censorship.** A leader colluding with the opponent could drop your reveal. The 75-slot window spans ~19 leader rotations (4 slots each), so it takes a large colluding stake to force a forfeit.
- **RPC preflight/simulate** of a reveal exposes the salt only after the opponent has committed: harmless. A commit is never simulated with the salt.
- **Client hazard.** Any "auto-reveal service" or analytics that receives the salt before the opponent commits is a real leak. Rule: the salt never leaves the browser before the reveal tx.

### What remains exploitable

| Exploit | How bad | Mitigation in this design |
|---|---|---|
| **Program upgrade authority** can change the rules or drain escrow | **Critical (trust).** Every guarantee in this section assumes the program can't change under a match | Upgrade authority to a multisig with a timelock before mainnet, freeze after audit, and say so in the UI |
| **Engine bug** (overflow, a kit combination that stalls, rounding that favours a side) | High | `resolve_turn` is pure: fuzz it, run `sim/` over every legal 3-hero team pair, and `MAX_TURNS` bounds every match |
| **Solver bots in wagers.** The game is deterministic with small simultaneous choices, so a bot can play near-optimal mixed strategies and farm humans for MONO, which cashes out via pulls and the USDC market | **High.** It's the main economic risk of wager PvP | Caps, public records, `rating_band`. No on-chain fix exists. Consider the variant in section 6. |
| **Ranked queue sniping.** Two colluding wallets join the same bucket seconds apart and get paired | Medium at 1,000 MAU (low concurrency) | K = 0 repeats, `fresh_games ≥ 30`, Elo is zero-sum, and rewards only start at Platinum |
| **Multi-wallet daily-cap bypass** | Low to medium | Cap is harm reduction only |
| **Leader censorship of a reveal** | Low | 75-slot window |
| **Timing tells** (decision time is public) | Low | None needed |
| **Last revealer sees the result first** | None | Forfeit = loss |

New invariants, fuzzed like B1 to B7: **R1** the transcript is reproducible from `snaps` plus revealed actions. **R2** an action is revealed only with the salt its commit matched. **R3** at most one `resolve_turn` per turn. **R4** every phase has a deadline path to Finished.

### Rejected alternatives
- **VRF per turn.** Above.
- **XOR of salts revealed by a referee/server.** A trusted party. CLAUDE.md puts referee-signed results out of scope.
- **Timelock encryption of moves** (so no reveal tx is needed). There's no practical on-chain verifier on Solana today, and it's more machinery than one reveal tx.

### Open decisions
5.1 Forfeit-on-non-reveal is harsh for flaky connections. Accept, or give one "reconnect" per match (+75 slots)?

---

## 6. Legal and risk note (not legal advice; get counsel before mainnet)

Exposure, from the code as it stands:
- MONO is bought with USDC and is a **plain transferable SPL token**, so it can get an off-platform price.
- Characters sell for **MONO** on the marketplace, so there is no in-game route from MONO to USDC. MONO can still get an off-platform price because it is a plain SPL token.
- So a MONO wager is a wager of money's worth. Wager PvP and paid-entry tournaments have prize + consideration. Whether it's "chance" depends on the jurisdiction's skill test. The battle is deterministic and skill-heavy, which helps.
- **PvE wagers are the worst**: a staked bet against the house whose result depends on VRF enemy moves (CLAUDE.md "PvE: needs randomness every turn"). That's chance + consideration + prize.
- Paid gacha with a cash-out market is a loot-box issue in some places (Belgium treats paid loot boxes as gambling, for example) regardless of the arena.

### Variant "No Stakes"
1. Remove wager PvP and paid-entry tournaments. Free tournaments with cosmetic prizes stay.
2. PvE stakes nothing. It rewards pass XP and cosmetics. The arena vault becomes unnecessary.
3. Season rewards become cosmetic only (no MONO).
4. Deploy MONO for v4 as a **Token-2022 mint with the NonTransferable extension**. v4 uses a new program id and new mint anyway (DESIGN-v4 §6 Migration). Mint and burn still work, and no escrow is needed once wagers are gone. This removes MONO's off-platform price.

Revenue cost (from the section 4 model): it removes 18,256 MONO a month of rake sinks, which is ≈ 1,826 USDC of top-up demand if those players don't redirect the spend. Assume also that 20% of whale spend is driven by wager competition (1,600 USDC). The cost is **≈ 1.8k–3.4k USDC a month, 14–27% of 12,800**. The marketplace fee is paid in MONO, so it is not part of this number. What doesn't go away is the gacha-plus-market loot-box exposure, since MONO is bought with USDC. Removing that means bound (non-tradable) characters, which costs the MONO fee and the scarcity premium that is the project's premise ("players own what they pull"). I don't recommend that.

### Open decision
6.1 Ship No Stakes first (recommended for any public launch before counsel signs off). `Config.wagers_enabled` defaults to **false**, so wagers are off until you turn them on for jurisdictions where counsel clears it.

---

## 7. Lifecycles

### Wager match
```mermaid
stateDiagram-v2
    [*] --> Open: create_wager (lock 3-6 chars, escrow w)
    Open --> [*]: cancel_wager (refund, unlock)
    Open --> PickCommit: accept_wager (lock, escrow w)
    PickCommit --> PickReveal: both commit_pick
    PickCommit --> Finished: claim_timeout (missing side forfeits; both missing = draw)
    PickReveal --> TurnCommit: second reveal_pick (snapshot teams)
    PickReveal --> Finished: claim_timeout / invalid team (forfeit)
    TurnCommit --> TurnReveal: both commit_turn
    TurnCommit --> Finished: claim_timeout (bank empty → forfeit)
    TurnReveal --> TurnCommit: second reveal_turn → Continue
    TurnReveal --> Replace: second reveal_turn → active fainted
    TurnReveal --> Finished: second reveal_turn → Win / Draw, or claim_timeout
    Replace --> TurnCommit: choose_replacement (one side) or commit+reveal Switch (both)
    Replace --> Finished: claim_timeout
    Finished --> [*]: settle in same ix (winner 2w − fee; draw refunds) and close
```

### Ranked match
```mermaid
stateDiagram-v2
    [*] --> Queued: join_queue (decay applied)
    Queued --> [*]: leave_queue / entry expires (1,500 slots)
    Queued --> PickCommit: join_queue by an eligible opponent (Match init)
    PickCommit --> PickReveal: both commit_pick (ban, 3 picks, reserve)
    PickReveal --> TurnCommit: second reveal_pick (bans applied, cost ≤ 7, snapshot)
    TurnCommit --> TurnReveal: both commit_turn
    TurnReveal --> TurnCommit: Continue
    TurnReveal --> Replace: active fainted
    Replace --> TurnCommit: replacement chosen
    PickCommit --> Finished: claim_timeout
    PickReveal --> Finished: claim_timeout / invalid team
    TurnCommit --> Finished: claim_timeout
    TurnReveal --> Finished: Win / Draw / timeout
    Replace --> Finished: claim_timeout
    Finished --> [*]: Elo update, recent[], leaderboard, pass XP, close
```

---

## 8. Phasing (stacked PRs)

Precondition: DESIGN-v4's own instruction wiring (`create_hero`, banner, `pull(count)`, `reveal`, Character with `hero_id`) lands first, because arena matches need on-chain HeroDefs. Each arena PR below keeps the 30 existing tests green and adds its own.

| PR | Scope | Size | Proof |
|---|---|---|---|
| A1 | `types.rs`: `Element`, `CHART`, `Snap`, `Action`, `Field`, `HeroState` (= `SideState`). `combat.rs`: refactor `apply_effect` to take `(me, foe)` and `mult_bps`, which `act` keeps using. New `resolve_turn`. Pure. | ~400 lines | Existing 22 combat tests unchanged; ~15 new: chart, switch clears volatiles, priority order, Quick, stun cancel, replace, draw, turn cap, determinism |
| A2 | `v4/arena.rs` pure helpers: `commitment()`, `coin()`, `fold_transcript()`, `pick_valid()` (cost cap, reserve rule, bans) and `rating.rs` (`expected_bps`, `delta`, tiers, decay). | ~300 | Golden vectors: the section 2 worked example (+7/−7), the hash layout fixed by a test vector the TS client also checks |
| A3 | `Match` account + direct unrated challenge (no queue): `create_match`, `commit_pick`/`reveal_pick`, `commit_turn`/`reveal_turn`, `choose_replacement`, `claim_timeout`, session keys, chess clock. | ~600 | LiteSVM: full match; non-reveal forfeit; mirror-commit attack rejected; replay from events reproduces the transcript |
| A4 | Ranked: `Season`, `RankedProfile`, `Queue`, settle → Elo, `recent`, decay, `touch_profile`, `Leaderboard`. | ~500 | LiteSVM: queue pairs within buckets, repeat-opponent K = 0, decay; fuzz: Σ rating change = 0 for equal K |
| A5 | Wager: `create_wager`/`cancel`/`accept` (bring-6), escrow + rake split, limits, `WagerProfile`, `wagers_enabled` flag. | ~500 | B1–B7 re-run on `Match`; rake math example; daily cap |
| A6 | Season vault, `claim_season_reward`, badges. | ~250 | Never pays more than vault (B5-style) |
| A7 | Revenue products: Moon Card, Arena Pass (XP written by A4 settle), skins; `minted_paid`/`minted_grants`/`burned` counters. | ~400 | Invariant 4 (amended) checked against counters in the REQ-44-style fuzz |
| A8 | Tournaments. | ~400 | 32-player bracket end to end in LiteSVM; payout sums to pot − rake |
| A9 | App: draft UI, battle screen, session-key auto-reveal, replay verifier (TS port of `resolve_turn` checked against A1 vectors). | app | `monomons-solana:verify` skill run with two burner players |

If section 6.1 picks No Stakes, A5 shrinks to the flag (off) and A8 drops entry fees. Everything else is unchanged.

---

## Open decisions, collected
1.1 Element chart and mapping · 1.2 Quick replacing ExtraTurn · 1.3 team size 3, 60-turn cap · 1.4 PvE on teams · 2.1 cost cap 7, one ban · 2.2 8-week seasons · 2.3 reward table · 2.4 rake split · 3.1 stake limits · 3.2 5% rake · 3.3 wagers unrated · 4.1 card and pass pricing · 4.2 tradable skins · 4.3 season reward funding · 5.1 reconnect grace · 6.1 ship No Stakes first.

---

## How this doc was made

Four independent drafts (Opus, Sonnet, Haiku, GPT) from one brief, scored by a Sonnet judge on cheat resistance, fit with the existing code, competitive integrity, economics honesty, legal clarity and buildability. Base: the Opus draft (28/30, tied with Sonnet), chosen for the tightest cheat story (forfeit on non-reveal, no oracle in battles), a ranked mode that money can't buy (draft from the full roster), and the most concrete no-stakes variant. Grafts:
- Sonnet: the conservative revenue case, concentration, sensitivity and supply cap; coercing an illegal reveal to Basic; the upgrade-authority and engine-bug risks; invariants R1 to R4.
- GPT: `program_id` and `rules_hash` in the commitment; the season-end grace rule; wagers off by default; the pity-under-sold-out disclosure.
- Haiku and Sonnet: the per-pair daily wager limit.

Rejected from the losers: GPT's off-chain matchmaker (a trusted operator) and per-match VRF (an oracle dependency for one tie bit); Haiku's default move on non-reveal (it gives the last revealer a free option); seasonal kit overrides (a second balance surface beside frozen HeroDefs).
