use anchor_lang::prelude::*;

use crate::types::*;

#[account]
#[derive(InitSpace)]
pub struct Config {
    pub admin: Pubkey,
    /// The admin's USDC token account. `buy_mono` is the only instruction that pays it.
    pub treasury: Pubkey,
    pub usdc_mint: Pubkey,
    /// USDC base units per 1 MONO (10^6 MONO base units).
    pub mono_price: u64,
    /// MONO base units.
    pub starter_grant: u64,
    pub resale_fee_bps: u16,
    pub turn_timeout_slots: u64,
    /// The three 3★ heroes `register` grants as loaners. `None` until the admin calls `set_loaners`.
    pub loaners: Option<[u16; 3]>,
    pub bump: u8,
    /// Most Stardust one wallet can win from PvE per `MONTH` period.
    pub pve_cap: u64,
    /// Stardust ledger: every Stardust ever granted. Held by players = granted - burned.
    pub stardust_granted: u64,
    /// Stardust ledger: every Stardust ever spent on pulls.
    pub stardust_burned: u64,
    /// The wager tables: a PvP duel or arena match stakes exactly one of these `stake`s per side.
    pub tables: [Table; TABLES],
    /// Most MONO one settled pot pays in rake.
    pub rake_cap: u64,
    /// Shards `fuse` credits per burned copy, by rarity byte (3★, 4★, 5★). The admin retunes it monthly.
    pub fuse_reward: [u16; 3],
}

pub const TABLES: usize = 5;

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct Table {
    /// MONO base units per side.
    pub stake: u64,
    /// Rake on the pot (both stakes), before `rake_cap`.
    pub rake_bps: u16,
}

impl Config {
    /// The rake on a pot of two `stake`s, or `None` when `stake` is not a table's.
    pub fn rake(&self, stake: u64) -> Option<u64> {
        let t = self.tables.iter().find(|t| t.stake == stake && stake > 0)?;
        let pot = u128::from(stake) * 2;
        let rake = pot * u128::from(t.rake_bps) / u128::from(crate::constants::BPS);
        Some(u64::try_from(rake).ok()?.min(self.rake_cap))
    }
}

#[account]
#[derive(InitSpace)]
pub struct Player {
    pub wallet: Pubkey,
    pub bump: u8,
    /// Free soft currency, a counter rather than a token so it can never be transferred.
    pub stardust: u64,
    /// The `MONTH` period `pve_won` counts for.
    pub pve_period: u32,
    /// Stardust won from PvE in `pve_period`, at most `config.pve_cap`.
    pub pve_won: u64,
    /// The last `MONTH` period `claim_missions` paid for.
    pub missions_period: Option<u32>,
    /// Cosmetic currency from `fuse`. Never convertible to MONO.
    pub shards: u64,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct Stats {
    pub hp: u16,
    pub atk: u16,
    pub def: u16,
    pub spd: u16,
}

#[account]
#[derive(InitSpace)]
pub struct Listing {
    pub seller: Pubkey,
    /// MONO base units.
    pub price: u64,
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Mode {
    Pvp,
    Pve,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Status {
    /// PvP challenge waiting for an accepter.
    Open,
    /// Waiting for the side in `to_move` to act.
    Active,
    /// PvE: a move is committed and waits for its randomness.
    AwaitingRandomness,
    Finished,
}

/// Side 0 is the challenger (the player in PvE), side 1 the opponent or enemy.
pub const CHALLENGER: u8 = 0;
pub const OPPONENT: u8 = 1;

/// ["hero", hero_id u16 LE]. Admin-created; frozen (`locked`) once a banner or enemy uses it.
#[account]
#[derive(InitSpace)]
pub struct HeroDef {
    pub hero_id: u16,
    pub rarity: Rarity,
    pub stats: Stats,
    pub kit: Kit,
    pub constellations: [Bonus; 6],
    pub locked: bool,
    pub bump: u8,
    /// Arena type (docs/DESIGN-v4-arena.md section 1).
    pub element: Element,
}

/// What `create_hero` accepts. `hero_id` is the instruction arg.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeroInput {
    pub rarity: Rarity,
    pub stats: Stats,
    pub kit: Kit,
    pub constellations: [Bonus; 6],
    pub element: Element,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct SlotInput {
    pub hero_id: u16,
    pub supply: u32,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq, Eq, Debug)]
pub struct BannerInput {
    pub price: u64,
    pub start_ts: i64,
    pub end_ts: i64,
    pub featured: Option<u16>,
    pub slots: Vec<SlotInput>,
    pub odds: Odds,
    /// Main banners take Stardust as well as MONO; premium banners take MONO only.
    pub accepts_soft: bool,
}

/// ["banner", banner_id u64 LE]
#[account]
#[derive(InitSpace)]
pub struct Banner {
    pub banner_id: u64,
    /// MONO base units per single pull.
    pub price: u64,
    /// Pulls are allowed in [start_ts, end_ts); reveals any time.
    pub start_ts: i64,
    pub end_ts: i64,
    pub featured: Option<u16>,
    /// `slots[slot_count..]` are zeroed and ignored.
    pub slots: [HeroSlot; MAX_SLOTS],
    pub slot_count: u8,
    /// Reserved by unrevealed pulls.
    pub pending: u32,
    pub bump: u8,
    /// `pull` may be paid in Stardust, at `price` Stardust a pull.
    pub accepts_soft: bool,
    pub odds: Odds,
}

impl Banner {
    pub fn slots(&self) -> &[HeroSlot] {
        &self.slots[..self.slot_count as usize]
    }
    pub fn slots_mut(&mut self) -> &mut [HeroSlot] {
        &mut self.slots[..self.slot_count as usize]
    }
    pub fn total_supply(&self) -> u32 {
        self.slots().iter().map(|s| s.supply).sum()
    }
    pub fn minted(&self) -> u32 {
        self.slots().iter().map(|s| s.minted).sum()
    }
}

/// ["pity", banner, player]. One per player per banner; also gates one in-flight pull.
#[account]
#[derive(InitSpace)]
pub struct Pity {
    pub track: PityTrack,
    pub in_flight: Option<Pubkey>,
    pub bump: u8,
}

/// ["pull", randomness_account]: the client picks any unused key to seed it.
#[account]
#[derive(InitSpace)]
pub struct Pull {
    pub player: Pubkey,
    pub banner: Pubkey,
    pub randomness: Pubkey,
    pub count: u8,
    pub pulled_slot: u64,
    pub revealed: bool,
    pub bump: u8,
    /// The slot whose hash reveals this pull.
    pub target_slot: u64,
    /// Paid with Stardust: its Characters are soulbound.
    pub soulbound: bool,
}

/// ["character", pull, index u8], or ["loaner", player, index u8]. Stats and kit come from
/// HeroDef[hero_id], modified by `constellation` (see `constellation::effective_*`).
#[account]
#[derive(InitSpace)]
pub struct Character {
    pub owner: Pubkey,
    pub banner: Pubkey,
    pub hero_id: u16,
    /// "#17 of 107": the slot's `minted` right after this copy was awarded.
    pub serial: u32,
    pub listed: bool,
    pub in_battle: bool,
    /// 0..=6, raised by `ascend`; selects how many of the HeroDef's constellation bonuses apply.
    pub constellation: u8,
    /// Free starter copy from `register`: no banner, never listed, wagered in PvP or ascended.
    pub loaner: bool,
    pub bump: u8,
    /// Minted by a Stardust pull: plays everywhere but is never listed, so free Stardust can't become
    /// tradable banner supply.
    pub soulbound: bool,
}

/// ["enemy", enemy_id]. An enemy is a HeroDef that is on no banner, plus the Stardust a win pays.
#[account]
#[derive(InitSpace)]
pub struct Enemy {
    pub enemy_id: u64,
    pub hero_id: u16,
    /// Stardust a win pays, before the player's per-period cap.
    pub reward: u64,
    /// Highest hero rarity allowed to fight this enemy.
    pub max_rarity: Rarity,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Battle {
    pub mode: Mode,
    pub status: Status,
    pub challenger: Pubkey,
    pub challenger_char: Pubkey,
    /// PvP: the accepter, default while Open. PvE: default.
    pub opponent: Pubkey,
    pub opponent_char: Pubkey,
    /// PvP: only this wallet may accept, if set.
    pub target: Option<Pubkey>,
    /// PvE only.
    pub enemy: Pubkey,
    /// MONO base units, per side. PvE: 0, PvE is never staked.
    pub wager: u64,
    /// Combat state; `duel.to_move` is the side to act (PvE: the side that acts first each round).
    pub duel: Duel,
    pub deadline_slot: u64,
    pub pending_move: Move,
    /// The slot whose hash resolves the pending move; 0 when no move is pending.
    pub pending_target_slot: u64,
    pub winner: u8,
    pub bump: u8,
}

// ---------- Arena (docs/DESIGN-v4-arena.md) ----------

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum Phase {
    /// Created, waiting for the named opponent to join.
    Open,
    PickCommit,
    PickReveal,
    /// Also the round in which both sides replace fainted actives at once (`Action::Switch`).
    TurnCommit,
    TurnReveal,
    /// One side replaces its fainted active in the clear with `choose_replacement`.
    Replace,
    Finished,
}

/// One locked Character, its hero and its constellation level. `ascend` refuses a Character
/// in battle, so the level read at lock time holds until the match closes.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct Brought {
    pub character: Pubkey,
    pub hero_id: u16,
    pub constellation: u8,
}

/// ["match", creator, nonce u64 LE]. A direct, unrated challenge. No global counter, so no write-lock hotspot.
#[account]
#[derive(InitSpace)]
pub struct Match {
    pub phase: Phase,
    /// [creator, opponent]. Side 0 is the creator.
    pub players: [Pubkey; 2],
    /// May sign commits, reveals and replacements for its side.
    pub sessions: [Pubkey; 2],
    pub bring: [[Brought; BRING_MAX]; 2],
    pub bring_len: [u8; 2],
    pub picks: [Option<Pick>; 2],
    /// The two teams after bans, filled when both picks are revealed.
    pub snaps: [[Snap; TEAM]; 2],
    pub field: Field,
    /// Commit-reveal rounds completed: the picks are round 0.
    pub round: u16,
    pub commits: [[u8; 32]; 2],
    pub committed: [bool; 2],
    pub revealed: [Option<Action>; 2],
    pub salts: [[u8; 32]; 2],
    pub phase_start: u64,
    /// Chess-clock slots left per side.
    pub bank: [u32; 2],
    pub rules_hash: [u8; 32],
    pub transcript: [u8; 32],
    /// Set when Finished; `None` is a draw.
    pub winner: Option<u8>,
    pub nonce: u64,
    pub bump: u8,
    /// MONO per side, escrowed at `["match_escrow", match]`. 0 for ranked matches, which are never staked.
    pub stake: u64,
    /// Ranked matches are created by `pair_queue` and rated once by `rate_match` before they close.
    pub ranked: bool,
    pub season: u16,
    pub rated: bool,
    /// Paid the rent; `close_match` and `cancel_match` return it here.
    pub payer: Pubkey,
    /// Ranked: the season's `end_ts + SEASON_GRACE`. `rate_match` is refused after it, and `close_match`
    /// then closes the match unrated, so the board is final once the grace ends.
    pub rate_by: i64,
}

// ---------- Ranked (docs/DESIGN-v4-arena.md section 2) ----------

/// ["season", id u16 LE]. Matches pair before `end_ts` and rate until `end_ts + SEASON_GRACE`; then the
/// board is final. Seasons are created with consecutive ids, one after another.
#[account]
#[derive(InitSpace)]
pub struct Season {
    pub id: u16,
    pub start_ts: i64,
    pub end_ts: i64,
    pub bump: u8,
    /// `pay_season_rewards` has run.
    pub paid: bool,
}

/// Share of the season vault each leaderboard rank 1..=10 receives: 50% in all.
pub const RANK_BPS: [u16; 10] = [1_500, 1_000, 700, 500, 400, 300, 250, 150, 100, 100];

/// ["cosmetic", id]. A cosmetic costs `price_mono` MONO (burned) or `price_shards` shards; 0 means not sold for that.
#[account]
#[derive(InitSpace)]
pub struct Cosmetic {
    pub id: u8,
    pub price_mono: u64,
    pub price_shards: u64,
    pub bump: u8,
}

/// ["cosmetics", player]. Bit `id` set = owned.
#[account]
#[derive(InitSpace)]
pub struct Wardrobe {
    pub owned: [u8; 32],
    pub bump: u8,
}

pub const RECENT: usize = 32;

/// What the recent-opponent ring stores for a player: the first 8 bytes of the key. 32 full keys
/// would push three full queues past the 32 KB heap; a collision only skips one pairing.
pub fn short(p: &Pubkey) -> u64 {
    u64::from_le_bytes(p.to_bytes()[..8].try_into().unwrap())
}

/// ["rank", season u16 LE, player]. Tier and provisional status are derived from `rating` and `games`.
#[account]
#[derive(InitSpace)]
pub struct RankedProfile {
    pub player: Pubkey,
    pub season: u16,
    pub rating: u16,
    pub peak: u16,
    pub games: u16,
    pub wins: u16,
    pub losses: u16,
    pub draws: u16,
    /// Games rated with K > 0.
    pub fresh_games: u16,
    /// The last `RECENT` opponents (`short` keys), a ring written at `recent_i`.
    pub recent: [u64; RECENT],
    pub recent_i: u8,
    /// The tier shown in the app: rises at once, falls only 25 below its floor (`rating::held_tier`).
    pub tier_held: u8,
    pub last_played_ts: i64,
    /// Decay weeks already charged since `last_played_ts`, so lazy decay never charges a week twice.
    pub decayed_weeks: u16,
    /// Seeds this player's next ranked match (`RANKED_NONCE | nonce`).
    pub nonce: u64,
    pub queued: bool,
    /// The ranked match this player is in, until it is rated.
    pub active_match: Option<Pubkey>,
    pub bump: u8,
}

impl RankedProfile {
    pub fn provisional(&self) -> bool {
        self.games < crate::rating::PROVISIONAL_GAMES
    }
}

/// One waiting player: their locked bring and the snapshot pairing needs.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct QEntry {
    pub player: Pubkey,
    pub session: Pubkey,
    pub rating: u16,
    pub since_slot: u64,
    pub recent: [u64; RECENT],
    pub bring: [Brought; BRING_MAX],
    pub bring_len: u8,
}

/// A join reads three full queues on the 32 KB heap
/// (`a_join_that_reads_three_full_queues_fits_the_heap_and_compute_budget`).
pub const QUEUE_SLOTS: usize = 10;

/// ["queue", season u16 LE, bucket u8], bucket = min((rating - 800) / 100, 5), 0 below 800. Vecs keep the entries on the
/// heap: as an array they would overflow the 4 KB SBF stack frame on deserialize.
#[account]
#[derive(InitSpace)]
pub struct Queue {
    pub season: u16,
    pub bucket: u8,
    #[max_len(QUEUE_SLOTS)]
    pub entries: Vec<QEntry>,
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, Default, InitSpace)]
pub struct Row {
    pub player: Pubkey,
    /// The rating after the player's last rated game. Decay since then is `rating::decay(rating, t -
    /// last_played_ts)`, so standings at any cutoff follow from the row alone.
    pub rating: u16,
    pub last_played_ts: i64,
}

pub const LEADERBOARD_ROWS: usize = 100;

/// ["leaderboard", season u16 LE]. Top `LEADERBOARD_ROWS` by rating, highest first, written only by
/// `rate_match`. Decay is not written here: `pay_season_rewards` applies it at the season's `end_ts`.
#[account]
#[derive(InitSpace)]
pub struct Leaderboard {
    pub season: u16,
    #[max_len(LEADERBOARD_ROWS)]
    pub rows: Vec<Row>,
    pub bump: u8,
}

/// A claimed name. The same record lives at two PDAs: `["username", lowercase name]` makes the name
/// unique and resolves it to its wallet; `["name_of", wallet]` caps a wallet at one name and lets the
/// app show a player's name with one fetch. Only `claim_username` and `release_username` touch either.
#[account]
#[derive(InitSpace)]
pub struct Username {
    pub owner: Pubkey,
    /// As the owner typed it; the PDA seed is its lowercase form.
    #[max_len(16)]
    pub name: String,
    pub claimed_at: i64,
    pub bump: u8,
}
