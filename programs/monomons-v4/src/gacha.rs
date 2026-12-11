//! v4 pulls: pity, 50/50 and the stock-weighted deck draw. See docs/DESIGN-v4.md section 3.
use solana_sha256_hasher::hashv;

use crate::types::*;

const THREE: u8 = 0;
const FOUR: u8 = 1;
const FIVE: u8 = 2;

/// One minted copy: which slot it came from and its serial within that hero.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Award {
    pub slot: usize,
    pub serial: u32,
}

fn rate(n: u8, base: u16, soft: u8, step: u16, hard: u8) -> u16 {
    if n >= hard {
        10_000
    } else if n >= soft {
        let ramp = step as u32 * (n - soft + 1) as u32;
        (base as u32 + ramp).min(10_000) as u16
    } else {
        base
    }
}

/// 5★ probability in bps; `n` is the counter after incrementing for this pull.
pub fn five_rate_bps(n: u8) -> u16 {
    rate(n, BASE_FIVE_BPS, SOFT_FIVE, STEP_FIVE_BPS, HARD_FIVE)
}

/// 4★ probability in bps; `n` is the counter after incrementing for this pull.
pub fn four_rate_bps(n: u8) -> u16 {
    rate(n, BASE_FOUR_BPS, SOFT_FOUR, STEP_FOUR_BPS, HARD_FOUR)
}

/// Independent seed for sub-draw `i` of a multi-pull.
pub fn sub_seed(value: &[u8; 32], i: u8) -> [u8; 32] {
    hashv(&[value.as_slice(), &[i]]).to_bytes()
}

fn word(value: &[u8; 32], at: usize) -> u64 {
    u64::from_le_bytes(value[at..at + 8].try_into().unwrap())
}

fn left(s: &HeroSlot) -> u32 {
    s.supply.saturating_sub(s.minted)
}

fn stocked(slots: &[HeroSlot], rarity: u8) -> bool {
    slots.iter().any(|s| s.rarity == rarity && left(s) > 0)
}

/// Each remaining copy is one card: `r` picks a card among the slots passing `pred`.
fn pick(slots: &[HeroSlot], pred: impl Fn(&HeroSlot) -> bool, r: u64) -> Option<usize> {
    let total: u64 = slots.iter().filter(|s| pred(s)).map(|s| left(s) as u64).sum();
    if total == 0 {
        return None;
    }
    let mut at = r % total;
    for (i, s) in slots.iter().enumerate().filter(|(_, s)| pred(s)) {
        let l = left(s) as u64;
        if at < l {
            return Some(i);
        }
        at -= l;
    }
    None
}

/// One draw; mutates stock and pity. None only when the whole deck is empty.
pub fn draw(slots: &mut [HeroSlot], featured: Option<u16>, pity: &mut PityTrack, seed: &[u8; 32]) -> Option<Award> {
    let r_rarity = (word(seed, 0) % 10_000) as u32;
    let r_pick = word(seed, 8);
    let coin = word(seed, 16) & 1;
    let n5 = pity.since_five.saturating_add(1);
    let n4 = pity.since_four.saturating_add(1);
    let p5 = five_rate_bps(n5) as u32;
    let p4 = four_rate_bps(n4) as u32;
    let wanted = if r_rarity < p5 {
        FIVE
    } else if r_rarity < p5 + p4 {
        FOUR
    } else {
        THREE
    };

    let rarity = std::iter::once(wanted)
        .chain((THREE..wanted).rev())
        .chain(wanted + 1..=FIVE)
        .find(|&r| stocked(slots, r))?;

    let slot = match featured {
        Some(f) if rarity == FIVE => {
            let feat = |s: &HeroSlot| s.rarity == FIVE && s.hero_id == f && left(s) > 0;
            let other = |s: &HeroSlot| s.rarity == FIVE && s.hero_id != f && left(s) > 0;
            if pity.guaranteed || coin == 0 {
                pick(slots, feat, r_pick).or_else(|| pick(slots, other, r_pick))
            } else {
                pick(slots, other, r_pick).or_else(|| pick(slots, feat, r_pick))
            }
        }
        _ => pick(slots, |s| s.rarity == rarity && left(s) > 0, r_pick),
    }?;

    slots[slot].minted = slots[slot].minted.saturating_add(1);
    let serial = slots[slot].minted;

    match slots[slot].rarity {
        FIVE => {
            pity.since_five = 0;
            pity.since_four = 0;
            pity.guaranteed = featured.is_some() && Some(slots[slot].hero_id) != featured;
        }
        FOUR => {
            pity.since_five = n5.min(HARD_FIVE);
            pity.since_four = 0;
        }
        _ => {
            pity.since_five = n5.min(HARD_FIVE);
            pity.since_four = n4.min(HARD_FOUR);
        }
    }
    Some(Award { slot, serial })
}

/// `count` draws from one randomness value; a single draw uses the value itself, more use sub-seeds.
pub fn draw_many(
    slots: &mut [HeroSlot],
    featured: Option<u16>,
    pity: &mut PityTrack,
    value: &[u8; 32],
    count: u8,
) -> Vec<Award> {
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        let seed = if count == 1 { *value } else { sub_seed(value, i) };
        match draw(slots, featured, pity, &seed) {
            Some(a) => out.push(a),
            None => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn splitmix(mut z: u64) -> u64 {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn seed(n: u64) -> [u8; 32] {
        let mut s = [0u8; 32];
        for k in 0..4 {
            s[k * 8..k * 8 + 8].copy_from_slice(&splitmix(n.wrapping_mul(4).wrapping_add(k as u64)).to_le_bytes());
        }
        s
    }

    fn slot(hero_id: u16, rarity: u8, supply: u32) -> HeroSlot {
        HeroSlot { hero_id, rarity, supply, minted: 0, burned: 0 }
    }

    /// hero 1 = featured 5★, hero 2 = other 5★, 3 = 4★, 4 = 3★.
    fn deck(supply: u32) -> Vec<HeroSlot> {
        vec![slot(1, FIVE, supply), slot(2, FIVE, supply), slot(3, FOUR, supply), slot(4, THREE, supply)]
    }

    fn rarity_of(slots: &[HeroSlot], a: &Award) -> u8 {
        slots[a.slot].rarity
    }

    #[test]
    fn rates() {
        assert_eq!(five_rate_bps(1), 60);
        assert_eq!(five_rate_bps(73), 60);
        assert_eq!(five_rate_bps(74), 660);
        assert_eq!(five_rate_bps(89), 9_660);
        assert_eq!(five_rate_bps(90), 10_000);
        assert_eq!(four_rate_bps(1), 510);
        assert_eq!(four_rate_bps(8), 510);
        assert_eq!(four_rate_bps(9), 5_610);
        assert_eq!(four_rate_bps(10), 10_000);
    }

    #[test]
    fn hard_pity_gives_five() {
        for i in 0..500 {
            let mut d = deck(1_000);
            let mut p = PityTrack { since_five: 89, ..Default::default() };
            let a = draw(&mut d, None, &mut p, &seed(i)).unwrap();
            assert_eq!(rarity_of(&d, &a), FIVE);
            assert_eq!((p.since_five, p.since_four), (0, 0));
        }
    }

    #[test]
    fn four_guarantee() {
        let mut fours = 0;
        for i in 0..2_000 {
            let mut d = deck(1_000);
            let mut p = PityTrack { since_four: 9, ..Default::default() };
            let a = draw(&mut d, None, &mut p, &seed(i)).unwrap();
            let r = rarity_of(&d, &a);
            assert!(r >= FOUR, "got a 3★ at hard 4★ pity");
            fours += (r == FOUR) as u32;
        }
        assert!(fours > 1_900);
    }

    #[test]
    fn fifty_fifty() {
        // Lose: coin = 1 and not guaranteed -> the other 5★ and guaranteed set.
        let s = (0..).map(seed).find(|s| word(s, 16) & 1 == 1).unwrap();
        let mut d = deck(1_000);
        let mut p = PityTrack { since_five: 89, ..Default::default() };
        let a = draw(&mut d, Some(1), &mut p, &s).unwrap();
        assert_eq!(d[a.slot].hero_id, 2);
        assert!(p.guaranteed);

        // Guaranteed: next 5★ is featured whatever the coin, and the flag clears.
        for i in 0..200 {
            let mut d = deck(1_000);
            let mut p = PityTrack { since_five: 89, guaranteed: true, ..Default::default() };
            let a = draw(&mut d, Some(1), &mut p, &seed(i)).unwrap();
            assert_eq!(d[a.slot].hero_id, 1);
            assert!(!p.guaranteed);
        }

        // Win: coin = 0 -> featured, not guaranteed.
        let s = (0..).map(seed).find(|s| word(s, 16) & 1 == 0).unwrap();
        let mut d = deck(1_000);
        let mut p = PityTrack { since_five: 89, ..Default::default() };
        let a = draw(&mut d, Some(1), &mut p, &s).unwrap();
        assert_eq!(d[a.slot].hero_id, 1);
        assert!(!p.guaranteed);
    }

    #[test]
    fn sold_out_fallbacks() {
        // Featured sold out: every hard-pity 5★ is the other hero.
        for i in 0..200 {
            let mut d = deck(1_000);
            d[0].minted = d[0].supply;
            let mut p = PityTrack { since_five: 89, guaranteed: i % 2 == 0, ..Default::default() };
            let a = draw(&mut d, Some(1), &mut p, &seed(i)).unwrap();
            assert_eq!(d[a.slot].hero_id, 2);
        }
        // Others sold out while the coin says "other": featured is awarded, guaranteed false.
        let s = (0..).map(seed).find(|s| word(s, 16) & 1 == 1).unwrap();
        let mut d = deck(1_000);
        d[1].minted = d[1].supply;
        let mut p = PityTrack { since_five: 89, ..Default::default() };
        let a = draw(&mut d, Some(1), &mut p, &s).unwrap();
        assert_eq!(d[a.slot].hero_id, 1);
        assert!(!p.guaranteed);

        // All 5★ sold out at hard pity: a 4★, and the counter stays pinned at 90.
        for start in [89u8, 90] {
            let mut d = deck(1_000);
            d[0].minted = d[0].supply;
            d[1].minted = d[1].supply;
            let mut p = PityTrack { since_five: start, ..Default::default() };
            for i in 0..20 {
                let a = draw(&mut d, Some(1), &mut p, &seed(i)).unwrap();
                assert_eq!(rarity_of(&d, &a), FOUR);
                assert_eq!(p.since_five, 90);
            }
        }
    }

    #[test]
    fn never_oversells() {
        let supplies = [5u32, 3, 2, 1];
        let mut d = vec![slot(1, THREE, 5), slot(2, THREE, 3), slot(3, FOUR, 2), slot(4, FIVE, 1)];
        let mut pities = [PityTrack::default(); 10];
        let mut got: Vec<Vec<u32>> = vec![vec![]; 4];
        let mut none_seen = false;
        for i in 0..5_000u64 {
            match draw(&mut d, Some(4), &mut pities[(i % 10) as usize], &seed(i)) {
                Some(a) => got[a.slot].push(a.serial),
                None => none_seen = true,
            }
        }
        assert!(none_seen);
        for (i, g) in got.iter_mut().enumerate() {
            assert!(d[i].minted <= d[i].supply);
            g.sort();
            assert_eq!(*g, (1..=supplies[i]).collect::<Vec<_>>());
        }
        assert_eq!(got.iter().map(Vec::len).sum::<usize>(), 11);
    }

    #[test]
    fn statistics() {
        let mut d = deck(u32::MAX / 2);
        let mut p = PityTrack::default();
        let (mut fives, mut gap5, mut max5, mut gap4) = (0u32, 0u32, 0u32, 0u32);
        let n = 200_000u64;
        for i in 0..n {
            let a = draw(&mut d, None, &mut p, &seed(i)).unwrap();
            let r = rarity_of(&d, &a);
            gap5 += 1;
            gap4 += 1;
            if r == FIVE {
                fives += 1;
                max5 = max5.max(gap5);
                gap5 = 0;
            }
            if r >= FOUR {
                gap4 = 0;
            }
            assert!(gap4 < 10, "10 pulls without a 4★+");
        }
        let mean = n as f64 / fives as f64;
        assert!((61.0..=63.5).contains(&mean), "mean pulls per 5★ = {mean}");
        assert!(max5 <= 90, "max gap {max5}");
    }

    #[test]
    fn draw_many_uses_sub_seeds() {
        let v = seed(7);
        let mut d = deck(1_000);
        let many = draw_many(&mut d, Some(1), &mut PityTrack::default(), &v, 10);
        assert_eq!(many.len(), 10);

        let mut d2 = deck(1_000);
        let mut p2 = PityTrack::default();
        let same: Vec<_> = (0..10).map(|_| draw(&mut d2, Some(1), &mut p2, &v).unwrap()).collect();
        assert_ne!(many, same);

        let mut d3 = deck(1_000);
        let mut p3 = PityTrack::default();
        let manual: Vec<_> = (0..10).map(|i| draw(&mut d3, Some(1), &mut p3, &sub_seed(&v, i)).unwrap()).collect();
        assert_eq!(many, manual);

        let mut d4 = deck(1_000);
        let one = draw_many(&mut d4, None, &mut PityTrack::default(), &v, 1);
        let direct = draw(&mut deck(1_000), None, &mut PityTrack::default(), &v).unwrap();
        assert_eq!(one, vec![direct]);
    }
}
