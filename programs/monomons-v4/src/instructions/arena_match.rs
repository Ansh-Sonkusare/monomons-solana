//! Direct 3v3 challenges with simultaneous commit-reveal turns. docs/DESIGN-v4-arena.md sections 1, 3 and 5.
use anchor_lang::prelude::*;
use anchor_spl::token::{Mint, Token, TokenAccount};

use super::setup::hero_at;
use super::{escrow_stake, Pot};
use crate::arena::{self, can_switch, new_field, replace, resolve_turn};
use crate::commit::{apply_ban, coin, commitment, fold_transcript, pick_valid, rules_hash};
use crate::constellation::{effective_kit, effective_stats};
use crate::errors::MonomonsError;
use crate::ranked::RANKED_NONCE;
use crate::state::{Brought, Character, Config, Match, Phase};
use crate::types::*;

#[event]
pub struct MatchSettled {
    pub arena_match: Pubkey,
    /// `None` is a draw.
    pub winner: Option<u8>,
    pub turns: u16,
    pub transcript: [u8; 32],
    pub snaps: [[Snap; TEAM]; 2],
}

const EMPTY_ABILITY: Ability = Ability { cooldown: 0, cost: 0, effects: [Effect::None; 3] };
pub(crate) const EMPTY_SNAP: Snap = Snap {
    hero_id: 0,
    element: Element::Fire,
    stats: Stats { hp: 0, atk: 0, def: 0, spd: 0 },
    kit: Kit { basic: EMPTY_ABILITY, skill: EMPTY_ABILITY, burst: EMPTY_ABILITY },
};

fn slot() -> Result<u64> {
    Ok(Clock::get()?.slot)
}

fn add(a: u64, b: u64) -> Result<u64> {
    Ok(a.checked_add(b).ok_or(ProgramError::ArithmeticOverflow)?)
}

/// Locks `rem` = 3 to 6 Characters owned by `owner` and returns them as a bring. Loaners may play.
pub(crate) fn lock_bring<'info>(rem: &'info [AccountInfo<'info>], owner: &Pubkey) -> Result<([Brought; BRING_MAX], u8)> {
    require!((BRING_MIN..=BRING_MAX).contains(&rem.len()), MonomonsError::BadBring);
    let mut bring = [Brought::default(); BRING_MAX];
    for (b, info) in bring.iter_mut().zip(rem) {
        let mut c: Account<Character> = Account::try_from(info)?;
        require_keys_eq!(c.owner, *owner, MonomonsError::NotOwner);
        require!(!c.listed, MonomonsError::CharacterListed);
        require!(!c.in_battle, MonomonsError::AlreadyInBattle);
        // Written now, so the same Character passed twice fails with AlreadyInBattle.
        c.in_battle = true;
        c.exit(&crate::ID)?;
        *b = Brought { character: c.key(), hero_id: c.hero_id, constellation: c.constellation };
    }
    Ok((bring, rem.len() as u8))
}

/// `rem` = the HeroDefs of side 0's bring then side 1's, in bring order: (hero_id, rarity, snap) per side.
fn bring_heroes<'info>(m: &Match, rem: &'info [AccountInfo<'info>]) -> Result<[Vec<(u16, Rarity, Snap)>; 2]> {
    let n = [m.bring_len[0] as usize, m.bring_len[1] as usize];
    require!(rem.len() == n[0] + n[1], MonomonsError::WrongHeroDef);
    let (r0, r1) = rem.split_at(n[0]);
    let load = |side: usize, infos: &'info [AccountInfo<'info>]| -> Result<Vec<(u16, Rarity, Snap)>> {
        m.bring[side][..n[side]]
            .iter()
            .zip(infos)
            .map(|(b, info)| {
                let h = hero_at(info, b.hero_id)?;
                let stats = effective_stats(&h.stats, &h.constellations, b.constellation);
                let kit = effective_kit(&h.kit, &h.constellations, b.constellation);
                Ok((h.hero_id, h.rarity, Snap { hero_id: h.hero_id, element: h.element, stats, kit }))
            })
            .collect()
    };
    Ok([load(0, r0)?, load(1, r1)?])
}

/// Unlocks `rem`, which must be exactly the Characters of `bring`, in order.
pub(crate) fn unlock<'info>(rem: &'info [AccountInfo<'info>], bring: &[Brought]) -> Result<()> {
    require!(rem.len() == bring.len(), MonomonsError::WrongBattleAccount);
    for (info, b) in rem.iter().zip(bring) {
        require_keys_eq!(info.key(), b.character, MonomonsError::WrongBattleAccount);
        let mut c: Account<Character> = Account::try_from(info)?;
        c.in_battle = false;
        c.exit(&crate::ID)?;
    }
    Ok(())
}

fn side_of(m: &Match, signer: &Pubkey) -> Result<usize> {
    (0..2)
        .find(|&i| m.players[i] == *signer || m.sessions[i] == *signer)
        .ok_or(error!(MonomonsError::NotInMatch))
}

/// A commit phase gives each side `FREE_SLOTS` plus its own bank.
fn commit_deadline(m: &Match, side: usize) -> Result<u64> {
    add(m.phase_start, add(FREE_SLOTS, u64::from(m.bank[side]))?)
}

fn reveal_deadline(m: &Match) -> Result<u64> {
    add(m.phase_start, REVEAL_SLOTS)
}

/// Checks the commit window and spends the bank past the free slots.
fn spend_clock(m: &mut Match, side: usize, now: u64) -> Result<()> {
    require!(now <= commit_deadline(m, side)?, MonomonsError::PhaseExpired);
    let used = now.saturating_sub(add(m.phase_start, FREE_SLOTS)?);
    m.bank[side] = m.bank[side]
        .checked_sub(u32::try_from(used).map_err(|_| ProgramError::ArithmeticOverflow)?)
        .ok_or(ProgramError::ArithmeticOverflow)?;
    Ok(())
}

fn next_round(m: &mut Match, phase: Phase, now: u64) -> Result<()> {
    m.round = m.round.checked_add(1).ok_or(ProgramError::ArithmeticOverflow)?;
    m.phase = phase;
    m.phase_start = now;
    m.committed = [false; 2];
    m.commits = [[0; 32]; 2];
    m.revealed = [None; 2];
    m.salts = [[0; 32]; 2];
    Ok(())
}

fn finish(m: &mut Match, key: Pubkey, winner: Option<u8>) -> Result<()> {
    m.phase = Phase::Finished;
    m.winner = winner;
    emit!(MatchSettled { arena_match: key, winner, turns: m.field.turn, transcript: m.transcript, snaps: m.snaps });
    Ok(())
}

fn fold(m: &mut Match) {
    m.transcript = fold_transcript(&m.transcript, m.round, &m.revealed, &m.salts);
}

// ---------- create, join, cancel, close ----------

#[derive(Accounts)]
#[instruction(nonce: u64)]
pub struct CreateMatch<'info> {
    #[account(mut)]
    pub creator: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(
        init,
        payer = creator,
        space = 8 + Match::INIT_SPACE,
        seeds = [b"match", creator.key().as_ref(), nonce.to_le_bytes().as_ref()],
        bump
    )]
    pub arena_match: Box<Account<'info, Match>>,
    #[account(
        init,
        payer = creator,
        seeds = [b"match_escrow", arena_match.key().as_ref()],
        bump,
        token::mint = mono_mint,
        token::authority = config
    )]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, token::mint = mono_mint, token::authority = creator)]
    pub creator_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

/// Remaining accounts: 3 to 6 Characters (mut) the creator owns. `stake` is 0 for a free friendly, or
/// a table stake the opponent matches on join.
pub fn create_match<'info>(
    ctx: Context<'info, CreateMatch<'info>>,
    nonce: u64,
    opponent: Pubkey,
    session: Pubkey,
    stake: u64,
) -> Result<()> {
    let a = &ctx.accounts;
    let creator = a.creator.key();
    require_keys_neq!(opponent, creator, MonomonsError::OwnChallenge);
    require!(nonce & RANKED_NONCE == 0, MonomonsError::RankedNonce);
    require!(stake == 0 || a.config.rake(stake).is_some(), MonomonsError::NotATableStake);
    escrow_stake(&a.token_program, a.creator.to_account_info(), &a.creator_mono, a.escrow.to_account_info(), stake)?;
    let (bring0, len0) = lock_bring(ctx.remaining_accounts, &creator)?;
    ctx.accounts.arena_match.set_inner(Match {
        phase: Phase::Open,
        players: [creator, opponent],
        sessions: [session, Pubkey::default()],
        bring: [bring0, [Brought::default(); BRING_MAX]],
        bring_len: [len0, 0],
        picks: [None; 2],
        snaps: [[EMPTY_SNAP; TEAM]; 2],
        field: Field::default(),
        round: 0,
        commits: [[0; 32]; 2],
        committed: [false; 2],
        revealed: [None; 2],
        salts: [[0; 32]; 2],
        phase_start: 0,
        bank: [BANK_SLOTS; 2],
        rules_hash: rules_hash(),
        transcript: [0; 32],
        winner: None,
        nonce,
        bump: ctx.bumps.arena_match,
        stake,
        ranked: false,
        season: 0,
        rated: false,
        payer: creator,
        rate_by: 0,
    });
    Ok(())
}

#[derive(Accounts)]
pub struct JoinMatch<'info> {
    pub joiner: Signer<'info>,
    #[account(
        mut,
        seeds = [b"match", arena_match.players[0].as_ref(), arena_match.nonce.to_le_bytes().as_ref()],
        bump = arena_match.bump
    )]
    pub arena_match: Box<Account<'info, Match>>,
    #[account(mut, seeds = [b"match_escrow", arena_match.key().as_ref()], bump)]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(mut, token::mint = escrow.mint, token::authority = joiner)]
    pub joiner_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
}

/// Remaining accounts: 3 to 6 Characters (mut) the opponent owns.
pub fn join_match<'info>(mut ctx: Context<'info, JoinMatch<'info>>, session: Pubkey) -> Result<()> {
    let a = &mut ctx.accounts;
    let m = &mut a.arena_match;
    let joiner = a.joiner.key();
    require!(m.phase == Phase::Open, MonomonsError::NotOpen);
    require_keys_eq!(m.players[1], joiner, MonomonsError::NotTarget);
    escrow_stake(&a.token_program, a.joiner.to_account_info(), &a.joiner_mono, a.escrow.to_account_info(), m.stake)?;
    let theirs = [m.players[0], m.sessions[0]];
    let clash = theirs.contains(&joiner) || (session != Pubkey::default() && theirs.contains(&session));
    require!(!clash, MonomonsError::BadSession);
    let (bring1, len1) = lock_bring(ctx.remaining_accounts, &joiner)?;
    m.bring[1] = bring1;
    m.bring_len[1] = len1;
    m.sessions[1] = session;
    m.phase = Phase::PickCommit;
    m.phase_start = slot()?;
    Ok(())
}

#[derive(Accounts)]
pub struct CancelMatch<'info> {
    #[account(mut)]
    pub creator: Signer<'info>,
    #[account(
        mut,
        close = creator,
        seeds = [b"match", creator.key().as_ref(), arena_match.nonce.to_le_bytes().as_ref()],
        bump = arena_match.bump
    )]
    pub arena_match: Box<Account<'info, Match>>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"match_escrow", arena_match.key().as_ref()], bump)]
    pub escrow: Box<Account<'info, TokenAccount>>,
    #[account(seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, seeds = [b"season_vault"], bump)]
    pub season_vault: Box<Account<'info, TokenAccount>>,
    #[account(mut, token::mint = mono_mint, token::authority = creator)]
    pub creator_mono: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
}

/// Only while Open: the stake goes back. Remaining accounts: the creator's brought Characters, in order.
pub fn cancel_match<'info>(ctx: Context<'info, CancelMatch<'info>>) -> Result<()> {
    let a = &ctx.accounts;
    let m = &a.arena_match;
    require!(m.phase == Phase::Open, MonomonsError::NotOpen);
    let pot = Pot {
        config: &a.config,
        escrow: &a.escrow,
        mono_mint: &a.mono_mint,
        season_vault: &a.season_vault,
        token_program: &a.token_program,
        rent_to: a.creator.to_account_info(),
    };
    pot.pay(a.creator_mono.to_account_info(), m.stake)?;
    pot.close()?;
    unlock(ctx.remaining_accounts, &m.bring[0][..m.bring_len[0] as usize])
}

#[derive(Accounts)]
pub struct CloseMatch<'info> {
    #[account(
        mut,
        close = payer,
        seeds = [b"match", arena_match.players[0].as_ref(), arena_match.nonce.to_le_bytes().as_ref()],
        bump = arena_match.bump
    )]
    pub arena_match: Box<Account<'info, Match>>,
    /// CHECK: paid the rent and gets it back.
    #[account(mut, address = arena_match.payer @ MonomonsError::WrongBattleAccount)]
    pub payer: UncheckedAccount<'info>,
    #[account(seeds = [b"config"], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [b"mono_mint"], bump)]
    pub mono_mint: Box<Account<'info, Mint>>,
    #[account(mut, seeds = [b"season_vault"], bump)]
    pub season_vault: Box<Account<'info, TokenAccount>>,
    /// Every direct match has one; ranked matches have none. The two MONO accounts: staked matches only.
    #[account(mut, seeds = [b"match_escrow", arena_match.key().as_ref()], bump)]
    pub escrow: Option<Box<Account<'info, TokenAccount>>>,
    #[account(mut, token::mint = mono_mint, token::authority = arena_match.players[0])]
    pub mono0: Option<Box<Account<'info, TokenAccount>>>,
    #[account(mut, token::mint = mono_mint, token::authority = arena_match.players[1])]
    pub mono1: Option<Box<Account<'info, TokenAccount>>>,
    pub token_program: Program<'info, Token>,
}

/// Anyone, once Finished (and, if ranked, rated or past `rate_by`). A staked match pays the winner both stakes less the
/// rake, or refunds both on a draw; a direct match's escrow is closed either way. Remaining accounts: side 0's then side 1's brought Characters, in order.
pub fn close_match<'info>(ctx: Context<'info, CloseMatch<'info>>) -> Result<()> {
    let a = &ctx.accounts;
    let m = &a.arena_match;
    require!(m.phase == Phase::Finished, MonomonsError::WrongPhase);
    require!(!m.ranked || m.rated || Clock::get()?.unix_timestamp > m.rate_by, MonomonsError::NotRated);
    if !m.ranked {
        let Some(escrow) = &a.escrow else {
            return err!(MonomonsError::WrongBattleAccount);
        };
        let pot = Pot {
            config: &a.config,
            escrow,
            mono_mint: &a.mono_mint,
            season_vault: &a.season_vault,
            token_program: &a.token_program,
            rent_to: a.payer.to_account_info(),
        };
        if m.stake > 0 {
            let (Some(mono0), Some(mono1)) = (&a.mono0, &a.mono1) else {
                return err!(MonomonsError::WrongBattleAccount);
            };
            let mono = [mono0.to_account_info(), mono1.to_account_info()];
            match m.winner {
                Some(w) => {
                    pot.settle(m.stake, mono[w as usize].clone())?;
                }
                None => {
                    for to in mono {
                        pot.pay(to, m.stake)?;
                    }
                }
            }
        }
        pot.close()?;
    }
    let n0 = m.bring_len[0] as usize;
    let all: Vec<Brought> = m.bring[0][..n0].iter().chain(&m.bring[1][..m.bring_len[1] as usize]).copied().collect();
    unlock(ctx.remaining_accounts, &all)
}

// ---------- play ----------

#[derive(Accounts)]
pub struct Play<'info> {
    /// A player, its session key, or (for `claim_match_timeout`) anyone.
    pub signer: Signer<'info>,
    #[account(
        mut,
        seeds = [b"match", arena_match.players[0].as_ref(), arena_match.nonce.to_le_bytes().as_ref()],
        bump = arena_match.bump
    )]
    pub arena_match: Box<Account<'info, Match>>,
}

/// The pick commit or a turn commit, whichever phase the match is in.
pub fn commit(ctx: Context<Play>, hash: [u8; 32]) -> Result<()> {
    let m = &mut ctx.accounts.arena_match;
    let side = side_of(m, &ctx.accounts.signer.key())?;
    let reveal = match m.phase {
        Phase::PickCommit => Phase::PickReveal,
        Phase::TurnCommit => Phase::TurnReveal,
        _ => return err!(MonomonsError::WrongPhase),
    };
    require!(!m.committed[side], MonomonsError::AlreadyCommitted);
    let now = slot()?;
    spend_clock(m, side, now)?;
    m.commits[side] = hash;
    m.committed[side] = true;
    if m.committed == [true; 2] {
        m.phase = reveal;
        m.phase_start = now;
    }
    Ok(())
}

fn check_reveal<T: AnchorSerialize>(m: &Match, key: &Pubkey, side: usize, value: &T, salt: &[u8; 32]) -> Result<()> {
    require!(slot()? <= reveal_deadline(m)?, MonomonsError::PhaseExpired);
    let want = commitment(&crate::ID, key, &m.rules_hash, m.round, side as u8, value, salt);
    require!(want == m.commits[side], MonomonsError::BadReveal);
    Ok(())
}

/// An invalid team forfeits. The second valid reveal applies both bans and snapshots the teams.
/// Remaining accounts: the HeroDefs of side 0's bring then side 1's, in bring order.
pub fn reveal_pick<'info>(ctx: Context<'info, Play<'info>>, pick: Pick, salt: [u8; 32]) -> Result<()> {
    let key = ctx.accounts.arena_match.key();
    let m = &mut ctx.accounts.arena_match;
    let side = side_of(m, &ctx.accounts.signer.key())?;
    require!(m.phase == Phase::PickReveal, MonomonsError::WrongPhase);
    require!(m.picks[side].is_none(), MonomonsError::AlreadyRevealed);
    check_reveal(m, &key, side, &pick, &salt)?;
    let heroes = bring_heroes(m, ctx.remaining_accounts)?;
    let pool: Vec<(u16, Rarity)> = heroes[side].iter().map(|h| (h.0, h.1)).collect();
    if !pick_valid(&pool, &pick) {
        finish(m, key, Some(1 - side as u8))?;
        return Ok(());
    }
    m.picks[side] = Some(pick);
    m.salts[side] = salt;
    let [Some(p0), Some(p1)] = m.picks else {
        return Ok(());
    };
    for (side, (p, ban)) in [(p0, p1.ban), (p1, p0.ban)].into_iter().enumerate() {
        let ids: Vec<u16> = heroes[side].iter().map(|h| h.0).collect();
        m.snaps[side] = apply_ban(&ids, &p, ban).map(|i| heroes[side][i as usize].2);
    }
    m.field = new_field(&m.snaps);
    next_round(m, Phase::TurnCommit, slot()?)
}

/// The second reveal resolves the round: a turn, or both sides replacing fainted actives.
pub fn reveal_turn(ctx: Context<Play>, action: Action, salt: [u8; 32]) -> Result<()> {
    let key = ctx.accounts.arena_match.key();
    let m = &mut ctx.accounts.arena_match;
    let side = side_of(m, &ctx.accounts.signer.key())?;
    require!(m.phase == Phase::TurnReveal, MonomonsError::WrongPhase);
    require!(m.revealed[side].is_none(), MonomonsError::AlreadyRevealed);
    check_reveal(m, &key, side, &action, &salt)?;
    m.revealed[side] = Some(action);
    m.salts[side] = salt;
    let [Some(a0), Some(a1)] = m.revealed else {
        return Ok(());
    };
    let now = slot()?;
    let both_down = (0..2).all(|i| arena::active(&m.field, i).hp == 0);
    fold(m);
    if both_down {
        for (i, a) in [a0, a1].into_iter().enumerate() {
            // An illegal or non-switch action takes the first live backup.
            let target = if let Action::Switch(s) = a { s } else { u8::MAX };
            replace(&mut m.field, i, target);
        }
        return next_round(m, Phase::TurnCommit, now);
    }
    let c = coin(&m.salts, m.round);
    let mm: &mut Match = m;
    match resolve_turn(&mut mm.field, &mm.snaps, [a0, a1], c) {
        Outcome::Continue | Outcome::Replace([true, true]) => next_round(m, Phase::TurnCommit, now),
        Outcome::Replace(_) => next_round(m, Phase::Replace, now),
        Outcome::Win(w) => finish(m, key, Some(w)),
        Outcome::Draw => finish(m, key, None),
    }
}

/// One-sided replacement, in the clear: the other side has not chosen its next action yet.
pub fn choose_replacement(ctx: Context<Play>, slot_index: u8) -> Result<()> {
    let m = &mut ctx.accounts.arena_match;
    let side = side_of(m, &ctx.accounts.signer.key())?;
    require!(m.phase == Phase::Replace, MonomonsError::WrongPhase);
    require!(arena::active(&m.field, side).hp == 0, MonomonsError::WrongPhase);
    require!(can_switch(&m.field, side, slot_index), MonomonsError::BadSwitch);
    let now = slot()?;
    spend_clock(m, side, now)?;
    replace(&mut m.field, side, slot_index);
    m.revealed[side] = Some(Action::Switch(slot_index));
    fold(m);
    next_round(m, Phase::TurnCommit, now)
}

/// Anyone, after a deadline. A side that missed its window forfeits; both missing is a draw.
pub fn claim_match_timeout(ctx: Context<Play>) -> Result<()> {
    let key = ctx.accounts.arena_match.key();
    let m = &mut ctx.accounts.arena_match;
    let now = slot()?;
    let mut late = [false; 2];
    for (i, l) in late.iter_mut().enumerate() {
        *l = match m.phase {
            Phase::PickCommit | Phase::TurnCommit => !m.committed[i] && now > commit_deadline(m, i)?,
            Phase::Replace => arena::active(&m.field, i).hp == 0 && now > commit_deadline(m, i)?,
            Phase::PickReveal => m.picks[i].is_none() && now > reveal_deadline(m)?,
            Phase::TurnReveal => m.revealed[i].is_none() && now > reveal_deadline(m)?,
            Phase::Open | Phase::Finished => return err!(MonomonsError::WrongPhase),
        };
    }
    match late {
        [false, false] => err!(MonomonsError::NotExpired),
        [true, true] => finish(m, key, None),
        [l0, _] => finish(m, key, Some(u8::from(l0))),
    }
}
