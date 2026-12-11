//! Pure pull math: which tier a roll lands on, and the stats a revealed character gets.
use crate::constants::{StatRange, BPS, STAT_RANGES};
use crate::state::{Stats, Tier};

/// The roll in `0..10_000` bps, from `value[0..8]`.
pub fn roll_bps(value: &[u8; 32]) -> u16 {
    (word(value, 0) % BPS) as u16
}

/// Tier bands are cumulative in tier order: with 70/20/8/2 odds, 0..=6_999 is Common and 9_800..=9_999 Legendary.
fn landed(tiers: &[Tier; 4], roll: u16) -> usize {
    let mut upper = 0u32;
    for (i, t) in tiers.iter().enumerate() {
        upper += t.odds_bps as u32;
        if (roll as u32) < upper {
            return i;
        }
    }
    tiers.len() - 1
}

/// The landed tier if it has stock, else the nearest lower tier with stock, else the nearest higher one.
pub fn award(tiers: &[Tier; 4], roll: u16) -> Option<usize> {
    let at = landed(tiers, roll);
    (0..=at)
        .rev()
        .chain(at + 1..tiers.len())
        .find(|&i| tiers[i].minted < tiers[i].supply)
}

/// Stats for the awarded tier: hp, atk and def from `value[8..32]`, spd from a hash of the whole value.
pub fn roll_stats(tier: usize, value: &[u8; 32]) -> Stats {
    let StatRange { hp, atk, def, spd } = &STAT_RANGES[tier];
    let mixed = splitmix(word(value, 0) ^ word(value, 8) ^ word(value, 16) ^ word(value, 24));
    Stats {
        hp: uniform(word(value, 8), *hp),
        atk: uniform(word(value, 16), *atk),
        def: uniform(word(value, 24), *def),
        spd: uniform(mixed, *spd),
    }
}

fn word(value: &[u8; 32], at: usize) -> u64 {
    u64::from_le_bytes(value[at..at + 8].try_into().unwrap())
}

fn uniform(r: u64, (lo, hi): (u16, u16)) -> u16 {
    lo + (r % (hi - lo + 1) as u64) as u16
}

fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn banner(minted: [u32; 4]) -> [Tier; 4] {
        let odds = [7_000, 2_000, 800, 200];
        let supply = [700, 200, 80, 20];
        std::array::from_fn(|i| Tier { odds_bps: odds[i], supply: supply[i], minted: minted[i] })
    }

    #[test]
    fn rolls_land_in_cumulative_bands() {
        let b = banner([0; 4]);
        assert_eq!(award(&b, 0), Some(0));
        assert_eq!(award(&b, 6_999), Some(0));
        assert_eq!(award(&b, 7_000), Some(1));
        assert_eq!(award(&b, 8_500), Some(1));
        assert_eq!(award(&b, 9_799), Some(2));
        assert_eq!(award(&b, 9_800), Some(3));
        assert_eq!(award(&b, 9_999), Some(3));
    }

    #[test]
    fn sold_out_tier_falls_to_nearest_lower_then_higher() {
        assert_eq!(award(&banner([0, 0, 0, 20]), 9_999), Some(2));
        assert_eq!(award(&banner([700, 200, 0, 0]), 100), Some(2));
        assert_eq!(award(&banner([700, 200, 80, 20]), 5_000), None);
    }

    #[test]
    fn stats_stay_inside_their_tier_range() {
        for seed in 0u64..2_000 {
            let mut v = [0u8; 32];
            for (i, chunk) in v.chunks_mut(8).enumerate() {
                chunk.copy_from_slice(&splitmix(seed * 4 + i as u64).to_le_bytes());
            }
            for (tier, range) in STAT_RANGES.iter().enumerate() {
                assert!(range.contains(&roll_stats(tier, &v)));
            }
        }
    }
}
