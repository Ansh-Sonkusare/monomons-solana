//! Ranked: seasons, profiles, the bucket queue, rating once per match, decay and the leaderboard.
//! docs/DESIGN-v4-arena.md section 2.
use anchor_lang::prelude::*;

use super::arena_match::{lock_bring, unlock, EMPTY_SNAP};
use crate::commit::rules_hash;
use crate::errors::MonomonsError;
use crate::ranked::{self, bucket, choose_pair, match_nonce, partner, settle, upsert, Side, MATCH_COUNTER_LIMIT, SEASON_GRACE};
use crate::rating::{self, decay_weeks, idle_weeks};
use crate::state::*;
use crate::types::*;

#[event]
pub struct MatchRated {
    pub arena_match: Pubkey,
    pub season: u16,
    pub players: [Pubkey; 2],
    pub winner: Option<u8>,
    pub before: [u16; 2],
    pub after: [u16; 2],
    pub delta: [i16; 2],
    pub k: [u16; 2],
    /// A repeat opponent: the game counts but moves no rating.
    pub repeat: bool,
}

fn now() -> Result<(u64, i64)> {
    let c = Clock::get()?;
    Ok((c.slot, c.unix_timestamp))
}

impl RankedProfile {
    pub fn match_seed(&self) -> [u8; 8] {
        match_nonce(self.season, self.nonce).to_le_bytes()
    }

    /// Charges the idle weeks not yet charged. Returns whether the rating moved.
    fn decay(&mut self, ts: i64) -> bool {
        let owed = idle_weeks(ts.saturating_sub(self.last_played_ts)).saturating_sub(self.decayed_weeks);
        if owed == 0 {
            return false;
        }
        self.decayed_weeks = self.decayed_weeks.saturating_add(owed);
        let r = decay_weeks(self.rating, owed);
        let moved = r != self.rating;
        self.rating = r;
        moved
    }
}

/// The board lists players with at least one rated game.
fn board(lb: &mut Leaderboard, p: &RankedProfile) {
    if p.games > 0 {
        upsert(&mut lb.rows, p.player, p.rating);
    }
}

// ---------- season and profile ----------

#[derive(Accounts)]
#[instruction(id: u16)]
pub struct CreateSeason<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [b"config"], bump = config.bump, has_one = admin @ MonomonsError::NotAdmin)]
    pub config: Box<Account<'info, Config>>,
    #[account(init, payer = admin, space = 8 + Season::INIT_SPACE, seeds = [b"season", id.to_le_bytes().as_ref()], bump)]
    pub season: Box<Account<'info, Season>>,
    #[account(
        init,
        payer = admin,
        space = 8 + Leaderboard::INIT_SPACE,
        seeds = [b"leaderboard", id.to_le_bytes().as_ref()],
        bump
    )]
    pub leaderboard: Box<Account<'info, Leaderboard>>,
    pub system_program: Program<'info, System>,
}

pub fn create_season(ctx: Context<CreateSeason>, id: u16, start_ts: i64, end_ts: i64) -> Result<()> {
    require!(end_ts > start_ts, MonomonsError::BadWindow);
    let a = ctx.accounts;
    a.season.set_inner(Season { id, start_ts, end_ts, bump: ctx.bumps.season });
    a.leaderboard.season = id;
    a.leaderboard.bump = ctx.bumps.leaderboard;
    Ok(())
}

#[derive(Accounts)]
pub struct CreateProfile<'info> {
    #[account(mut)]
    pub player: Signer<'info>,
    #[account(seeds = [b"season", season.id.to_le_bytes().as_ref()], bump = season.bump)]
    pub season: Box<Account<'info, Season>>,
    #[account(
        init,
        payer = player,
        space = 8 + RankedProfile::INIT_SPACE,
        seeds = [b"rank", season.id.to_le_bytes().as_ref(), player.key().as_ref()],
        bump
    )]
    pub profile: Box<Account<'info, RankedProfile>>,
    pub system_program: Program<'info, System>,
}

/// Starts at 1,000, or soft-resets from the previous season's profile when it is passed as the one
/// remaining account.
pub fn create_profile(ctx: Context<CreateProfile>) -> Result<()> {
    let player = ctx.accounts.player.key();
    let season = ctx.accounts.season.id;
    let rating = match ctx.remaining_accounts.first() {
        None => rating::START,
        Some(info) => {
            let prev_id = season.checked_sub(1).ok_or(MonomonsError::WrongProfile)?;
            let (want, _) = Pubkey::find_program_address(&[b"rank", &prev_id.to_le_bytes(), player.as_ref()], &crate::ID);
            require_keys_eq!(info.key(), want, MonomonsError::WrongProfile);
            let prev: Account<RankedProfile> = Account::try_from(info)?;
            rating::soft_reset(prev.rating)
        }
    };
    ctx.accounts.profile.set_inner(RankedProfile {
        player,
        season,
        rating,
        peak: rating,
        games: 0,
        wins: 0,
        losses: 0,
        draws: 0,
        fresh_games: 0,
        recent: [Pubkey::default(); RECENT],
        recent_i: 0,
        last_played_ts: now()?.1,
        decayed_weeks: 0,
        nonce: 0,
        queued: false,
        active_match: None,
        bump: ctx.bumps.profile,
    });
    Ok(())
}

#[derive(Accounts)]
pub struct TouchProfile<'info> {
    #[account(mut, seeds = [b"rank", profile.season.to_le_bytes().as_ref(), profile.player.as_ref()], bump = profile.bump)]
    pub profile: Box<Account<'info, RankedProfile>>,
    #[account(mut, seeds = [b"leaderboard", profile.season.to_le_bytes().as_ref()], bump = leaderboard.bump)]
    pub leaderboard: Box<Account<'info, Leaderboard>>,
}

/// Anyone: applies decay and refreshes the player's leaderboard row.
pub fn touch_profile(ctx: Context<TouchProfile>) -> Result<()> {
    let a = ctx.accounts;
    if a.profile.decay(now()?.1) {
        board(&mut a.leaderboard, &a.profile);
    }
    Ok(())
}

// ---------- queue ----------

/// A neighbour bucket's queue, `None` until someone joins that bucket. The seeds constraint fixes
/// which account this is; bucket 0's "below" and bucket 24's "above" (seeds 255 and 25) never exist.
/// Reads `entries` into one exact allocation: borsh starts a Vec at 4 KB and doubles it, and the bump
/// heap never frees the outgrown buffer, so three queues read that way overflow the 32 KB heap.
fn load_queue(info: &AccountInfo) -> Result<Option<Queue>> {
    if info.owner != &crate::ID {
        return Ok(None);
    }
    let data = info.try_borrow_data()?;
    require!(data.starts_with(Queue::DISCRIMINATOR), ErrorCode::AccountDiscriminatorMismatch);
    let mut r = &data[Queue::DISCRIMINATOR.len()..];
    let (season, bucket) = (u16::deserialize(&mut r)?, u8::deserialize(&mut r)?);
    let n = u32::deserialize(&mut r)? as usize;
    require!(n <= QUEUE_SLOTS, MonomonsError::QueueFull);
    let mut entries = Vec::with_capacity(n);
    for _ in 0..n {
        entries.push(QEntry::deserialize(&mut r)?);
    }
    Ok(Some(Queue { season, bucket, entries, bump: u8::deserialize(&mut r)? }))
}

/// The own queue and the two neighbours as `ranked::partner` pools.
fn pools<'a>(own: &'a Queue, near: &'a [Option<Queue>; 2]) -> [&'a [QEntry]; 3] {
    let entries = |q: &'a Option<Queue>| q.as_ref().map_or(&[][..], |q| &q.entries[..]);
    [&own.entries, entries(&near[0]), entries(&near[1])]
}

/// Removes `pools[pool][i]`, writing a changed neighbour back to its account.
fn take(own: &mut Queue, near: &mut [Option<Queue>; 2], infos: [&AccountInfo; 2], (pool, i): (usize, usize)) -> Result<QEntry> {
    if pool == 0 {
        return Ok(own.entries.remove(i));
    }
    let q = near[pool - 1].as_mut().ok_or(MonomonsError::WrongPair)?;
    let e = q.entries.remove(i);
    q.try_serialize(&mut &mut infos[pool - 1].try_borrow_mut_data()?[..])?;
    Ok(e)
}

/// Starts the ranked match of `entries[0]` (side 0, whose profile nonce seeds the match) against
/// `entries[1]` at PickCommit. Its rent comes back to `payer` at `close_match`.
fn start(
    m: &mut Account<Match>,
    bump: u8,
    season: u16,
    profiles: [&mut RankedProfile; 2],
    entries: [QEntry; 2],
    slot: u64,
    payer: Pubkey,
) -> Result<()> {
    let [ea, eb] = entries;
    let [pa, pb] = profiles;
    require!(pa.player == ea.player && pb.player == eb.player, MonomonsError::WrongPair);
    // A session that names the other side's wallet or session would let it act as this side: drop it.
    let players = [ea.player, eb.player];
    let session = |mine: Pubkey, theirs: Pubkey| if players.contains(&mine) || mine == theirs { Pubkey::default() } else { mine };
    m.set_inner(Match {
        phase: Phase::PickCommit,
        players,
        sessions: [session(ea.session, eb.session), session(eb.session, ea.session)],
        bring: [ea.bring, eb.bring],
        bring_len: [ea.bring_len, eb.bring_len],
        picks: [None; 2],
        snaps: [[EMPTY_SNAP; TEAM]; 2],
        field: Field::default(),
        round: 0,
        commits: [[0; 32]; 2],
        committed: [false; 2],
        revealed: [None; 2],
        salts: [[0; 32]; 2],
        phase_start: slot,
        bank: [BANK_SLOTS; 2],
        rules_hash: rules_hash(),
        transcript: [0; 32],
        winner: None,
        nonce: match_nonce(season, pa.nonce),
        bump,
        ranked: true,
        season,
        rated: false,
        payer,
    });
    pa.nonce = pa.nonce.checked_add(1).filter(|n| *n < MATCH_COUNTER_LIMIT).ok_or(ProgramError::ArithmeticOverflow)?;
    let key = m.key();
    for p in [pa, pb] {
        p.queued = false;
        p.active_match = Some(key);
    }
    Ok(())
}

#[derive(Accounts)]
#[instruction(bucket_id: u8)]
pub struct JoinQueue<'info> {
    #[account(mut)]
    pub player: Signer<'info>,
    #[account(seeds = [b"season", season.id.to_le_bytes().as_ref()], bump = season.bump)]
    pub season: Box<Account<'info, Season>>,
    #[account(
        mut,
        seeds = [b"rank", season.id.to_le_bytes().as_ref(), player.key().as_ref()],
        bump = profile.bump
    )]
    pub profile: Box<Account<'info, RankedProfile>>,
    #[account(
        init_if_needed,
        payer = player,
        space = 8 + Queue::INIT_SPACE,
        seeds = [b"queue", season.id.to_le_bytes().as_ref(), &[bucket_id]],
        bump
    )]
    pub queue: Box<Account<'info, Queue>>,
    /// CHECK: the queue of the bucket below, read by `load_queue`.
    #[account(mut, seeds = [b"queue", season.id.to_le_bytes().as_ref(), &[bucket_id.wrapping_sub(1)]], bump)]
    pub below: UncheckedAccount<'info>,
    /// CHECK: the queue of the bucket above, read by `load_queue`.
    #[account(mut, seeds = [b"queue", season.id.to_le_bytes().as_ref(), &[bucket_id.wrapping_add(1)]], bump)]
    pub above: UncheckedAccount<'info>,
    #[account(mut, seeds = [b"leaderboard", season.id.to_le_bytes().as_ref()], bump = leaderboard.bump)]
    pub leaderboard: Box<Account<'info, Leaderboard>>,
    /// The profile of the entry `ranked::partner` picks, when it picks one.
    #[account(
        mut,
        seeds = [b"rank", season.id.to_le_bytes().as_ref(), opponent.player.as_ref()],
        bump = opponent.bump
    )]
    pub opponent: Option<Box<Account<'info, RankedProfile>>>,
    /// The match, passed exactly when `opponent` is.
    #[account(
        init,
        payer = player,
        space = 8 + Match::INIT_SPACE,
        seeds = [b"match", player.key().as_ref(), profile.match_seed().as_ref()],
        bump
    )]
    pub arena_match: Option<Box<Account<'info, Match>>>,
    pub system_program: Program<'info, System>,
}

/// Applies decay, then locks 3 to 6 owned Characters (remaining accounts, mut; loaners allowed). If
/// `ranked::partner` finds an entry for the player, the match starts now with the player as side 0;
/// otherwise the player waits in their rating bucket. `bucket_id` must be the bucket of the rating
/// after decay.
pub fn join_queue<'info>(ctx: Context<'info, JoinQueue<'info>>, bucket_id: u8, session: Pubkey) -> Result<()> {
    let a = ctx.accounts;
    let (slot, ts) = now()?;
    require!(a.season.start_ts <= ts && ts < a.season.end_ts, MonomonsError::SeasonClosed);
    if a.profile.decay(ts) {
        board(&mut a.leaderboard, &a.profile);
    }
    let p = &mut a.profile;
    require!(!p.queued && p.active_match.is_none(), MonomonsError::Busy);
    require!(bucket_id == bucket(p.rating), MonomonsError::WrongBucket);
    let q = &mut a.queue;
    q.season = a.season.id;
    q.bucket = bucket_id;
    q.bump = ctx.bumps.queue;
    let (bring, bring_len) = lock_bring(ctx.remaining_accounts, &p.player)?;
    let entry = QEntry { player: p.player, session, rating: p.rating, since_slot: slot, recent: p.recent, bring, bring_len };
    let mut near = [load_queue(&a.below)?, load_queue(&a.above)?];
    match (partner(&entry, pools(q, &near), slot), a.opponent.as_mut(), a.arena_match.as_mut()) {
        (None, None, None) => {
            require!(q.entries.len() < QUEUE_SLOTS, MonomonsError::QueueFull);
            q.entries.push(entry);
            p.queued = true;
        }
        (Some(at), Some(opp), Some(m)) => {
            let other = take(q, &mut near, [&a.below, &a.above], at)?;
            let bump = ctx.bumps.arena_match.ok_or(MonomonsError::WrongPair)?;
            start(m, bump, a.season.id, [p, opp], [entry, other], slot, a.player.key())?;
        }
        _ => return err!(MonomonsError::WrongPair),
    }
    Ok(())
}

#[derive(Accounts)]
#[instruction(player: Pubkey)]
pub struct LeaveQueue<'info> {
    pub signer: Signer<'info>,
    #[account(mut, seeds = [b"queue", queue.season.to_le_bytes().as_ref(), &[queue.bucket]], bump = queue.bump)]
    pub queue: Box<Account<'info, Queue>>,
    #[account(mut, seeds = [b"rank", queue.season.to_le_bytes().as_ref(), player.as_ref()], bump = profile.bump)]
    pub profile: Box<Account<'info, RankedProfile>>,
}

/// The player at any time, or anyone once the entry has expired. Remaining accounts: the entry's
/// Characters, in order, which are unlocked.
pub fn leave_queue<'info>(ctx: Context<'info, LeaveQueue<'info>>, player: Pubkey) -> Result<()> {
    let a = ctx.accounts;
    let i = a.queue.entries.iter().position(|e| e.player == player).ok_or(MonomonsError::NotQueued)?;
    let e = a.queue.entries[i];
    require!(a.signer.key() == player || ranked::expired(&e, now()?.0), MonomonsError::NotYourEntry);
    a.queue.entries.remove(i);
    unlock(ctx.remaining_accounts, &e.bring[..e.bring_len as usize])?;
    a.profile.queued = false;
    Ok(())
}

#[derive(Accounts)]
pub struct PairQueue<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(seeds = [b"season", season.id.to_le_bytes().as_ref()], bump = season.bump)]
    pub season: Box<Account<'info, Season>>,
    #[account(
        mut,
        seeds = [b"queue", season.id.to_le_bytes().as_ref(), &[queue.bucket]],
        bump = queue.bump
    )]
    pub queue: Box<Account<'info, Queue>>,
    /// CHECK: the queue of the bucket below, read by `load_queue`.
    #[account(mut, seeds = [b"queue", season.id.to_le_bytes().as_ref(), &[queue.bucket.wrapping_sub(1)]], bump)]
    pub below: UncheckedAccount<'info>,
    /// CHECK: the queue of the bucket above, read by `load_queue`.
    #[account(mut, seeds = [b"queue", season.id.to_le_bytes().as_ref(), &[queue.bucket.wrapping_add(1)]], bump)]
    pub above: UncheckedAccount<'info>,
    #[account(
        mut,
        seeds = [b"rank", season.id.to_le_bytes().as_ref(), profile_a.player.as_ref()],
        bump = profile_a.bump
    )]
    pub profile_a: Box<Account<'info, RankedProfile>>,
    #[account(
        mut,
        seeds = [b"rank", season.id.to_le_bytes().as_ref(), profile_b.player.as_ref()],
        bump = profile_b.bump
    )]
    pub profile_b: Box<Account<'info, RankedProfile>>,
    #[account(
        init,
        payer = payer,
        space = 8 + Match::INIT_SPACE,
        seeds = [b"match", profile_a.player.as_ref(), profile_a.match_seed().as_ref()],
        bump
    )]
    pub arena_match: Box<Account<'info, Match>>,
    pub system_program: Program<'info, System>,
}

/// Anyone. Forms the pair `ranked::choose_pair` picks from `queue` and both neighbouring buckets.
/// `join_queue` already pairs everything it can, so this forms the pairs that open with time: a
/// neighbour pair once one side has waited `WIDEN_SLOTS`. Side 0 is the entry from `queue`.
pub fn pair_queue(ctx: Context<PairQueue>) -> Result<()> {
    let a = ctx.accounts;
    let (slot, ts) = now()?;
    require!(ts < a.season.end_ts, MonomonsError::SeasonClosed);
    let mut near = [load_queue(&a.below)?, load_queue(&a.above)?];
    let (ai, at) = choose_pair(pools(&a.queue, &near), slot).ok_or(MonomonsError::WrongPair)?;
    let eb = take(&mut a.queue, &mut near, [&a.below, &a.above], at)?;
    let ea = a.queue.entries.remove(if at.0 == 0 && at.1 < ai { ai - 1 } else { ai });
    start(&mut a.arena_match, ctx.bumps.arena_match, a.season.id, [&mut a.profile_a, &mut a.profile_b], [ea, eb], slot, a.payer.key())
}

// ---------- rating ----------

#[derive(Accounts)]
pub struct RateMatch<'info> {
    #[account(seeds = [b"season", arena_match.season.to_le_bytes().as_ref()], bump = season.bump)]
    pub season: Box<Account<'info, Season>>,
    #[account(
        mut,
        seeds = [b"match", arena_match.players[0].as_ref(), arena_match.nonce.to_le_bytes().as_ref()],
        bump = arena_match.bump
    )]
    pub arena_match: Box<Account<'info, Match>>,
    #[account(
        mut,
        seeds = [b"rank", arena_match.season.to_le_bytes().as_ref(), arena_match.players[0].as_ref()],
        bump = profile_0.bump
    )]
    pub profile_0: Box<Account<'info, RankedProfile>>,
    #[account(
        mut,
        seeds = [b"rank", arena_match.season.to_le_bytes().as_ref(), arena_match.players[1].as_ref()],
        bump = profile_1.bump
    )]
    pub profile_1: Box<Account<'info, RankedProfile>>,
    #[account(mut, seeds = [b"leaderboard", arena_match.season.to_le_bytes().as_ref()], bump = leaderboard.bump)]
    pub leaderboard: Box<Account<'info, Leaderboard>>,
}

/// Anyone, once a ranked match is Finished, exactly once (`rated` guards it and `close_match` waits
/// for it). Win, loss, draw, forfeit and timeout all arrive here as `winner`. A repeat opponent, or a
/// match rated after the season's grace window, counts as a game with K = 0.
pub fn rate_match(ctx: Context<RateMatch>) -> Result<()> {
    let key = ctx.accounts.arena_match.key();
    let a = ctx.accounts;
    let m = &mut a.arena_match;
    require!(m.ranked, MonomonsError::NotRanked);
    require!(m.phase == Phase::Finished, MonomonsError::WrongPhase);
    require!(!m.rated, MonomonsError::AlreadyRated);
    let ts = now()?.1;
    let repeat = a.profile_0.recent.contains(&m.players[1]) || a.profile_1.recent.contains(&m.players[0]);
    let late = ts > a.season.end_ts.saturating_add(SEASON_GRACE);
    let p = [&a.profile_0, &a.profile_1];
    let before = p.map(|p| p.rating);
    let r = settle(p.map(|p| Side { rating: p.rating, games: p.games }), m.winner, repeat || late);
    m.rated = true;

    for (i, prof) in [&mut a.profile_0, &mut a.profile_1].into_iter().enumerate() {
        prof.rating = r.after[i];
        prof.peak = prof.peak.max(r.after[i]);
        prof.games = prof.games.saturating_add(1);
        match m.winner {
            None => prof.draws = prof.draws.saturating_add(1),
            Some(w) if usize::from(w) == i => prof.wins = prof.wins.saturating_add(1),
            Some(_) => prof.losses = prof.losses.saturating_add(1),
        }
        if r.k[i] > 0 {
            prof.fresh_games = prof.fresh_games.saturating_add(1);
        }
        let ri = usize::from(prof.recent_i) % RECENT;
        prof.recent[ri] = m.players[1 - i];
        prof.recent_i = ((ri + 1) % RECENT) as u8;
        prof.last_played_ts = ts;
        prof.decayed_weeks = 0;
        prof.active_match = None;
        board(&mut a.leaderboard, prof);
    }
    emit!(MatchRated {
        arena_match: key,
        season: m.season,
        players: m.players,
        winner: m.winner,
        before,
        after: r.after,
        delta: r.delta,
        k: r.k,
        repeat,
    });
    Ok(())
}
