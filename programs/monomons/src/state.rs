use anchor_lang::prelude::*;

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
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub struct Tier {
    pub odds_bps: u16,
    pub supply: u32,
    pub minted: u32,
}

/// One tier of `create_banner`'s input. Same bytes as the spec's `(u16, u32)` tuple, but named so
/// the IDL can describe it.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct TierConfig {
    pub odds_bps: u16,
    pub supply: u32,
}

#[account]
#[derive(InitSpace)]
pub struct Banner {
    pub banner_id: u64,
    /// MONO base units per pull.
    pub price: u64,
    /// Common, Rare, Epic, Legendary.
    pub tiers: [Tier; 4],
    pub total_supply: u32,
    /// Pulled but not yet revealed.
    pub pending: u32,
    pub bump: u8,
}

impl Banner {
    pub fn minted(&self) -> u32 {
        self.tiers.iter().map(|t| t.minted).sum()
    }
}

#[account]
#[derive(InitSpace)]
pub struct Player {
    pub wallet: Pubkey,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Pull {
    pub player: Pubkey,
    pub banner: Pubkey,
    pub randomness: Pubkey,
    pub revealed: bool,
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
pub struct Character {
    pub owner: Pubkey,
    pub banner: Pubkey,
    pub tier: u8,
    pub listed: bool,
    /// Rolled at reveal and never changed.
    pub stats: Stats,
    /// Locked in a battle: cannot be listed.
    pub in_battle: bool,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Listing {
    pub seller: Pubkey,
    /// USDC base units.
    pub price: u64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Enemy {
    pub enemy_id: u64,
    pub stats: Stats,
    /// Reward on a win, as bps of the wager.
    pub reward_bps: u16,
    pub min_wager: u64,
    pub max_wager: u64,
    /// Highest character tier (0 Common .. 3 Legendary) allowed to fight this enemy, so strong
    /// tiers cannot farm a weak enemy's reward.
    pub max_tier: u8,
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
    pub hp: [u16; 2],
    pub special_used: [bool; 2],
    pub guarding: [bool; 2],
    /// PvP: the side whose turn it is. PvE: the side that acts first in every round.
    pub to_move: u8,
    pub turn: u16,
    pub deadline_slot: u64,
    pub pending_move: u8,
    pub pending_randomness: Pubkey,
    pub winner: u8,
    pub bump: u8,
}
