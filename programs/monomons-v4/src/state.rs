use anchor_lang::prelude::*;

use crate::types::*;

#[account]
#[derive(InitSpace)]
pub struct Config {
    pub admin: Pubkey,
    /// The admin's USDC token account. Every fee lands here.
    pub treasury: Pubkey,
    pub usdc_mint: Pubkey,
    /// USDC base units per 1 MONO (10^6 MONO base units).
    pub mono_price: u64,
    /// MONO base units.
    pub starter_grant: u64,
    pub resale_fee_bps: u16,
    pub battle_fee_bps: u16,
    pub turn_timeout_slots: u64,
    /// The three 3★ heroes `register` grants as loaners. `None` until the admin calls `set_loaners`.
    pub loaners: Option<[u16; 3]>,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Player {
    pub wallet: Pubkey,
    pub bump: u8,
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
    /// USDC base units.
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
}

/// What `create_hero` accepts. `hero_id` is the instruction arg.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeroInput {
    pub rarity: Rarity,
    pub stats: Stats,
    pub kit: Kit,
    pub constellations: [Bonus; 6],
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

/// ["pull", randomness_account]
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
}

/// ["enemy", enemy_id]. An enemy is a HeroDef that is on no banner, plus economics.
#[account]
#[derive(InitSpace)]
pub struct Enemy {
    pub enemy_id: u64,
    pub hero_id: u16,
    /// Reward on a win, as bps of the wager.
    pub reward_bps: u16,
    pub min_wager: u64,
    pub max_wager: u64,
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
    /// MONO base units, per side.
    pub wager: u64,
    /// Combat state; `duel.to_move` is the side to act (PvE: the side that acts first each round).
    pub duel: Duel,
    pub deadline_slot: u64,
    pub pending_move: Move,
    pub pending_randomness: Pubkey,
    pub winner: u8,
    pub bump: u8,
}
