//! Integer Elo, table-driven (docs/DESIGN-v4-arena.md section 2).

/// E(d) for the lower-rated side in bps, d = |ra − rb| in steps of 50, linearly interpolated; d ≥ 800 → 99.
pub const ELO_E: [u16; 17] = [5000, 4285, 3599, 2966, 2403, 1917, 1510, 1177, 909, 698, 532, 405, 307, 232, 175, 132, 99];
pub const START: u16 = 1_000;
pub const WIN: u16 = 10_000;
pub const DRAW: u16 = 5_000;
pub const LOSS: u16 = 0;

pub fn expected_bps(me: u16, opp: u16) -> u16 {
    let d = me.abs_diff(opp);
    let i = usize::from(d / 50);
    let lower = if i >= ELO_E.len() - 1 {
        ELO_E[ELO_E.len() - 1]
    } else {
        let (a, b) = (ELO_E[i], ELO_E[i + 1]);
        a - (a - b) * (d % 50) / 50
    };
    if me <= opp {
        lower
    } else {
        10_000 - lower
    }
}

pub const PROVISIONAL_GAMES: u16 = 10;

/// K = 40 while provisional (fewer than 10 games), else 20.
pub fn k_factor(games: u16) -> u16 {
    if games < PROVISIONAL_GAMES {
        40
    } else {
        20
    }
}

/// k · (score − E) / 10_000, rounded half away from zero.
pub fn delta(me: u16, opp: u16, score_bps: u16, k: u16) -> i16 {
    let num = i32::from(k) * (i32::from(score_bps) - i32::from(expected_bps(me, opp)));
    let q = (num.abs() + 5_000) / 10_000;
    (q * num.signum()) as i16
}

pub fn apply(rating: u16, d: i16) -> u16 {
    rating.saturating_add_signed(d)
}

/// Season soft reset: halfway back to the start.
pub fn soft_reset(r: u16) -> u16 {
    ((i32::from(START) + (i32::from(r) - i32::from(START)) / 2).max(0)) as u16
}

const WEEK: i64 = 7 * 86_400;
const DECAY_FLOOR: u16 = 1_180;

/// Full idle weeks after the first: the weeks decay charges for.
pub fn idle_weeks(idle_secs: i64) -> u16 {
    if idle_secs <= WEEK {
        return 0;
    }
    ((idle_secs - WEEK) / WEEK).min(i64::from(u16::MAX / 25)) as u16
}

/// At ≥ 1,180: 25 per week, floored at 1,180.
pub fn decay_weeks(r: u16, weeks: u16) -> u16 {
    if r < DECAY_FLOOR {
        return r;
    }
    r.saturating_sub(weeks.min(u16::MAX / 25) * 25).max(DECAY_FLOOR)
}

/// At ≥ 1,180: every full idle week after the first costs 25, floored at 1,180.
pub fn decay(r: u16, idle_secs: i64) -> u16 {
    decay_weeks(r, idle_weeks(idle_secs))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Tier {
    Bronze,
    Silver,
    Gold,
    Platinum,
    Diamond,
    Master,
}

pub fn tier(r: u16) -> Tier {
    match r {
        0..=924 => Tier::Bronze,
        925..=1_014 => Tier::Silver,
        1_015..=1_099 => Tier::Gold,
        1_100..=1_179 => Tier::Platinum,
        1_180..=1_299 => Tier::Diamond,
        _ => Tier::Master,
    }
}

pub fn tier_from(n: u8) -> Tier {
    [Tier::Bronze, Tier::Silver, Tier::Gold, Tier::Platinum, Tier::Diamond, Tier::Master][usize::from(n).min(5)]
}

/// Lowest rating of a tier.
pub fn tier_floor(t: Tier) -> u16 {
    match t {
        Tier::Bronze => 0,
        Tier::Silver => 925,
        Tier::Gold => 1_015,
        Tier::Platinum => 1_100,
        Tier::Diamond => 1_180,
        Tier::Master => 1_300,
    }
}

/// Displayed-tier shield: a tier rises the moment the rating crosses its floor
/// and falls only once the rating is 25 below the held tier's floor.
pub fn held_tier(held: Tier, r: u16) -> Tier {
    let t = tier(r);
    if t >= held || r + SHIELD < tier_floor(held) {
        t
    } else {
        held
    }
}

const SHIELD: u16 = 25;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worked_example_plus_seven_minus_seven() {
        assert_eq!(expected_bps(1_310, 1_420), 3_473);
        assert_eq!(expected_bps(1_420, 1_310), 6_527);
        assert_eq!(delta(1_420, 1_310, WIN, 20), 7);
        assert_eq!(delta(1_310, 1_420, LOSS, 20), -7);
        assert_eq!((tier(1_420), tier(1_310)), (Tier::Master, Tier::Master));
    }

    #[test]
    fn table_ends_and_symmetry() {
        assert_eq!(expected_bps(1_000, 1_000), 5_000);
        assert_eq!(expected_bps(1_000, 1_050), 4_285);
        assert_eq!(expected_bps(1_000, 1_800), 99);
        assert_eq!(expected_bps(1_000, 3_000), 99);
        assert_eq!(expected_bps(3_000, 1_000), 9_901);
        assert_eq!(delta(1_000, 1_000, DRAW, 40), 0);
        assert_eq!(delta(1_000, 1_000, WIN, 40), 20);
        assert_eq!((k_factor(9), k_factor(10)), (40, 20));
    }

    #[test]
    fn equal_k_is_zero_sum() {
        for a in (0..3_000u16).step_by(37) {
            for b in (0..3_000u16).step_by(53) {
                for (s, t) in [(WIN, LOSS), (DRAW, DRAW), (LOSS, WIN)] {
                    for k in [20, 40] {
                        assert_eq!(delta(a, b, s, k) + delta(b, a, t, k), 0, "{a} {b} {s}");
                    }
                }
            }
        }
    }

    #[test]
    fn reset_decay_and_tiers() {
        assert_eq!((soft_reset(1_420), soft_reset(800), soft_reset(1_000)), (1_210, 900, 1_000));
        assert_eq!(decay(1_400, WEEK), 1_400);
        assert_eq!(decay(1_400, 2 * WEEK), 1_375);
        assert_eq!(decay(1_400, 3 * WEEK + 5), 1_350);
        assert_eq!(decay(1_200, 10 * WEEK), 1_180);
        assert_eq!(decay(1_179, 10 * WEEK), 1_179);
        assert_eq!(apply(5, -20), 0);
        assert_eq!([924, 925, 1_014, 1_015, 1_099, 1_100, 1_179, 1_180, 1_299, 1_300].map(tier), [
            Tier::Bronze,
            Tier::Silver,
            Tier::Silver,
            Tier::Gold,
            Tier::Gold,
            Tier::Platinum,
            Tier::Platinum,
            Tier::Diamond,
            Tier::Diamond,
            Tier::Master
        ]);
    }

    #[test]
    fn shield_rises_at_once_falls_25_below() {
        assert_eq!(held_tier(Tier::Gold, 1_100), Tier::Platinum);
        assert_eq!(held_tier(Tier::Platinum, 1_099), Tier::Platinum);
        assert_eq!(held_tier(Tier::Platinum, 1_075), Tier::Platinum);
        assert_eq!(held_tier(Tier::Platinum, 1_074), Tier::Gold);
        assert_eq!(held_tier(Tier::Bronze, 0), Tier::Bronze);
        // a big drop lands on the real tier, not one step down
        assert_eq!(held_tier(Tier::Master, 1_000), Tier::Silver);
    }
}
