//! The one randomness source: the SlotHashes sysvar. A request commits to the hash of a future slot,
//! and its value is `sha256(that hash || request key)`.
use anchor_lang::prelude::*;

use crate::errors::MonomonsError;

pub const SLOT_HASHES: Pubkey = pubkey!("SysvarS1otHashes111111111111111111111111111");
/// A SlotHashes commit targets the slot this many slots after the commit.
pub const TARGET_DELAY: u64 = 2;

pub enum SlotHash {
    Found([u8; 32]),
    /// The sysvar holds a newer and an older slot but not this one: no block was produced for it, so
    /// its hash will never exist.
    Skipped,
    /// Every entry is older than the slot. In the first block after a skipped slot the newest entry is
    /// the skipped slot's parent, so this is not proof of anything yet.
    NotYet,
    /// Every entry is newer than the slot: it has left the sysvar (which keeps 512 slots).
    AgedOut,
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
    // `lo` is the first entry older than `slot`.
    Ok(if lo == 0 {
        SlotHash::NotYet
    } else if lo < len {
        SlotHash::Skipped
    } else {
        SlotHash::AgedOut
    })
}

/// `sha256(hash of target_slot || key)`, usable once `target_slot` has passed and until its hash
/// leaves the sysvar.
pub fn slot_hashes_value(sysvar: &AccountInfo, target_slot: u64, clock_slot: u64, key: &Pubkey) -> Result<[u8; 32]> {
    require_keys_eq!(*sysvar.key, SLOT_HASHES, MonomonsError::WrongRandomness);
    require!(clock_slot > target_slot, MonomonsError::RandomnessNotReady);
    match slot_hash(sysvar, target_slot)? {
        SlotHash::Found(hash) => Ok(solana_sha256_hasher::hashv(&[&hash, key.as_ref()]).to_bytes()),
        SlotHash::Skipped => err!(MonomonsError::TargetSkipped),
        SlotHash::NotYet => err!(MonomonsError::RandomnessNotReady),
        SlotHash::AgedOut => err!(MonomonsError::RandomnessExpired),
    }
}

/// The target slot for a request committed now.
pub fn target() -> Result<u64> {
    Ok(Clock::get()?.slot.checked_add(TARGET_DELAY).ok_or(ProgramError::ArithmeticOverflow)?)
}

/// The value of the request `key` that committed to `target`.
pub fn value(sysvar: &AccountInfo, target: u64, key: &Pubkey) -> Result<[u8; 32]> {
    slot_hashes_value(sysvar, target, Clock::get()?.slot, key)
}
