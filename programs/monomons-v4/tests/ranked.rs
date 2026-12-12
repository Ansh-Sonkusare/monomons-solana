#![allow(clippy::result_large_err)]
//! LiteSVM tests for ranked play (docs/DESIGN-v4-arena.md phase A4): seasons, profiles, the bucket
//! queue, rating once per match, decay and the leaderboard.
mod common;

use anchor_lang::{prelude::Pubkey, system_program, AccountDeserialize, AccountSerialize, AnchorSerialize, Space};
use common::*;

const STAKE: u64 = 10 * UNIT;
use litesvm::types::TransactionResult;
use monomons_v4::{
    accounts, arena,
    commit::commitment,
    errors::MonomonsError as E,
    instruction,
    ranked::{self, EXPIRE_SLOTS},
    state::*,
    types::*,
};
use solana_account::Account;
use solana_keypair::Keypair;
use solana_signer::Signer;

const SEASON: u16 = 1;
const BRING: [u16; 3] = [101, 201, 301];
const BRING_B: [u16; 3] = [103, 201, 302];

fn season_pda() -> Pubkey {
    pda(&[b"season", &SEASON.to_le_bytes()])
}
fn board_pda() -> Pubkey {
    pda(&[b"leaderboard", &SEASON.to_le_bytes()])
}
fn profile_pda(p: &Pubkey) -> Pubkey {
    pda(&[b"rank", &SEASON.to_le_bytes(), p.as_ref()])
}
fn queue_pda(bucket: u8) -> Pubkey {
    pda(&[b"queue", &SEASON.to_le_bytes(), &[bucket]])
}
fn salt(round: u16, side: usize) -> [u8; 32] {
    let mut s = [side as u8 + 7; 32];
    s[..2].copy_from_slice(&round.to_le_bytes());
    s
}

struct Ranked {
    w: World,
}

impl Ranked {
    fn new() -> Self {
        let mut r = Ranked { w: World::with_banner() };
        r.create_season(SEASON);
        r
    }

    /// A wallet with a profile and Characters of `heroes`.
    fn player(&mut self, heroes: [u16; 3]) -> (Keypair, Vec<Pubkey>) {
        let p = self.w.wallet();
        self.create_profile(&p, SEASON).unwrap();
        let chars = heroes.iter().map(|&h| self.w.grant_character(&p.pubkey(), h)).collect();
        (p, chars)
    }

    fn create_profile(&mut self, p: &Keypair, season: u16) -> TransactionResult {
        let accounts = accounts::CreateProfile {
            player: p.pubkey(),
            season: pda(&[b"season", &season.to_le_bytes()]),
            profile: pda(&[b"rank", &season.to_le_bytes(), p.pubkey().as_ref()]),
            previous: pda(&[b"rank", &season.wrapping_sub(1).to_le_bytes(), p.pubkey().as_ref()]),
            system_program: system_program::ID,
        };
        self.w.send(p, accounts, instruction::CreateProfile {})
    }

    fn create_season(&mut self, id: u16) {
        self.create_season_at(id, T0 - DAY, T0 + 56 * DAY);
    }

    fn create_season_at(&mut self, id: u16, start_ts: i64, end_ts: i64) {
        let admin = self.w.admin.insecure_clone();
        let accounts = accounts::CreateSeason {
            admin: admin.pubkey(),
            config: config_pda(),
            season: pda(&[b"season", &id.to_le_bytes()]),
            leaderboard: pda(&[b"leaderboard", &id.to_le_bytes()]),
            system_program: system_program::ID,
        };
        self.w.send(&admin, accounts, instruction::CreateSeason { id, start_ts, end_ts }).unwrap();
    }

    fn profile(&self, p: &Pubkey) -> RankedProfile {
        self.w.fetch(&profile_pda(p))
    }

    fn edit<T: AccountSerialize + AccountDeserialize>(&mut self, key: &Pubkey, f: impl FnOnce(&mut T)) {
        let mut acc = self.w.svm.get_account(key).unwrap();
        let mut v = T::try_deserialize(&mut acc.data.as_slice()).unwrap();
        f(&mut v);
        let mut data = vec![];
        v.try_serialize(&mut data).unwrap();
        acc.data[..data.len()].copy_from_slice(&data);
        self.w.svm.set_account(*key, Account { ..acc }).unwrap();
    }

    /// Fills `bucket`'s queue to QUEUE_SLOTS with strangers who all played `p` recently.
    fn fill_queue(&mut self, bucket: u8, p: &Pubkey) {
        let mut entries = self.queue(bucket);
        while entries.len() < QUEUE_SLOTS {
            let mut e = QEntry { player: Pubkey::new_unique(), since_slot: self.w.slot(), bring_len: 3, ..QEntry::default() };
            e.recent[0] = short(p);
            entries.push(e);
        }
        let (key, bump) = Pubkey::find_program_address(&[b"queue", &SEASON.to_le_bytes(), &[bucket]], &monomons_v4::ID);
        let mut data = vec![];
        Queue { season: SEASON, bucket, entries, bump }.try_serialize(&mut data).unwrap();
        data.resize(8 + Queue::INIT_SPACE, 0);
        let lamports = self.w.svm.minimum_balance_for_rent_exemption(data.len());
        self.w.svm.set_account(key, Account { lamports, data, owner: monomons_v4::ID, executable: false, rent_epoch: 0 }).unwrap();
    }

    fn board(&self) -> Vec<(Pubkey, u16)> {
        self.rows().iter().map(|r| (r.player, r.rating)).collect()
    }

    fn rows(&self) -> Vec<Row> {
        self.w.fetch::<Leaderboard>(&board_pda()).rows
    }

    fn queue(&self, bucket: u8) -> Vec<QEntry> {
        let key = queue_pda(bucket);
        if self.w.exists(&key) { self.w.fetch::<Queue>(&key).entries } else { vec![] }
    }

    /// The opponent `ranked::partner` gives `p` joining `bucket` now, as a client computes it.
    fn partner(&self, p: &Pubkey, bucket: u8) -> Option<Pubkey> {
        let entry = QEntry { player: *p, recent: self.profile(p).recent, since_slot: self.w.slot(), ..QEntry::default() };
        let pools = [self.queue(bucket), self.queue(bucket.wrapping_sub(1)), self.queue(bucket.wrapping_add(1))];
        ranked::partner(&entry, [&pools[0], &pools[1], &pools[2]], self.w.slot()).map(|(q, i)| pools[q][i].player)
    }

    fn join(&mut self, p: &Keypair, chars: &[Pubkey], bucket: u8) -> TransactionResult {
        let opponent = self.partner(&p.pubkey(), bucket);
        self.join_against(p, chars, bucket, opponent)
    }

    fn join_against(&mut self, p: &Keypair, chars: &[Pubkey], bucket: u8, opponent: Option<Pubkey>) -> TransactionResult {
        let accounts = accounts::JoinQueue {
            player: p.pubkey(),
            season: season_pda(),
            profile: profile_pda(&p.pubkey()),
            queue: queue_pda(bucket),
            below: queue_pda(bucket.wrapping_sub(1)),
            above: queue_pda(bucket.wrapping_add(1)),
            opponent: opponent.map(|o| profile_pda(&o)),
            arena_match: opponent.map(|_| self.match_key(&p.pubkey())),
            system_program: system_program::ID,
        };
        self.w.send_remaining(p, &[], accounts, chars, instruction::JoinQueue { bucket_id: bucket, session: Pubkey::default() })
    }

    fn leave(&mut self, signer: &Keypair, player: &Pubkey, chars: &[Pubkey], bucket: u8) -> TransactionResult {
        let accounts = accounts::LeaveQueue { signer: signer.pubkey(), queue: queue_pda(bucket), profile: profile_pda(player) };
        self.w.send_remaining(signer, &[], accounts, chars, instruction::LeaveQueue { player: *player })
    }

    fn match_key(&self, a: &Pubkey) -> Pubkey {
        pda(&[b"match", a.as_ref(), &self.profile(a).match_seed()])
    }

    fn pair(&mut self, payer: &Keypair, a: &Pubkey, b: &Pubkey, bucket: u8) -> TransactionResult {
        let accounts = accounts::PairQueue {
            payer: payer.pubkey(),
            season: season_pda(),
            queue: queue_pda(bucket),
            below: queue_pda(bucket.wrapping_sub(1)),
            above: queue_pda(bucket.wrapping_add(1)),
            profile_a: profile_pda(a),
            profile_b: profile_pda(b),
            arena_match: self.match_key(a),
            system_program: system_program::ID,
        };
        self.w.send(payer, accounts, instruction::PairQueue {})
    }

    fn m(&self, key: &Pubkey) -> Match {
        self.w.fetch(key)
    }

    fn rate(&mut self, key: &Pubkey) -> TransactionResult {
        let m = self.m(key);
        let accounts = accounts::RateMatch {
            arena_match: *key,
            profile_0: profile_pda(&m.players[0]),
            profile_1: profile_pda(&m.players[1]),
            leaderboard: board_pda(),
        };
        let payer = self.w.wallet();
        self.w.send(&payer, accounts, instruction::RateMatch {})
    }

    fn close(&mut self, key: &Pubkey) -> TransactionResult {
        let m = self.m(key);
        let chars: Vec<Pubkey> = (0..2).flat_map(|s| m.bring[s][..m.bring_len[s] as usize].iter().map(|b| b.character)).collect();
        let accounts = close_match_accounts(&m, *key);
        let anyone = self.w.wallet();
        self.w.send_remaining(&anyone, &[], accounts, &chars, instruction::CloseMatch {})
    }

    fn play(&mut self, signer: &Keypair, key: &Pubkey) -> accounts::Play {
        accounts::Play { signer: signer.pubkey(), arena_match: *key }
    }

    fn commit<T: AnchorSerialize>(&mut self, signer: &Keypair, key: &Pubkey, side: usize, v: &T) -> TransactionResult {
        let m = self.m(key);
        let hash = commitment(&monomons_v4::ID, key, &m.rules_hash, m.round, side as u8, v, &salt(m.round, side));
        let accounts = self.play(signer, key);
        self.w.send(signer, accounts, instruction::Commit { hash })
    }

    fn claim(&mut self, key: &Pubkey) -> TransactionResult {
        let anyone = self.w.wallet();
        let accounts = self.play(&anyone, key);
        self.w.send(&anyone, accounts, instruction::ClaimMatchTimeout {})
    }

    /// Two fresh players who join bucket 2 and pair, in side order. Returns them and the match.
    fn paired(&mut self) -> ([Keypair; 2], Pubkey) {
        let (p, key, _) = self.paired_with_chars();
        (p, key)
    }

    fn paired_with_chars(&mut self) -> ([Keypair; 2], Pubkey, [Vec<Pubkey>; 2]) {
        let (a, ca) = self.player(BRING);
        let (b, cb) = self.player(BRING_B);
        self.join(&a, &ca, 2).unwrap();
        self.w.warp(1);
        let key = self.match_key(&b.pubkey());
        self.join(&b, &cb, 2).unwrap();
        ([b, a], key, [cb, ca])
    }

    /// `p` and `q` join, pair and time out together: a rated draw that moves no rating.
    fn draw(&mut self, (p, cp): &(Keypair, Vec<Pubkey>), (q, cq): &(Keypair, Vec<Pubkey>)) {
        self.join(p, cp, 2).unwrap();
        let key = self.match_key(&q.pubkey());
        self.join(q, cq, 2).unwrap();
        self.w.warp(FREE_SLOTS + u64::from(BANK_SLOTS) + 1);
        self.claim(&key).unwrap();
        self.rate(&key).unwrap();
        self.close(&key).unwrap();
    }

    /// Side `loser` never commits its pick; the other side wins on the clock.
    fn forfeit(&mut self, p: &[Keypair; 2], key: &Pubkey, loser: usize) {
        let pick = Pick { ban: 0, picks: [0, 1, 2], reserve: None };
        self.commit(&p[1 - loser], key, 1 - loser, &pick).unwrap();
        self.w.warp(FREE_SLOTS + u64::from(BANK_SLOTS) + 1);
        self.claim(key).unwrap();
        assert_eq!(self.m(key).winner, Some(1 - loser as u8));
    }
}

#[test]
fn a_new_profile_starts_provisional_at_1000_and_the_season_refuses_strangers() {
    let mut r = Ranked::new();
    let (a, _) = r.player(BRING);
    let p = r.profile(&a.pubkey());
    assert_eq!((p.rating, p.peak, p.games, p.provisional(), p.active_match), (1_000, 1_000, 0, true, None));
    let stranger = r.w.wallet();
    let accounts = accounts::CreateSeason {
        admin: stranger.pubkey(),
        config: config_pda(),
        season: pda(&[b"season", &2u16.to_le_bytes()]),
        leaderboard: pda(&[b"leaderboard", &2u16.to_le_bytes()]),
        system_program: system_program::ID,
    };
    assert_error(r.w.send(&stranger, accounts, instruction::CreateSeason { id: 2, start_ts: T0, end_ts: T0 + DAY }), E::NotAdmin);
}

/// opus L1: pairing ran separately from joining, so a player could read the queue and pick whom to
/// meet. A joiner now pairs in the same instruction with the entry the rule picks, or waits.
/// codex M4 / opus L3: the previous season's profile was an optional remaining account, so a player
/// who finished at 600 could leave it out and start the next season at 1,000 instead of 800.
#[test]
fn the_next_season_always_soft_resets_an_existing_profile() {
    let mut r = Ranked::new();
    let (a, _) = r.player(BRING);
    r.edit::<RankedProfile>(&profile_pda(&a.pubkey()), |p| p.rating = 600);
    r.create_season(SEASON + 1);
    r.create_profile(&a, SEASON + 1).unwrap();
    let next: RankedProfile = r.w.fetch(&pda(&[b"rank", &(SEASON + 1).to_le_bytes(), a.pubkey().as_ref()]));
    assert_eq!(next.rating, 800);

    let fresh = r.w.wallet();
    r.create_profile(&fresh, SEASON + 1).unwrap();
    let p: RankedProfile = r.w.fetch(&pda(&[b"rank", &(SEASON + 1).to_le_bytes(), fresh.pubkey().as_ref()]));
    assert_eq!(p.rating, 1_000, "no previous profile: the default start");
}

#[test]
fn a_joiner_pairs_at_once_with_the_oldest_eligible_entry_and_no_other() {
    let mut r = Ranked::new();
    let (a, ca) = r.player(BRING);
    let (b, cb) = r.player(BRING_B);
    let (c, cc) = r.player(BRING);
    let (d, cd) = r.player(BRING_B);
    r.edit::<RankedProfile>(&profile_pda(&d.pubkey()), |p| p.rating = 1_150);
    r.edit::<RankedProfile>(&profile_pda(&b.pubkey()), |p| p.recent[0] = short(&a.pubkey()));
    assert_error(r.join(&d, &cd, 2), E::WrongBucket);
    r.join(&d, &cd, 3).unwrap();
    for (p, cs) in [(&a, &ca), (&b, &cb)] {
        r.join(p, cs, 2).unwrap();
        r.w.warp(1);
    }
    assert_eq!(r.queue(2).iter().map(|e| e.player).collect::<Vec<_>>(), [a.pubkey(), b.pubkey()], "b played a recently");
    assert!(r.w.character(&ca[0]).in_battle, "queued Characters are locked");
    assert_error(r.join(&a, &ca, 2), E::Busy);
    let anyone = r.w.wallet();
    assert_error(r.pair(&anyone, &a.pubkey(), &b.pubkey(), 2), E::WrongPair);

    assert_error(r.join_against(&c, &cc, 2, None), E::WrongPair);
    assert_error(r.join_against(&c, &cc, 2, Some(b.pubkey())), E::WrongPair);
    assert_error(r.join_against(&c, &cc, 2, Some(d.pubkey())), E::WrongPair);
    let key = r.match_key(&c.pubkey());
    r.join(&c, &cc, 2).unwrap();
    let m = r.m(&key);
    assert!(m.ranked && !m.rated);
    assert_eq!((m.players, m.phase, m.season, m.payer), ([c.pubkey(), a.pubkey()], Phase::PickCommit, SEASON, c.pubkey()));
    assert_eq!(m.bring[1][..3].iter().map(|x| x.character).collect::<Vec<_>>(), ca);
    for p in [&a, &c] {
        let prof = r.profile(&p.pubkey());
        assert_eq!((prof.queued, prof.active_match), (false, Some(key)));
    }
    assert_eq!(r.queue(2).iter().map(|e| e.player).collect::<Vec<_>>(), [b.pubkey()], "b waits");
    assert_eq!(r.queue(3).iter().map(|e| e.player).collect::<Vec<_>>(), [d.pubkey()], "d waits");
}

/// league: QUEUE_SLOTS idle wallets that can't pair with each other filled bucket 2 and every later
/// joiner got QueueFull. A joiner who can pair with any of them now pairs at once, with the oldest.
#[test]
fn idle_wallets_that_fill_a_bucket_cannot_block_the_next_joiner() {
    let mut r = Ranked::new();
    let idle: Vec<(Keypair, Vec<Pubkey>)> = (0..QUEUE_SLOTS).map(|_| r.player(BRING)).collect();
    let keys: Vec<Pubkey> = idle.iter().map(|(p, _)| p.pubkey()).collect();
    for (i, (p, _)) in idle.iter().enumerate() {
        r.edit::<RankedProfile>(&profile_pda(&p.pubkey()), |x| {
            for (d, slot) in x.recent.iter_mut().take(QUEUE_SLOTS / 2).enumerate() {
                *slot = short(&keys[(i + d + 1) % QUEUE_SLOTS]);
            }
        });
    }
    for (p, cs) in &idle {
        r.join(p, cs, 2).unwrap();
        r.w.warp(1);
    }
    let q: Queue = r.w.fetch(&queue_pda(2));
    assert_eq!(q.entries.len(), QUEUE_SLOTS, "every idle wallet waits");

    let (x, cx) = r.player(BRING_B);
    let key = r.match_key(&x.pubkey());
    r.join(&x, &cx, 2).unwrap();
    assert_eq!(r.m(&key).players, [x.pubkey(), keys[0]]);
    let q: Queue = r.w.fetch(&queue_pda(2));
    assert_eq!(q.entries.len(), QUEUE_SLOTS - 1);
}

/// The most a join reads: three full queues and a full leaderboard, pairing from a neighbour that it
/// writes back.
#[test]
fn a_join_that_reads_three_full_queues_fits_the_heap_and_compute_budget() {
    let mut r = Ranked::new();
    let (x, cx) = r.player(BRING);
    let (y, cy) = r.player(BRING_B);
    r.edit::<RankedProfile>(&profile_pda(&y.pubkey()), |p| p.rating = 1_150);
    r.join(&y, &cy, 3).unwrap();
    r.w.warp(301);
    for bucket in [1, 2, 3] {
        r.fill_queue(bucket, &x.pubkey());
    }
    let key = r.match_key(&x.pubkey());
    let meta = r.join(&x, &cx, 2).unwrap();
    assert_eq!(r.m(&key).players, [x.pubkey(), y.pubkey()]);
    assert_eq!(r.queue(3).len(), QUEUE_SLOTS - 1);
    assert!(meta.compute_units_consumed < 150_000, "{} CU", meta.compute_units_consumed);
}

#[test]
fn the_neighbour_bucket_opens_after_the_wait() {
    let mut r = Ranked::new();
    let (a, ca) = r.player(BRING);
    let (d, cd) = r.player(BRING_B);
    r.edit::<RankedProfile>(&profile_pda(&d.pubkey()), |p| p.rating = 1_150);
    r.join(&a, &ca, 2).unwrap();
    r.join(&d, &cd, 3).unwrap();
    let anyone = r.w.wallet();
    assert_error(r.pair(&anyone, &a.pubkey(), &d.pubkey(), 2), E::WrongPair);
    r.w.warp(301);
    assert_error(r.pair(&anyone, &d.pubkey(), &a.pubkey(), 2), E::WrongPair);
    r.pair(&anyone, &a.pubkey(), &d.pubkey(), 2).unwrap();
    assert!(r.queue(3).is_empty());

    let (e, ce) = r.player(BRING);
    let (f, cf) = r.player(BRING_B);
    r.join(&e, &ce, 2).unwrap();
    r.w.warp(301);
    r.edit::<RankedProfile>(&profile_pda(&f.pubkey()), |p| p.rating = 1_150);
    let key = r.match_key(&f.pubkey());
    r.join(&f, &cf, 3).unwrap();
    assert_eq!(r.m(&key).players, [f.pubkey(), e.pubkey()], "a joiner takes a neighbour that has waited");
    assert!(r.queue(2).is_empty());
}

#[test]
fn a_rated_win_is_zero_sum_for_equal_k_and_rates_exactly_once() {
    let mut r = Ranked::new();
    let (p, key) = r.paired();
    r.forfeit(&p, &key, 1);
    assert_error(r.close(&key), E::NotRated);
    r.rate(&key).unwrap();
    let (a, b) = (r.profile(&p[0].pubkey()), r.profile(&p[1].pubkey()));
    assert_eq!((a.rating, b.rating), (1_020, 980), "K = 40 each: +20 / -20");
    assert_eq!((a.games, a.wins, a.losses, b.games, b.losses), (1, 1, 0, 1, 1));
    assert_eq!((a.fresh_games, a.peak, b.peak), (1, 1_020, 1_000));
    assert_eq!((a.recent[0], b.recent[0]), (short(&p[1].pubkey()), short(&p[0].pubkey())));
    assert_eq!((a.active_match, b.active_match), (None, None));
    assert!(r.m(&key).rated);

    assert_error(r.rate(&key), E::AlreadyRated);
    assert_eq!(r.profile(&p[0].pubkey()).rating, 1_020, "a second rate changes nothing");
    r.close(&key).unwrap();
    assert!(!r.w.exists(&key));
    assert_eq!(r.board(), vec![(p[0].pubkey(), 1_020), (p[1].pubkey(), 980)]);
}

/// A new account used to rate at K 40 against an established one, so it could attack established
/// ratings for twice their usual stake at no cost of its own. A mixed match rates at the established
/// player's K for both sides: still zero-sum, and the established side risks only its own K.
#[test]
fn a_mixed_match_rates_both_sides_at_the_established_k() {
    for (established, forfeits) in [(1usize, 1usize), (0, 0)] {
        let mut r = Ranked::new();
        let (p, key) = r.paired();
        r.edit::<RankedProfile>(&profile_pda(&p[established].pubkey()), |x| x.games = 25);
        r.forfeit(&p, &key, forfeits);
        r.rate(&key).unwrap();
        let est = r.profile(&p[established].pubkey());
        let new = r.profile(&p[1 - established].pubkey());
        assert_eq!((new.rating, est.rating), (1_010, 990), "established side {established}: K 20 each, +10 / -10");
        assert!(new.provisional() && !est.provisional());
    }
}

/// The shown tier rises as soon as the rating crosses a floor but a loss just under it keeps it.
#[test]
fn the_held_tier_rises_at_once_and_a_dip_just_under_the_floor_keeps_it() {
    let mut r = Ranked::new();
    let (p, key) = r.paired();
    r.edit::<RankedProfile>(&profile_pda(&p[0].pubkey()), |x| (x.rating, x.tier_held) = (1_095, 2));
    r.edit::<RankedProfile>(&profile_pda(&p[1].pubkey()), |x| (x.rating, x.tier_held) = (1_105, 3));
    r.forfeit(&p, &key, 1);
    r.rate(&key).unwrap();
    let (a, b) = (r.profile(&p[0].pubkey()), r.profile(&p[1].pubkey()));
    assert!(a.rating >= 1_100 && b.rating < 1_100, "{} {}", a.rating, b.rating);
    assert_eq!((a.tier_held, b.tier_held), (3, 3), "a rose to Platinum; b dipped under 1,100 but is still shown Platinum");
}

#[test]
fn a_repeat_opponent_counts_the_game_but_moves_no_rating() {
    let mut r = Ranked::new();
    let (p, key) = r.paired();
    r.edit::<RankedProfile>(&profile_pda(&p[0].pubkey()), |x| x.recent[3] = short(&p[1].pubkey()));
    r.forfeit(&p, &key, 1);
    r.rate(&key).unwrap();
    let (a, b) = (r.profile(&p[0].pubkey()), r.profile(&p[1].pubkey()));
    assert_eq!((a.rating, b.rating), (1_000, 1_000));
    assert_eq!((a.games, a.wins, a.fresh_games, b.games, b.fresh_games), (1, 1, 0, 1, 0));
}

/// opus L2: free accounts rotating around a 5-game repeat window could feed one account wins. Two
/// players who met 6 games ago are still repeat opponents.
#[test]
fn players_who_met_within_their_last_ten_games_are_not_paired_again() {
    let mut r = Ranked::new();
    let a = r.player(BRING);
    let b = r.player(BRING_B);
    r.draw(&a, &b);
    for _ in 0..5 {
        let x = r.player(BRING);
        r.draw(&a, &x);
        let y = r.player(BRING_B);
        r.draw(&b, &y);
    }
    assert_eq!(r.profile(&a.0.pubkey()).games, 6);
    r.join(&a.0, &a.1, 2).unwrap();
    r.join(&b.0, &b.1, 2).unwrap();
    let pb = r.profile(&b.0.pubkey());
    assert_eq!((pb.queued, pb.active_match), (true, None), "b waits instead of meeting a again");
}

#[test]
fn a_repeat_opponent_is_never_paired_by_the_queue() {
    let mut r = Ranked::new();
    let (p, key, [ca, cb]) = r.paired_with_chars();
    r.forfeit(&p, &key, 0);
    r.rate(&key).unwrap();
    r.close(&key).unwrap();
    r.join(&p[0], &ca, 1).unwrap();
    r.join(&p[1], &cb, 2).unwrap();
    r.w.warp(700);
    let anyone = r.w.wallet();
    assert_error(r.pair(&anyone, &p[1].pubkey(), &p[0].pubkey(), 2), E::WrongPair);
    assert_error(r.pair(&anyone, &p[0].pubkey(), &p[1].pubkey(), 1), E::WrongPair);
}

#[test]
fn a_turn_timeout_rates_the_late_side_as_the_loser_and_a_double_timeout_as_a_draw() {
    let mut r = Ranked::new();
    let (p, key) = r.paired();
    let picks = [Pick { ban: 0, picks: [0, 1, 2], reserve: None }; 2];
    for s in 0..2 {
        r.commit(&p[s], &key, s, &picks[s]).unwrap();
    }
    for s in 0..2 {
        let m = r.m(&key);
        let accounts = r.play(&p[s], &key);
        let heroes: Vec<Pubkey> = (0..2).flat_map(|i| m.bring[i][..3].iter().map(|b| hero_pda(b.hero_id))).collect();
        r.w.send_remaining(&p[s], &[], accounts, &heroes, instruction::RevealPick { pick: picks[s], salt: salt(0, s) }).unwrap();
    }
    assert_eq!(r.m(&key).phase, Phase::TurnCommit);
    r.commit(&p[1], &key, 1, &Action::Use(Move::Basic)).unwrap();
    r.w.warp(FREE_SLOTS + u64::from(BANK_SLOTS) + 1);
    r.claim(&key).unwrap();
    r.rate(&key).unwrap();
    assert_eq!((r.profile(&p[0].pubkey()).rating, r.profile(&p[1].pubkey()).rating), (980, 1_020));

    let mut r = Ranked::new();
    let (p, key) = r.paired();
    r.w.warp(FREE_SLOTS + u64::from(BANK_SLOTS) + 1);
    r.claim(&key).unwrap();
    assert_eq!(r.m(&key).winner, None);
    r.rate(&key).unwrap();
    let (a, b) = (r.profile(&p[0].pubkey()), r.profile(&p[1].pubkey()));
    assert_eq!((a.rating, b.rating, a.draws, b.draws), (1_000, 1_000, 1, 1));
}

/// Burst when affordable, else Skill off cooldown, else Basic; a downed active switches to a backup.
fn policy(m: &Match, side: usize) -> Action {
    let f = &m.field;
    if arena::active(f, side).hp == 0 {
        return Action::Switch((0..3).find(|&i| arena::can_switch(f, side, i)).unwrap());
    }
    let h = arena::active(f, side);
    let snap = m.snaps[side][f.active[side] as usize];
    if h.energy >= snap.kit.burst.cost {
        Action::Use(Move::Burst)
    } else if h.skill_cd == 0 {
        Action::Use(Move::Skill)
    } else {
        Action::Use(Move::Basic)
    }
}

#[test]
fn a_played_ranked_match_rates_its_winner_and_the_board_orders_by_rating() {
    let mut r = Ranked::new();
    let (p, key) = r.paired();
    let picks = [Pick { ban: 0, picks: [0, 1, 2], reserve: None }; 2];
    for s in 0..2 {
        r.commit(&p[s], &key, s, &picks[s]).unwrap();
    }
    for s in 0..2 {
        let m = r.m(&key);
        let accounts = r.play(&p[s], &key);
        let heroes: Vec<Pubkey> = (0..2).flat_map(|i| m.bring[i][..3].iter().map(|b| hero_pda(b.hero_id))).collect();
        r.w.send_remaining(&p[s], &[], accounts, &heroes, instruction::RevealPick { pick: picks[s], salt: salt(0, s) }).unwrap();
    }
    while r.m(&key).phase != Phase::Finished {
        let m = r.m(&key);
        if m.phase == Phase::Replace {
            let side = (0..2).find(|&s| arena::active(&m.field, s).hp == 0).unwrap();
            let slot = (0..3).find(|&i| arena::can_switch(&m.field, side, i)).unwrap();
            let accounts = r.play(&p[side], &key);
            r.w.send(&p[side], accounts, instruction::ChooseReplacement { slot_index: slot }).unwrap();
            continue;
        }
        let acts = [policy(&m, 0), policy(&m, 1)];
        for s in 0..2 {
            r.commit(&p[s], &key, s, &acts[s]).unwrap();
        }
        for s in 0..2 {
            let round = m.round;
            let accounts = r.play(&p[s], &key);
            r.w.send(&p[s], accounts, instruction::RevealTurn { action: acts[s], salt: salt(round, s) }).unwrap();
        }
        r.w.warp(1);
    }
    let w = r.m(&key).winner.expect("a decisive match");
    r.rate(&key).unwrap();
    let (win, lose) = (p[w as usize].pubkey(), p[1 - w as usize].pubkey());
    assert_eq!((r.profile(&win).rating, r.profile(&lose).rating), (1_020, 980));
    r.close(&key).unwrap();

    // Two more players and one more rated match: the board stays sorted and matches every profile.
    let (q, key2) = r.paired();
    r.forfeit(&q, &key2, 0);
    r.edit::<RankedProfile>(&profile_pda(&q[1].pubkey()), |x| x.games = 30);
    r.rate(&key2).unwrap();
    let board = r.board();
    assert_eq!(board.len(), 4);
    assert!(board.windows(2).all(|x| x[0].1 >= x[1].1), "{board:?}");
    for (player, rating) in &board {
        assert_eq!(r.profile(player).rating, *rating);
    }
    assert_eq!(board[0], (win, 1_020));
    assert_eq!(board[1..3], [(q[1].pubkey(), 1_005), (q[0].pubkey(), 995)], "a provisional loser gives an established winner only half K");
    assert_eq!(board[3], (lose, 980));
}

#[test]
fn decay_is_lazy_charged_once_per_week_and_floored() {
    let mut r = Ranked::new();
    let (p, key, chars) = r.paired_with_chars();
    r.forfeit(&p, &key, 1);
    r.rate(&key).unwrap();
    r.close(&key).unwrap();
    let a = p[0].pubkey();
    let board = r.board();
    r.edit::<RankedProfile>(&profile_pda(&a), |x| x.rating = 1_250);
    r.join(&p[0], &chars[0], 4).unwrap();
    assert_eq!(r.profile(&a).rating, 1_250, "no idle week yet");
    r.leave(&p[0], &a, &chars[0], 4).unwrap();
    set_ts(&mut r, T0 + 3 * 7 * DAY + 1);
    r.join(&p[0], &chars[0], 4).unwrap();
    assert_eq!(r.profile(&a).rating, 1_200, "two weeks after the first: -50");
    r.leave(&p[0], &a, &chars[0], 4).unwrap();
    r.join(&p[0], &chars[0], 4).unwrap();
    assert_eq!(r.profile(&a).rating, 1_200, "the same weeks are not charged twice");
    r.leave(&p[0], &a, &chars[0], 4).unwrap();
    set_ts(&mut r, T0 + 4 * 7 * DAY + 1);
    r.join(&p[0], &chars[0], 3).unwrap();
    assert_eq!(r.profile(&a).rating, 1_180, "floored at 1,180");
    assert_eq!(r.board(), board, "decay is never written to the board; the payout applies it at end_ts");
}

#[test]
fn leaving_the_queue_unlocks_and_strangers_wait_for_expiry() {
    let mut r = Ranked::new();
    let (a, ca) = r.player(BRING);
    r.join(&a, &ca, 2).unwrap();
    let stranger = r.w.wallet();
    assert_error(r.leave(&stranger, &a.pubkey(), &ca, 2), E::NotYourEntry);
    r.leave(&a, &a.pubkey(), &ca, 2).unwrap();
    assert!(!r.w.character(&ca[0]).in_battle && !r.profile(&a.pubkey()).queued);

    r.join(&a, &ca, 2).unwrap();
    r.w.warp(EXPIRE_SLOTS + 1);
    r.leave(&stranger, &a.pubkey(), &ca, 2).unwrap();
    assert!(!r.w.character(&ca[0]).in_battle);
    assert_error(r.leave(&a, &a.pubkey(), &ca, 2), E::NotQueued);
}

fn set_ts(r: &mut Ranked, ts: i64) {
    let mut clock = r.w.svm.get_sysvar::<anchor_lang::prelude::Clock>();
    clock.unix_timestamp = ts;
    r.w.svm.set_sysvar(&clock);
}

const GRACE_END: i64 = T0 + 56 * DAY + 3_600;

#[test]
fn a_match_finished_inside_the_grace_rates_normally_until_the_grace_ends() {
    let mut r = Ranked::new();
    let (p, key) = r.paired();
    set_ts(&mut r, GRACE_END);
    r.forfeit(&p, &key, 1);
    r.rate(&key).unwrap();
    assert_eq!((r.profile(&p[0].pubkey()).rating, r.profile(&p[1].pubkey()).rating), (1_020, 980));
    let (c, cc) = r.player(BRING);
    assert_error(r.join(&c, &cc, 2), E::SeasonClosed);
}

/// codex H2 (review 2): `rate_match` stayed open forever, so a payout called right after the grace
/// paid a board that an unrated match would have changed, and rating afterwards could not undo it.
/// After the grace the board is final: rating is refused, and the match closes unrated.
#[test]
fn after_the_grace_a_match_is_closed_unrated_and_the_board_is_final() {
    let mut r = Ranked::new();
    let (p, key, chars) = r.paired_with_chars();
    set_ts(&mut r, T0 + 56 * DAY);
    r.forfeit(&p, &key, 1);
    assert_error(r.close(&key), E::NotRated);
    set_ts(&mut r, GRACE_END + 1);
    let board = r.board();
    assert_error(r.rate(&key), E::SeasonFinal);
    assert_eq!(r.board(), board);
    assert_eq!(r.profile(&p[0].pubkey()).rating, 1_000);
    r.close(&key).unwrap();
    assert!(chars.iter().flatten().all(|c| !r.w.character(c).in_battle), "the brought Characters unlock");
}

/// opus M1: `create_match` accepted the next ranked nonce, so a player could squat their own next
/// ranked Match PDA and make every pairing that seeds from it fail.
#[test]
fn opus_a_direct_match_must_not_squat_the_next_ranked_match_pda() {
    let mut r = Ranked::new();
    let (a, ca) = r.player(BRING);
    let (b, cb) = r.player(BRING_B);
    let decoy = r.w.wallet();
    let squat: Vec<Pubkey> = [102u16, 202, 302].iter().map(|&h| r.w.grant_character(&b.pubkey(), h)).collect();
    let nonce = u64::from_le_bytes(r.profile(&b.pubkey()).match_seed());
    let key = pda(&[b"match", b.pubkey().as_ref(), &nonce.to_le_bytes()]);
    r.w.register(&b).unwrap();
    let accounts = create_match_accounts(&b.pubkey(), key);
    let data = instruction::CreateMatch { nonce, opponent: decoy.pubkey(), session: Pubkey::default(), stake: STAKE };
    assert_error(r.w.send_remaining(&b, &[], accounts, &squat, data), E::RankedNonce);
    r.join(&a, &ca, 2).unwrap();
    r.w.warp(1);
    let res = r.join(&b, &cb, 2);
    assert!(res.is_ok(), "pairing blocked by the squatted ranked match PDA: {:?}", res.err().map(|e| e.err));
}

/// opus M1, season rollover: profile nonces restart each season, so a ranked match left unclosed in
/// one season sat on the PDA the next season's first match needs. The season is part of the seed.
#[test]
fn ranked_match_seeds_differ_across_seasons() {
    let mut r = Ranked::new();
    let (a, _) = r.player(BRING);
    let now = r.profile(&a.pubkey());
    let next = RankedProfile { season: now.season + 1, ..now.clone() };
    assert_ne!(now.match_seed(), next.match_seed());
}

// ---------- season rewards ----------

fn pay_rewards(r: &mut Ranked, to: &[Pubkey]) -> TransactionResult {
    pay_season(r, SEASON, to)
}

fn pay_season(r: &mut Ranked, id: u16, to: &[Pubkey]) -> TransactionResult {
    let accounts = accounts::PaySeasonRewards {
        config: config_pda(),
        season: pda(&[b"season", &id.to_le_bytes()]),
        leaderboard: pda(&[b"leaderboard", &id.to_le_bytes()]),
        next_season: pda(&[b"season", &(id + 1).to_le_bytes()]),
        season_vault: season_vault(),
        token_program: anchor_spl::token::ID,
    };
    let anyone = r.w.wallet();
    r.w.send_remaining(&anyone, &[], accounts, to, instruction::PaySeasonRewards {})
}

/// The season vault pays the leaderboard by rank (15%, 10%, ... of the vault), once, after the season.
#[test]
fn season_rewards_pay_the_leaderboard_by_rank_once() {
    let mut r = Ranked::new();
    let (p, monos) = rated_pair_and_funded_vault(&mut r);

    assert_error(pay_rewards(&mut r, &monos), E::SeasonNotOver);
    set_ts(&mut r, T0 + 56 * DAY + 3_601);
    assert_error(pay_rewards(&mut r, &[monos[1], monos[0]]), E::WrongRewardAccount);
    assert_error(pay_rewards(&mut r, &monos[..1]), E::WrongRewardAccount);
    pay_rewards(&mut r, &monos).unwrap();
    assert_eq!((r.w.mono(&p[0].pubkey()), r.w.mono(&p[1].pubkey())), (GRANT + 15 * UNIT, GRANT + 10 * UNIT));
    assert_eq!(r.w.season_mono(), 75 * UNIT);
    assert_error(pay_rewards(&mut r, &monos), E::AlreadyPaid);
}

/// Two rated players registered for MONO, and 100 MONO in the season vault.
fn rated_pair_and_funded_vault(r: &mut Ranked) -> ([Keypair; 2], [Pubkey; 2]) {
    let (p, key) = r.paired();
    r.forfeit(&p, &key, 1);
    r.rate(&key).unwrap();
    for k in &p {
        r.w.register(k).unwrap();
    }
    let funder = r.w.player(0);
    litesvm_token::Transfer::new(&mut r.w.svm, &funder, &mono_mint(), &season_vault(), 100 * UNIT).send().unwrap();
    let monos = [ata(&p[0].pubkey(), &mono_mint()), ata(&p[1].pubkey(), &mono_mint())];
    (p, monos)
}

/// codex H1 (review 2): every season pays from one vault, so an unpaid old season could be paid late
/// out of later seasons' fees. A season pays only until the next season ends; then its share stays.
#[test]
fn an_unpaid_season_can_no_longer_pay_once_the_next_season_ends() {
    const END: i64 = T0 + 56 * DAY;
    for (at, pays) in [(END + 7 * DAY - 1, true), (END + 7 * DAY, false)] {
        let mut r = Ranked::new();
        let (_, monos) = rated_pair_and_funded_vault(&mut r);
        r.create_season_at(SEASON + 1, END, END + 7 * DAY);
        set_ts(&mut r, at);
        if pays {
            pay_rewards(&mut r, &monos).unwrap();
            assert_eq!(r.w.season_mono(), 75 * UNIT);
        } else {
            assert_error(pay_rewards(&mut r, &monos), E::SeasonExpired);
            assert_eq!(r.w.season_mono(), 100 * UNIT, "the share stays in the vault for the next season");
        }
    }
}

/// codex M3 (review 2): the payout trusted stored ratings, and decay landed only on whoever a caller
/// touched, so a rival could be decayed selectively after the season. The payout decays every row to
/// `end_ts`, however late it runs.
#[test]
fn the_payout_ranks_by_ratings_decayed_to_the_season_end() {
    const END: i64 = T0 + 56 * DAY;
    let mut r = Ranked::new();
    let (p, monos) = rated_pair_and_funded_vault(&mut r);
    let (idle, active) = (p[0].pubkey(), p[1].pubkey());
    r.edit::<Leaderboard>(&board_pda(), |lb| {
        lb.rows = vec![
            Row { player: idle, rating: 1_800, last_played_ts: END - 21 * DAY - 1 },
            Row { player: active, rating: 1_790, last_played_ts: END - DAY },
        ]
    });
    set_ts(&mut r, END + 30 * DAY);
    assert_error(pay_rewards(&mut r, &monos), E::WrongRewardAccount);
    pay_rewards(&mut r, &[monos[1], monos[0]]).unwrap();
    assert_eq!((r.w.mono(&active), r.w.mono(&idle)), (GRANT + 15 * UNIT, GRANT + 10 * UNIT), "1,790 beats 1,800 - 50");
}
