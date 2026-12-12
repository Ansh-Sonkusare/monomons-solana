use anchor_lang::prelude::*;

use crate::errors::MonomonsError;
use crate::state::{Banner, Character, Config, Player};
use crate::types::MAX_CONSTELLATION;

/// `dup` may be the same account as `main`, so the handler can refuse it as `SameCharacter`.
/// `banner` is the duplicate's banner; its slot counts the burn.
#[derive(Accounts)]
pub struct Ascend<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(mut, constraint = main.owner == owner.key() @ MonomonsError::NotOwner)]
    pub main: Box<Account<'info, Character>>,
    #[account(
        mut,
        dup,
        close = owner,
        constraint = dup.owner == owner.key() @ MonomonsError::NotOwner
    )]
    pub dup: Box<Account<'info, Character>>,
    #[account(mut)]
    pub banner: Box<Account<'info, Banner>>,
}

/// Burns `dup` into `main`: +1 constellation, `dup`'s rent back to the owner, and the hero slot's
/// `burned` counter up by one. `minted` is untouched, so minted <= supply still holds.
pub fn ascend(ctx: Context<Ascend>) -> Result<()> {
    let a = ctx.accounts;
    require_keys_neq!(a.main.key(), a.dup.key(), MonomonsError::SameCharacter);
    require!(!a.main.loaner && !a.dup.loaner, MonomonsError::LoanerLocked);
    require!(a.main.hero_id == a.dup.hero_id, MonomonsError::NotSameHero);
    require!(!a.main.listed && !a.dup.listed, MonomonsError::CharacterListed);
    require!(!a.main.in_battle && !a.dup.in_battle, MonomonsError::AlreadyInBattle);
    require!(a.main.constellation < MAX_CONSTELLATION, MonomonsError::MaxConstellation);
    require_keys_eq!(a.banner.key(), a.dup.banner, MonomonsError::WrongBanner);

    count_burn(&mut a.banner, a.dup.hero_id)?;
    a.main.constellation += 1;
    Ok(())
}

/// Counts one destroyed copy of `hero_id` on its banner slot and returns the slot's rarity byte.
fn count_burn(banner: &mut Banner, hero_id: u16) -> Result<u8> {
    let slot = banner.slots_mut().iter_mut().find(|s| s.hero_id == hero_id).ok_or(MonomonsError::WrongBanner)?;
    slot.burned = slot.burned.checked_add(1).ok_or(ProgramError::ArithmeticOverflow)?;
    require!(slot.burned <= slot.minted, MonomonsError::WrongBanner);
    Ok(slot.rarity)
}

/// `dup` may be the same account as `keep`, so the handler can refuse it as `SameCharacter`.
#[derive(Accounts)]
pub struct Fuse<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"player", owner.key().as_ref()], bump = player_record.bump)]
    pub player_record: Box<Account<'info, Player>>,
    /// Another copy of the same hero, proving `dup` is a duplicate. Not modified.
    #[account(constraint = keep.owner == owner.key() @ MonomonsError::NotOwner)]
    pub keep: Box<Account<'info, Character>>,
    #[account(mut, dup, close = owner, constraint = dup.owner == owner.key() @ MonomonsError::NotOwner)]
    pub dup: Box<Account<'info, Character>>,
    #[account(mut, address = dup.banner @ MonomonsError::WrongBanner)]
    pub banner: Box<Account<'info, Banner>>,
}

/// Burns `dup` for `config.fuse_reward[rarity]` shards: its rent goes back to the owner and its slot's
/// `burned` counts it, as in `ascend`.
pub fn fuse(ctx: Context<Fuse>) -> Result<()> {
    let a = ctx.accounts;
    require_keys_neq!(a.keep.key(), a.dup.key(), MonomonsError::SameCharacter);
    require!(a.keep.hero_id == a.dup.hero_id, MonomonsError::NotSameHero);
    require!(!a.dup.loaner, MonomonsError::LoanerLocked);
    require!(!a.dup.listed, MonomonsError::CharacterListed);
    require!(!a.dup.in_battle, MonomonsError::AlreadyInBattle);
    let rarity = count_burn(&mut a.banner, a.dup.hero_id)?;
    let reward = u64::from(a.config.fuse_reward[rarity as usize]);
    a.player_record.shards = a.player_record.shards.checked_add(reward).ok_or(ProgramError::ArithmeticOverflow)?;
    Ok(())
}
