use anchor_lang::prelude::*;
use anchor_spl::token::{self, Burn, Mint, Token, TokenAccount};

use crate::errors::MonomonsError;
use crate::gacha;
use crate::randomness::Randomness;
use crate::state::{Banner, Character, Pull};

#[derive(Accounts)]
pub struct PullCtx<'info> {
    #[account(mut)]
    pub player: Signer<'info>,
    #[account(mut, seeds = [b"banner", banner.banner_id.to_le_bytes().as_ref()], bump = banner.bump)]
    pub banner: Box<Account<'info, Banner>>,
    /// One randomness request gives exactly one pull: the pull PDA is seeded by it.
    #[account(
        init,
        payer = player,
        space = 8 + Pull::INIT_SPACE,
        seeds = [b"pull", randomness_account.key().as_ref()],
        bump
    )]
    pub pull: Box<Account<'info, Pull>>,
    /// CHECK: parsed by `Randomness::load`, which checks the Switchboard owner and layout.
    pub randomness_account: UncheckedAccount<'info>,
    #[account(mut, seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, token::mint = mono_mint, token::authority = player)]
    pub player_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn pull(mut ctx: Context<PullCtx>) -> Result<()> {
    let a = &mut ctx.accounts;
    Randomness::load(&a.randomness_account)?.require_fresh(Clock::get()?.slot)?;

    let banner = &mut a.banner;
    let reserved = banner
        .minted()
        .checked_add(banner.pending)
        .ok_or(ProgramError::ArithmeticOverflow)?;
    require!(reserved < banner.total_supply, MonomonsError::SoldOut);
    require!(a.player_mono.amount >= banner.price, MonomonsError::NotEnoughMono);

    let accounts = Burn {
        mint: a.mono_mint.to_account_info(),
        from: a.player_mono.to_account_info(),
        authority: a.player.to_account_info(),
    };
    token::burn(CpiContext::new(a.token_program.key(), accounts), banner.price)?;

    banner.pending = banner.pending.checked_add(1).ok_or(ProgramError::ArithmeticOverflow)?;
    a.pull.set_inner(Pull {
        player: a.player.key(),
        banner: banner.key(),
        randomness: a.randomness_account.key(),
        revealed: false,
        bump: ctx.bumps.pull,
    });
    Ok(())
}

/// Anyone may reveal; the character always goes to `pull.player`.
#[derive(Accounts)]
pub struct Reveal<'info> {
    #[account(mut)]
    pub revealer: Signer<'info>,
    /// CHECK: only compared with `pull.player`.
    #[account(address = pull.player @ MonomonsError::WrongPuller)]
    pub puller: UncheckedAccount<'info>,
    #[account(mut, address = pull.banner)]
    pub banner: Box<Account<'info, Banner>>,
    /// Seeded by the randomness account, so the randomness passed here is the one stored at pull time.
    #[account(mut, seeds = [b"pull", randomness_account.key().as_ref()], bump = pull.bump)]
    pub pull: Box<Account<'info, Pull>>,
    /// CHECK: parsed by `Randomness::load`.
    pub randomness_account: UncheckedAccount<'info>,
    /// `init_if_needed` so a second reveal reaches the handler and fails with `AlreadyRevealed`.
    #[account(
        init_if_needed,
        payer = revealer,
        space = 8 + Character::INIT_SPACE,
        seeds = [b"character", pull.key().as_ref()],
        bump
    )]
    pub character: Box<Account<'info, Character>>,
    pub system_program: Program<'info, System>,
}

pub fn reveal(mut ctx: Context<Reveal>) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(!a.pull.revealed, MonomonsError::AlreadyRevealed);
    let value = Randomness::load(&a.randomness_account)?.value(Clock::get()?.slot)?;

    let banner = &mut a.banner;
    let tier = gacha::award(&banner.tiers, gacha::roll_bps(&value)).ok_or(MonomonsError::SoldOut)?;
    banner.pending = banner.pending.checked_sub(1).ok_or(ProgramError::ArithmeticOverflow)?;
    banner.tiers[tier].minted = banner.tiers[tier]
        .minted
        .checked_add(1)
        .ok_or(ProgramError::ArithmeticOverflow)?;

    a.pull.revealed = true;
    a.character.set_inner(Character {
        owner: a.pull.player,
        banner: banner.key(),
        tier: tier as u8,
        listed: false,
        stats: gacha::roll_stats(tier, &value),
        in_battle: false,
        bump: ctx.bumps.character,
    });
    Ok(())
}
