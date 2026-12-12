use anchor_lang::prelude::*;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token::{self, Mint, MintTo, Token, TokenAccount, Transfer};

use crate::constants::{MISSIONS_GRANT, MONO_UNIT};
use crate::errors::MonomonsError;
use crate::state::{Character, Config, Player};

/// `init_if_needed` so a second call reaches the handler and fails with `AlreadyRegistered`.
#[derive(Accounts)]
pub struct Register<'info> {
    #[account(mut)]
    pub player: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(
        init_if_needed,
        payer = player,
        space = 8 + Player::INIT_SPACE,
        seeds = [b"player", player.key().as_ref()],
        bump
    )]
    pub player_record: Box<Account<'info, Player>>,
    #[account(mut, seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(
        init_if_needed,
        payer = player,
        associated_token::mint = mono_mint,
        associated_token::authority = player
    )]
    pub player_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

/// The three loaner PDAs `["loaner", player, i]` are passed as remaining accounts when
/// `config.loaners` is set. They are created here and cost the player only rent.
pub fn register<'info>(mut ctx: Context<'info, Register<'info>>) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(
        a.player_record.wallet == Pubkey::default(),
        MonomonsError::AlreadyRegistered
    );
    a.player_record.set_inner(Player {
        wallet: a.player.key(),
        bump: ctx.bumps.player_record,
        stardust: 0,
        pve_period: 0,
        pve_won: 0,
        missions_period: None,
        shards: 0,
    });
    mint_mono(&a.token_program, &a.config, &a.mono_mint, &a.player_mono, a.config.starter_grant)?;

    if let Some(ids) = a.config.loaners {
        require!(ctx.remaining_accounts.len() == 3, MonomonsError::WrongCharacterAccount);
        let player = a.player.key();
        for (i, hero_id) in ids.into_iter().enumerate() {
            let index = [i as u8];
            let (pda, bump) = Pubkey::find_program_address(&[b"loaner", player.as_ref(), &index], &crate::ID);
            let info = &ctx.remaining_accounts[i];
            require!(info.key == &pda, MonomonsError::WrongCharacterAccount);
            let character = Character {
                owner: player,
                banner: Pubkey::default(),
                hero_id,
                serial: 0,
                listed: false,
                in_battle: false,
                constellation: 0,
                loaner: true,
                bump,
                soulbound: false,
            };
            super::pull::init_character(
                info,
                &a.player.to_account_info(),
                &a.system_program.to_account_info(),
                &[b"loaner", player.as_ref(), &index, &[bump]],
                &character,
            )?;
        }
    }
    Ok(())
}

#[derive(Accounts)]
pub struct BuyMono<'info> {
    pub player: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, token::mint = config.usdc_mint, token::authority = player)]
    pub player_usdc: Box<Account<'info, TokenAccount>>,
    #[account(mut, address = config.treasury @ MonomonsError::WrongTreasury)]
    pub treasury: Box<Account<'info, TokenAccount>>,
    #[account(mut, seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, token::mint = mono_mint, token::authority = player)]
    pub player_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
}

/// `amount` is in MONO base units; the USDC cost rounds down.
pub fn buy_mono(ctx: Context<BuyMono>, amount: u64) -> Result<()> {
    let a = &ctx.accounts;
    let cost = (amount as u128)
        .checked_mul(a.config.mono_price as u128)
        .ok_or(ProgramError::ArithmeticOverflow)?
        / MONO_UNIT as u128;
    let cost = u64::try_from(cost).map_err(|_| ProgramError::ArithmeticOverflow)?;
    require!(cost > 0, MonomonsError::ZeroCost);
    require!(a.player_usdc.amount >= cost, MonomonsError::NotEnoughUsdc);
    let accounts = Transfer {
        from: a.player_usdc.to_account_info(),
        to: a.treasury.to_account_info(),
        authority: a.player.to_account_info(),
    };
    token::transfer(CpiContext::new(a.token_program.key(), accounts), cost)?;
    mint_mono(&a.token_program, &a.config, &a.mono_mint, &a.player_mono, amount)
}

fn mint_mono<'info>(
    token_program: &Program<'info, Token>,
    config: &Account<'info, Config>,
    mono_mint: &Account<'info, Mint>,
    to: &Account<'info, TokenAccount>,
    amount: u64,
) -> Result<()> {
    let accounts = MintTo {
        mint: mono_mint.to_account_info(),
        to: to.to_account_info(),
        authority: config.to_account_info(),
    };
    token::mint_to(
        CpiContext::new_with_signer(token_program.key(), accounts, &[&[b"config", &[config.bump]]]),
        amount,
    )
}

#[derive(Accounts)]
pub struct ClaimMissions<'info> {
    pub player: Signer<'info>,
    #[account(mut, seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"player", player.key().as_ref()], bump = player_record.bump)]
    pub player_record: Box<Account<'info, Player>>,
}

/// Grants `MISSIONS_GRANT` Stardust once per 30-day period.
pub fn claim_missions(ctx: Context<ClaimMissions>) -> Result<()> {
    let a = ctx.accounts;
    let period = super::period(Clock::get()?.unix_timestamp)?;
    require!(a.player_record.missions_period != Some(period), MonomonsError::MissionsClaimed);
    a.player_record.missions_period = Some(period);
    a.player_record.stardust = a.player_record.stardust.checked_add(MISSIONS_GRANT).ok_or(ProgramError::ArithmeticOverflow)?;
    a.config.stardust_granted = a.config.stardust_granted.checked_add(MISSIONS_GRANT).ok_or(ProgramError::ArithmeticOverflow)?;
    Ok(())
}
