//! Ranked rules as pure functions: buckets, deterministic pairing, the leaderboard and settlement.
//! docs/DESIGN-v4-arena.md section 2.
use anchor_lang::prelude::Pubkey;

use crate::rating::{self, apply, delta, k_factor};
use crate::state::{short, QEntry, Row, LEADERBOARD_ROWS};

pub const BUCKETS: u8 = 6;
/// A neighbour-bucket pair needs one side to have waited this long (~2 min).
pub const WIDEN_SLOTS: u64 = 300;
/// A queue entry older than this can't be paired, and anyone may remove it.
pub const EXPIRE_SLOTS: u64 = 1_500;
/// A match that finishes after `season.end_ts + SEASON_GRACE` settles as a no-contest (K = 0).
pub const SEASON_GRACE: i64 = 3_600;
/// Ranked match nonces have the top bit set, which `create_match` refuses for direct matches.
pub const RANKED_NONCE: u64 = 1 << 63;
/// A profile's ranked match counter stays below this, so it never reaches the season bits.
pub const MATCH_COUNTER_LIMIT: u64 = 1 << 40;

/// The nonce of a profile's `n`th ranked match in `season`. The season is in it because profile
/// counters restart each season, and an unclosed match from last season must not hold the PDA.
pub fn match_nonce(season: u16, n: u64) -> u64 {
    RANKED_NONCE | u64::from(season) << 40 | n
}

pub fn bucket(r: u16) -> u8 {
    (r.saturating_sub(800) / 100).min(u16::from(BUCKETS - 1)) as u8
}

pub fn expired(e: &QEntry, now: u64) -> bool {
    now > e.since_slot.saturating_add(EXPIRE_SLOTS)
}

fn eligible(a: &QEntry, b: &QEntry) -> bool {
    a.player != b.player && !a.recent.contains(&short(&b.player)) && !b.recent.contains(&short(&a.player))
}

/// Indices oldest first; ties keep queue order.
fn by_age(q: &[QEntry], now: u64) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..q.len()).filter(|&i| !expired(&q[i], now)).collect();
    idx.sort_by_key(|&i| q[i].since_slot);
    idx
}

/// The entry `e` must be paired with, as `(pool, index)` into `pools` = [its own bucket, the bucket
/// below, the bucket above]: the oldest live eligible entry of its own bucket, else the oldest live
/// eligible neighbour once either side has waited `WIDEN_SLOTS`. Ties keep pool then queue order.
/// Pure, so any client computes the same answer and nobody picks their opponent.
pub fn partner(e: &QEntry, pools: [&[QEntry]; 3], now: u64) -> Option<(usize, usize)> {
    let live = |p: usize| by_age(pools[p], now).into_iter().map(move |i| (p, i));
    if let Some(own) = live(0).find(|&(p, i)| eligible(e, &pools[p][i])) {
        return Some(own);
    }
    let waited = |x: &QEntry| now.saturating_sub(x.since_slot) > WIDEN_SLOTS;
    let mut near: Vec<(usize, usize)> = live(1).chain(live(2)).collect();
    near.sort_by_key(|&(p, i)| pools[p][i].since_slot);
    near.into_iter().find(|&(p, i)| eligible(e, &pools[p][i]) && (waited(e) || waited(&pools[p][i])))
}

/// The pair `pair_queue` must form: the oldest entry of the own bucket (`pools[0]`) that has a
/// `partner`, with that partner.
pub fn choose_pair(pools: [&[QEntry]; 3], now: u64) -> Option<(usize, (usize, usize))> {
    by_age(pools[0], now).into_iter().find_map(|a| partner(&pools[0][a], pools, now).map(|b| (a, b)))
}

/// Writes a player's row into the top-N board. A player already on it moves; a new one enters if the
/// board has room or beats the lowest row, which then drops off. Highest first; a tie keeps the row
/// that got there first above.
pub fn upsert(rows: &mut Vec<Row>, row: Row) {
    rows.retain(|r| r.player != row.player);
    if rows.len() == LEADERBOARD_ROWS {
        if row.rating <= rows[LEADERBOARD_ROWS - 1].rating {
            return;
        }
        rows.pop();
    }
    let at = rows.iter().position(|r| r.rating < row.rating).unwrap_or(rows.len());
    rows.insert(at, row);
}

/// The board as it stood at `cutoff` (a season's `end_ts`): each row decayed for its idle weeks up to
/// `cutoff`, highest first, a tie keeping board order. Depends only on the rows and `cutoff`, so
/// nobody can reorder it by choosing when or whom to decay.
pub fn standings(rows: &[Row], cutoff: i64) -> Vec<(Pubkey, u16)> {
    let mut s: Vec<(Pubkey, u16)> =
        rows.iter().map(|r| (r.player, rating::decay(r.rating, cutoff.saturating_sub(r.last_played_ts)))).collect();
    s.sort_by_key(|r| std::cmp::Reverse(r.1));
    s
}

/// One side going into settlement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    pub rating: u16,
    pub games: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settled {
    pub k: [u16; 2],
    pub delta: [i16; 2],
    pub after: [u16; 2],
}

/// Elo for a finished match. `winner` None is a draw; `no_contest` (a repeat opponent, or finished
/// after the season's grace) sets K = 0. One K per match, the smaller of the two sides' (so a
/// provisional player facing an established one rates at the established K, 20), gives one delta:
/// side 0 gains what side 1 loses. The delta is clamped
/// so neither rating leaves 0..=u16::MAX, which keeps the match zero-sum at the bounds too. When
/// exactly one side is provisional, a result that would raise the established side re-settles at
/// half K (still zero-sum), so free new accounts can't pump an established one.
pub fn settle(sides: [Side; 2], winner: Option<u8>, no_contest: bool) -> Settled {
    let score = match winner {
        None => rating::DRAW,
        Some(0) => rating::WIN,
        Some(_) => rating::LOSS,
    };
    let mut k = if no_contest { 0 } else { k_factor(sides[0].games).min(k_factor(sides[1].games)) };
    let [a, b] = sides.map(|s| i32::from(s.rating));
    let max = i32::from(u16::MAX);
    let d_at = |k| i32::from(delta(sides[0].rating, sides[1].rating, score, k)).clamp((-a).max(b - max), (max - a).min(b)) as i16;
    let mut d = d_at(k);
    let provisional = sides.map(|s| s.games < rating::PROVISIONAL_GAMES);
    let lifts_established = match provisional {
        [false, true] => d > 0,
        [true, false] => d < 0,
        _ => false,
    };
    if lifts_established {
        k /= 2;
        d = d_at(k);
    }
    Settled { k: [k; 2], delta: [d, -d], after: [apply(sides[0].rating, d), apply(sides[1].rating, -d)] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(b: u8) -> Pubkey {
        Pubkey::new_from_array([b; 32])
    }
    fn row(p: u8, rating: u16) -> Row {
        Row { player: key(p), rating, last_played_ts: 0 }
    }
    fn entry(p: u8, since: u64, recent: &[u8]) -> QEntry {
        let mut e = QEntry { player: key(p), since_slot: since, ..QEntry::default() };
        for (i, r) in recent.iter().enumerate() {
            e.recent[i] = short(&key(*r));
        }
        e
    }

    #[test]
    fn buckets_are_hundreds_from_800_capped_at_5() {
        assert_eq!([0, 799, 800, 899, 900, 1_000, 1_299, 1_300, 9_000].map(bucket), [0, 0, 0, 0, 1, 2, 4, 5, 5]);
    }

    #[test]
    fn pairs_the_two_oldest_eligible_in_the_own_bucket() {
        let q = [entry(1, 30, &[]), entry(2, 10, &[]), entry(3, 20, &[])];
        assert_eq!(choose_pair([&q, &[], &[]], 100), Some((1, (0, 2))), "2 (slot 10) with 3 (slot 20)");
    }

    #[test]
    fn recent_opponents_are_skipped_both_ways() {
        let q = [entry(1, 10, &[2]), entry(2, 20, &[]), entry(3, 30, &[])];
        assert_eq!(choose_pair([&q, &[], &[]], 100), Some((0, (0, 2))));
        let q = [entry(1, 10, &[]), entry(2, 20, &[1])];
        assert_eq!(choose_pair([&q, &[], &[]], 100), None, "2 played 1 recently");
    }

    #[test]
    fn the_neighbour_bucket_opens_after_the_wait_and_expired_entries_never_pair() {
        let own = [entry(1, 1_000, &[])];
        let other = [entry(2, 1_000, &[])];
        assert_eq!(choose_pair([&own, &[], &other], 1_000 + WIDEN_SLOTS), None, "nobody has waited long enough");
        assert_eq!(choose_pair([&own, &[], &other], 1_001 + WIDEN_SLOTS), Some((0, (2, 0))));
        let below = [entry(4, 990, &[])];
        assert_eq!(choose_pair([&own, &below, &other], 1_001 + WIDEN_SLOTS), Some((0, (1, 0))), "the older neighbour, either side");
        let own = [entry(1, 0, &[]), entry(3, 10, &[])];
        assert_eq!(choose_pair([&own, &[], &[]], EXPIRE_SLOTS + 5), None, "1 expired, 3 is alone");
        assert_eq!(choose_pair([&own, &[], &[]], EXPIRE_SLOTS), Some((0, (0, 1))));
    }

    #[test]
    fn a_joiner_takes_the_oldest_eligible_entry_of_its_own_bucket_first() {
        let joiner = entry(9, 2_000, &[1]);
        let own = [entry(1, 10, &[]), entry(2, 30, &[]), entry(3, 20, &[])];
        let below = [entry(4, 0, &[])];
        assert_eq!(partner(&joiner, [&own, &below, &[]], 1_000), Some((0, 2)), "1 is a recent opponent; 3 is older than 2");
        assert_eq!(partner(&joiner, [&[], &below, &[]], 1_000), Some((1, 0)), "4 has waited past WIDEN_SLOTS");
        assert_eq!(partner(&joiner, [&[], &below, &[]], 250), None, "neither side has waited");
    }

    #[test]
    fn the_leaderboard_stays_sorted_moves_players_and_drops_the_lowest() {
        let mut rows = vec![];
        upsert(&mut rows, row(1, 1_000));
        upsert(&mut rows, row(2, 1_020));
        upsert(&mut rows, row(3, 1_000));
        assert_eq!(rows[..3].iter().map(|r| r.player).collect::<Vec<_>>(), [key(2), key(1), key(3)], "tie keeps the earlier row above");
        upsert(&mut rows, row(1, 1_050));
        upsert(&mut rows, row(2, 990));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[..3].iter().map(|r| (r.player, r.rating)).collect::<Vec<_>>(), [(key(1), 1_050), (key(3), 1_000), (key(2), 990)]);

        for i in 0..LEADERBOARD_ROWS as u8 {
            upsert(&mut rows, row(100 + i, 2_000 + u16::from(i)));
        }
        assert_eq!(rows.len(), LEADERBOARD_ROWS);
        assert!(rows.windows(2).all(|w| w[0].rating >= w[1].rating));
        upsert(&mut rows, row(9, 1_500));
        assert!(!rows.iter().any(|r| r.player == key(9)), "below a full board stays off");
        upsert(&mut rows, row(9, 3_000));
        assert_eq!((rows[0].player, rows.len()), (key(9), LEADERBOARD_ROWS));
        assert!(!rows.iter().any(|r| r.player == key(100)), "the lowest row dropped off");
    }

    /// codex M3 (review 2): a caller who decayed only a rival after the season reordered the payout.
    /// Standings decay every row to the cutoff, whoever touched what.
    #[test]
    fn standings_decay_every_row_to_the_cutoff() {
        const WEEK: i64 = 7 * 86_400;
        const DAY_SECS: i64 = 86_400;
        let end = 10 * WEEK;
        let idle = Row { last_played_ts: end - 3 * WEEK - 1, ..row(1, 1_800) };
        let active = Row { last_played_ts: end - DAY_SECS, ..row(2, 1_790) };
        let low = Row { last_played_ts: 0, ..row(3, 1_100) };
        assert_eq!(standings(&[idle, active, low], end), [(key(2), 1_790), (key(1), 1_750), (key(3), 1_100)]);
    }

    /// codex M3: independent K factors minted rating (+20 / -10) between a provisional and an
    /// established player. Every settlement must be zero-sum, whatever the K and the bounds.
    #[test]
    fn rating_deltas_always_sum_to_zero() {
        let s = |rating, games| Side { rating, games };
        for ra in [0u16, 5, 990, 1_000, 1_310, 1_420, 2_500, u16::MAX - 3, u16::MAX] {
            for rb in [0u16, 7, 1_000, 1_100, 1_800, u16::MAX - 1] {
                for (ga, gb) in [(0, 0), (0, 25), (25, 0), (30, 30), (9, 10)] {
                    for winner in [Some(0), Some(1), None] {
                        let r = settle([s(ra, ga), s(rb, gb)], winner, false);
                        assert_eq!(r.delta[0] + r.delta[1], 0, "{ra}/{ga} vs {rb}/{gb}, winner {winner:?}: {r:?}");
                        assert_eq!(i32::from(r.after[0]) + i32::from(r.after[1]), i32::from(ra) + i32::from(rb), "{r:?}");
                    }
                }
            }
        }
    }

    /// opus L2: free provisional accounts could feed an established account rating. Against a
    /// provisional opponent an established player gains at half K, so the pump is halved, not zeroed.
    #[test]
    fn a_provisional_opponent_lifts_an_established_rating_at_half_k() {
        let s = |rating, games| Side { rating, games };
        let (est, new) = (s(1_000, 25), s(1_000, 0));
        let r = settle([est, new], Some(0), false);
        assert_eq!((r.k, r.delta), ([10, 10], [5, -5]), "the established winner gains at half K");
        let r = settle([new, est], Some(1), false);
        assert_eq!((r.k, r.delta), ([10, 10], [-5, 5]), "either side order");
        let r = settle([est, new], Some(1), false);
        assert_eq!((r.k, r.delta), ([20, 20], [-10, 10]), "the provisional winner gains at the established K");
        let r = settle([new, est], Some(0), false);
        assert_eq!((r.k, r.delta), ([20, 20], [10, -10]), "either side order");
        let r = settle([s(1_000, 25), s(1_100, 0)], None, false);
        assert_eq!((r.k, r.delta), ([10, 10], [1, -1]), "a draw that lifts the lower-rated established side, at half K");
        let r = settle([s(1_100, 25), s(1_000, 0)], None, false);
        assert_eq!((r.k, r.delta), ([20, 20], [-3, 3]), "a draw that costs the established side");
        let r = settle([s(1_000, 25), s(1_000, 30)], Some(0), false);
        assert_eq!(r.delta, [10, -10], "two established sides rate as before");
    }

    #[test]
    fn settlement_uses_one_k_per_match() {
        let s = |rating, games| Side { rating, games };
        let r = settle([s(1_420, 30), s(1_310, 30)], Some(0), false);
        assert_eq!((r.k, r.delta, r.after), ([20, 20], [7, -7], [1_427, 1_303]));
        let r = settle([s(1_000, 0), s(1_000, 0)], Some(1), false);
        assert_eq!((r.k, r.delta), ([40, 40], [-20, 20]));
        let r = settle([s(1_000, 0), s(1_000, 25)], Some(0), false);
        assert_eq!((r.k, r.delta), ([20, 20], [10, -10]), "an established side sets the match K");
        let r = settle([s(1_000, 0), s(1_100, 0)], Some(0), true);
        assert_eq!((r.k, r.delta, r.after), ([0, 0], [0, 0], [1_000, 1_100]));
    }
}
