//! Read-only view of a Switchboard On-Demand randomness account, and the SlotHashes source.
//!
//! The `switchboard-on-demand` crate does not build for SBF with anchor-lang 1.2 (its `getrandom`
//! dependency has no SBF backend), so this mirrors its `RandomnessAccountData` layout, discriminator
//! and slot checks. Pull and reveal only read the account; there is no CPI into Switchboard.
use anchor_lang::prelude::*;

use crate::errors::MonomonsError;
use crate::state::RandomnessSource;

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

pub const SLOT_HASHES: Pubkey = pubkey!("SysvarS1otHashes111111111111111111111111111");
/// A SlotHashes commit targets the slot this many slots after the commit.
pub const TARGET_DELAY: u64 = 2;

pub enum SlotHash {
    Found([u8; 32]),
    /// The sysvar holds a newer and an older slot but not this one: no block was produced for it, so
    /// its hash will never exist.
    Skipped,
    /// Not provably skipped: the slot has aged out of the sysvar (it keeps 512 slots) or is not covered.
    Missing,
}

/// Looks `slot` up in the SlotHashes sysvar. Entries are `(slot, hash)` sorted newest first.
pub fn slot_hash(sysvar: &AccountInfo, slot: u64) -> Result<SlotHash> {
    require_keys_eq!(*sysvar.key, SLOT_HASHES, MonomonsError::WrongRandomness);
    let data = sysvar.try_borrow_data()?;
    let len = u64::from_le_bytes(data[..8].try_into().unwrap()) as usize;
    let entry = |i: usize| &data[8 + i * 40..8 + (i + 1) * 40];
    let (mut lo, mut hi) = (0, len);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let at = u64::from_le_bytes(entry(mid)[..8].try_into().unwrap());
        if at == slot {
            return Ok(SlotHash::Found(entry(mid)[8..].try_into().unwrap()));
        }
        if at > slot {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    // `lo` is the first entry older than `slot`: skipped only if a newer entry sits before it and an older one at it.
    Ok(if lo > 0 && lo < len { SlotHash::Skipped } else { SlotHash::Missing })
}

/// `sha256(hash of target_slot || key)`, usable once `target_slot` has passed and until its hash
/// leaves the sysvar.
pub fn slot_hashes_value(sysvar: &AccountInfo, target_slot: u64, clock_slot: u64, key: &Pubkey) -> Result<[u8; 32]> {
    require!(clock_slot > target_slot, MonomonsError::RandomnessNotReady);
    match slot_hash(sysvar, target_slot)? {
        SlotHash::Found(hash) => Ok(solana_sha256_hasher::hashv(&[&hash, key.as_ref()]).to_bytes()),
        SlotHash::Skipped => err!(MonomonsError::TargetSkipped),
        SlotHash::Missing => err!(MonomonsError::RandomnessExpired),
    }
}

/// The one randomness boundary. `pull` and `commit_pve_turn` call `commit`, which returns the
/// SlotHashes target slot (`None` for Switchboard) to store on the request; `reveal` and
/// `resolve_pve_turn` call `value` with it. `key` makes each SlotHashes request's value distinct.
pub fn commit(source: RandomnessSource, info: &AccountInfo) -> Result<Option<u64>> {
    let slot = Clock::get()?.slot;
    match source {
        RandomnessSource::Switchboard => {
            Randomness::load(info)?.require_fresh(slot)?;
            Ok(None)
        }
        RandomnessSource::SlotHashes => Ok(Some(slot.checked_add(TARGET_DELAY).ok_or(ProgramError::ArithmeticOverflow)?)),
    }
}

pub fn value(info: &AccountInfo, slot_hashes: Option<&AccountInfo>, target: Option<u64>, key: &Pubkey) -> Result<[u8; 32]> {
    let slot = Clock::get()?.slot;
    match target {
        None => Randomness::load(info)?.value(slot),
        Some(t) => slot_hashes_value(slot_hashes.ok_or(MonomonsError::WrongRandomness)?, t, slot, key),
    }
}
