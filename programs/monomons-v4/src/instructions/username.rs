use anchor_lang::prelude::*;

use crate::errors::MonomonsError;
use crate::state::{Player, Username};

const RESERVED: [&str; 10] =
    ["admin", "monomons", "mod", "moderator", "support", "system", "official", "staff", "team", "root"];

/// The seed form of a name: lowercase, after the naming rules pass.
pub fn normalize(name: &str) -> Result<String> {
    let b = name.as_bytes();
    let ok = (3..=16).contains(&b.len())
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && b[0] != b'_'
        && b[b.len() - 1] != b'_';
    require!(ok, MonomonsError::BadName);
    let key = name.to_ascii_lowercase();
    require!(!RESERVED.contains(&key.as_str()), MonomonsError::NameReserved);
    Ok(key)
}

/// `init_if_needed` on both records so a taken name or a named wallet reaches the handler and fails
/// with `NameTaken` or `AlreadyNamed` instead of a system "already in use" error.
#[derive(Accounts)]
#[instruction(name: String)]
pub struct ClaimUsername<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [b"player", owner.key().as_ref()], bump = player_record.bump)]
    pub player_record: Box<Account<'info, Player>>,
    #[account(
        init_if_needed,
        payer = owner,
        space = 8 + Username::INIT_SPACE,
        seeds = [b"username", normalize(&name)?.as_bytes()],
        bump
    )]
    pub username: Box<Account<'info, Username>>,
    #[account(
        init_if_needed,
        payer = owner,
        space = 8 + Username::INIT_SPACE,
        seeds = [b"name_of", owner.key().as_ref()],
        bump
    )]
    pub name_of: Box<Account<'info, Username>>,
    pub system_program: Program<'info, System>,
}

pub fn claim_username(mut ctx: Context<ClaimUsername>, name: String) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(a.name_of.owner == Pubkey::default(), MonomonsError::AlreadyNamed);
    require!(a.username.owner == Pubkey::default(), MonomonsError::NameTaken);
    let (owner, claimed_at) = (a.owner.key(), Clock::get()?.unix_timestamp);
    a.username.set_inner(Username { owner, name: name.clone(), claimed_at, bump: ctx.bumps.username });
    a.name_of.set_inner(Username { owner, name, claimed_at, bump: ctx.bumps.name_of });
    Ok(())
}

/// Closes both records and returns their rent; the name is free for anyone at once.
#[derive(Accounts)]
pub struct ReleaseUsername<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(mut, close = owner, seeds = [b"name_of", owner.key().as_ref()], bump = name_of.bump)]
    pub name_of: Box<Account<'info, Username>>,
    #[account(
        mut,
        close = owner,
        seeds = [b"username", name_of.name.to_ascii_lowercase().as_bytes()],
        bump = username.bump
    )]
    pub username: Box<Account<'info, Username>>,
}

pub fn release_username(_ctx: Context<ReleaseUsername>) -> Result<()> {
    Ok(())
}
