//! Read-only view of a Switchboard On-Demand randomness account.
//!
//! The `switchboard-on-demand` crate does not build for SBF with anchor-lang 1.2 (its `getrandom`
//! dependency has no SBF backend), so this mirrors its `RandomnessAccountData` layout, discriminator
//! and slot checks. Pull and reveal only read the account; there is no CPI into Switchboard.
use anchor_lang::prelude::*;

use crate::errors::MonomonsError;

pub const SWITCHBOARD_MAINNET: Pubkey = pubkey!("SBondMDrcV3K4kxZR1HNVT7osZxAHVHgYXL5Ze1oMUv");
pub const SWITCHBOARD_DEVNET: Pubkey = pubkey!("Aio4gaXjXzJNVLtzwtNVmSqGKpANtXhybbkhtAC94ji2");
pub const DISCRIMINATOR: [u8; 8] = [10, 66, 229, 135, 220, 239, 217, 114];

const SEED_SLOT: usize = 8 + 32 + 32 + 32;
const REVEAL_SLOT: usize = SEED_SLOT + 8 + 32;
const VALUE: usize = REVEAL_SLOT + 8;
/// Discriminator plus `RandomnessAccountData` (`authority`, `queue`, `seed_slothash`, `seed_slot`,
/// `oracle`, `reveal_slot`, `value`, 224 reserved bytes).
pub const LEN: usize = VALUE + 32 + 96 + 128;

pub struct Randomness {
    pub seed_slot: u64,
    pub reveal_slot: u64,
    pub value: [u8; 32],
}

impl Randomness {
    pub fn load(info: &AccountInfo) -> Result<Self> {
        require!(
            *info.owner == SWITCHBOARD_MAINNET || *info.owner == SWITCHBOARD_DEVNET,
            ErrorCode::AccountOwnedByWrongProgram
        );
        let data = info.try_borrow_data()?;
        require!(
            data.len() >= LEN && data[..8] == DISCRIMINATOR,
            ErrorCode::AccountDiscriminatorMismatch
        );
        let u64_at = |at: usize| u64::from_le_bytes(data[at..at + 8].try_into().unwrap());
        Ok(Self {
            seed_slot: u64_at(SEED_SLOT),
            reveal_slot: u64_at(REVEAL_SLOT),
            value: data[VALUE..VALUE + 32].try_into().unwrap(),
        })
    }

    /// Switchboard's commit pattern: the request was seeded in the previous slot, so nobody can know the value yet.
    pub fn require_fresh(&self, clock_slot: u64) -> Result<()> {
        require!(
            self.seed_slot == clock_slot.saturating_sub(1),
            MonomonsError::RandomnessAlreadyRevealed
        );
        Ok(())
    }

    /// Switchboard's `get_value`: the value is only usable in the slot the oracle revealed it.
    pub fn value(&self, clock_slot: u64) -> Result<[u8; 32]> {
        require!(
            self.reveal_slot != 0 && self.reveal_slot == clock_slot,
            MonomonsError::RandomnessNotReady
        );
        Ok(self.value)
    }
}

/// The one randomness boundary. `pull` and `commit_pve_turn` call `commit`; `reveal` and
/// `resolve_pve_turn` call `value`. A different source (e.g. SlotHashes) replaces these two bodies only.
pub fn commit(info: &AccountInfo) -> Result<()> {
    Randomness::load(info)?.require_fresh(Clock::get()?.slot)
}

pub fn value(info: &AccountInfo) -> Result<[u8; 32]> {
    Randomness::load(info)?.value(Clock::get()?.slot)
}
