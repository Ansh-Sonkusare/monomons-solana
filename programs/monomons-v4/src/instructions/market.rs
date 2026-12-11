use anchor_lang::prelude::*;
use anchor_spl::associated_token::get_associated_token_address;
use anchor_spl::token::{self, Mint, Token, TokenAccount, Transfer};

use super::bps_of;
use crate::errors::MonomonsError;
use crate::state::{Character, Config, Listing};

#[derive(Accounts)]
pub struct List<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(mut, constraint = character.owner == owner.key() @ MonomonsError::NotOwner)]
    pub character: Box<Account<'info, Character>>,
    /// `init_if_needed` so listing twice reaches the handler and fails with `AlreadyListed`.
    #[account(
        init_if_needed,
        payer = owner,
        space = 8 + Listing::INIT_SPACE,
        seeds = [b"listing", character.key().as_ref()],
        bump
    )]
    pub listing: Box<Account<'info, Listing>>,
    pub system_program: Program<'info, System>,
}

/// `price` is in MONO base units.
pub fn list(mut ctx: Context<List>, price: u64) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(!a.character.loaner, MonomonsError::LoanerLocked);
    require!(!a.character.listed, MonomonsError::AlreadyListed);
    require!(!a.character.in_battle, MonomonsError::AlreadyInBattle);
    require!(price > 0, MonomonsError::ZeroPrice);
    a.character.listed = true;
    a.listing.set_inner(Listing {
        seller: a.owner.key(),
        price,
        bump: ctx.bumps.listing,
    });
    Ok(())
}

#[derive(Accounts)]
pub struct Cancel<'info> {
    #[account(mut)]
    pub seller: Signer<'info>,
    #[account(mut)]
    pub character: Box<Account<'info, Character>>,
    #[account(
        mut,
        close = seller,
        seeds = [b"listing", character.key().as_ref()],
        bump = listing.bump,
        constraint = listing.seller == seller.key() @ MonomonsError::NotSeller
    )]
    pub listing: Box<Account<'info, Listing>>,
}

pub fn cancel(ctx: Context<Cancel>) -> Result<()> {
    ctx.accounts.character.listed = false;
    Ok(())
}

#[derive(Accounts)]
pub struct Buy<'info> {
    pub buyer: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut)]
    pub character: Box<Account<'info, Character>>,
    /// CHECK: read as a `Listing` in the handler after the `NotListed` check, so an unlisted
    /// character fails with `NotListed` rather than a missing-account error.
    #[account(mut, seeds = [b"listing", character.key().as_ref()], bump)]
    pub listing: UncheckedAccount<'info>,
    /// CHECK: must equal `listing.seller`; receives the listing's rent.
    #[account(mut)]
    pub seller: UncheckedAccount<'info>,
    #[account(seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, token::mint = mono_mint, token::authority = buyer)]
    pub buyer_mono: Box<Account<'info, TokenAccount>>,
    /// `dup`: when buyer and seller are the same wallet this is `buyer_mono`, and the handler refuses with `BuyingOwnListing`.
    #[account(mut, dup, token::mint = mono_mint, token::authority = seller)]
    pub seller_mono: Box<Account<'info, TokenAccount>>,
    /// The admin's MONO ATA. `dup`: the admin may be the buyer or the seller.
    #[account(
        mut,
        dup,
        address = get_associated_token_address(&config.admin, &mono_mint.key()) @ MonomonsError::WrongTreasury
    )]
    pub treasury_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
}

pub fn buy(mut ctx: Context<Buy>, expected_price: u64) -> Result<()> {
    let a = &mut ctx.accounts;
    require!(a.character.listed, MonomonsError::NotListed);
    let listing = Listing::try_deserialize(&mut &a.listing.try_borrow_data()?[..])?;
    require_keys_eq!(listing.seller, a.seller.key(), MonomonsError::NotSeller);
    require_keys_neq!(a.buyer.key(), listing.seller, MonomonsError::BuyingOwnListing);
    require!(listing.price == expected_price, MonomonsError::PriceChanged);
    require!(a.buyer_mono.amount >= listing.price, MonomonsError::NotEnoughMono);

    let fee = bps_of(listing.price, a.config.resale_fee_bps)?;
    let to_seller = listing.price.checked_sub(fee).ok_or(ProgramError::ArithmeticOverflow)?;
    for (to, amount) in [(a.seller_mono.to_account_info(), to_seller), (a.treasury_mono.to_account_info(), fee)] {
        if amount == 0 {
            continue;
        }
        let accounts = Transfer {
            from: a.buyer_mono.to_account_info(),
            to,
            authority: a.buyer.to_account_info(),
        };
        token::transfer(CpiContext::new(a.token_program.key(), accounts), amount)?;
    }

    a.character.owner = a.buyer.key();
    a.character.listed = false;
    close_account(&a.listing, &a.seller)
}

/// Closes a program-owned account, sending its rent to `to`.
fn close_account(account: &AccountInfo, to: &AccountInfo) -> Result<()> {
    let rent = account.lamports();
    **to.try_borrow_mut_lamports()? = to.lamports().checked_add(rent).ok_or(ProgramError::ArithmeticOverflow)?;
    **account.try_borrow_mut_lamports()? = 0;
    account.assign(&anchor_lang::system_program::ID);
    account.resize(0)?;
    Ok(())
}
