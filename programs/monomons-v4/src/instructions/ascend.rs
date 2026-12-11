use anchor_lang::prelude::*;

use crate::errors::MonomonsError;
use crate::state::{Banner, Character};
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

    let hero_id = a.dup.hero_id;
    let slot = a
        .banner
        .slots_mut()
        .iter_mut()
        .find(|s| s.hero_id == hero_id)
        .ok_or(MonomonsError::WrongBanner)?;
    slot.burned = slot.burned.checked_add(1).ok_or(ProgramError::ArithmeticOverflow)?;
    require!(slot.burned <= slot.minted, MonomonsError::WrongBanner);
    a.main.constellation += 1;
    Ok(())
}
