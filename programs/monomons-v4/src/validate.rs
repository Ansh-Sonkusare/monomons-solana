//! Trust-boundary checks for `create_hero` (docs/DESIGN-v4.md section 2). Combat trusts a validated kit.
use anchor_lang::prelude::*;

use crate::constellation::{effective_kit, effective_stats};
use crate::errors::MonomonsError;
use crate::types::*;

const MAX_PCT_ATK: u16 = 300;
const MAX_PIERCE_BPS: u16 = 10_000;
const MAX_LIFESTEAL_BPS: u16 = 5_000;
const MAX_HEAL_SHIELD_PCT: u8 = 40;
const MAX_MOD_BPS: i16 = 5_000;
const MAX_ENERGY_DELTA: i8 = 60;
const MAX_HP: u16 = 400;
const MAX_OTHER_STAT: u16 = 60;

/// Inclusive (min, max) `hp + 4·(atk + def + spd)` and kit score per rarity. Tuned so the starter
/// roster of section 4 sits inside its band and a 3★ cannot be written stronger than a 4★.
const STAT_BAND: [(u32, u32); 3] = [(200, 270), (271, 339), (340, 420)];
const KIT_BAND: [(u32, u32); 3] = [(150, 450), (280, 560), (350, 760)];

fn band(rarity: Rarity) -> usize {
    rarity as usize
}

pub fn stat_score(s: &Stats) -> u32 {
    u32::from(s.hp) + 4 * (u32::from(s.atk) + u32::from(s.def) + u32::from(s.spd))
}

fn effect_score(e: &Effect) -> u32 {
    match *e {
        Effect::None => 0,
        Effect::Damage { pct_atk, pierce_bps, lifesteal_bps } => {
            u32::from(pct_atk) + u32::from(pierce_bps) / 100 + u32::from(lifesteal_bps) / 100
        }
        Effect::Dot { pct_atk, turns } => u32::from(pct_atk) * u32::from(turns),
        Effect::Heal { pct_max_hp } | Effect::Shield { pct_max_hp } => 3 * u32::from(pct_max_hp),
        Effect::Stun { .. } => 80,
        Effect::Modify { bps, turns, .. } => u32::from(bps.unsigned_abs()) * u32::from(turns) / 20_000,
        Effect::Energy { amount, .. } => u32::from(amount.unsigned_abs()),
        Effect::Cleanse => 25,
        Effect::ExtraTurn => 100,
        Effect::DispelShield => 40,
    }
}

pub fn kit_score(k: &Kit) -> u32 {
    [&k.basic, &k.skill, &k.burst]
        .iter()
        .flat_map(|a| a.effects.iter())
        .map(effect_score)
        .sum()
}

fn effect_ok(e: &Effect) -> bool {
    match *e {
        Effect::None | Effect::Cleanse | Effect::ExtraTurn | Effect::DispelShield => true,
        Effect::Damage { pct_atk, pierce_bps, lifesteal_bps } => {
            pct_atk <= MAX_PCT_ATK && pierce_bps <= MAX_PIERCE_BPS && lifesteal_bps <= MAX_LIFESTEAL_BPS
        }
        Effect::Dot { pct_atk, turns } => pct_atk <= MAX_PCT_ATK && (1..=3).contains(&turns),
        Effect::Heal { pct_max_hp } | Effect::Shield { pct_max_hp } => pct_max_hp <= MAX_HEAL_SHIELD_PCT,
        Effect::Stun { turns } => turns == 1,
        Effect::Modify { bps, turns, .. } => bps.unsigned_abs() <= MAX_MOD_BPS as u16 && (1..=3).contains(&turns),
        Effect::Energy { amount, .. } => amount.unsigned_abs() <= MAX_ENERGY_DELTA as u8,
    }
}

/// `None` only after the real effects, no gaps.
fn no_gaps(a: &Ability) -> bool {
    let n = a.effects.iter().take_while(|e| **e != Effect::None).count();
    a.effects[n..].iter().all(|e| *e == Effect::None)
}

fn extra_turns(a: &Ability) -> usize {
    a.effects.iter().filter(|e| **e == Effect::ExtraTurn).count()
}

/// C6 may add at most this share of the hero's base power (`stat_score + kit_score`).
const MAX_C6_BPS: u64 = 1_500;
const MAX_STAT_BONUS_BPS: u16 = 1_000;
const MAX_EFFECT_BONUS_BPS: u16 = 2_000;
const MAX_ENERGY_BONUS: u8 = 20;
/// Power points a Cooldown bonus is charged. An EnergyCost bonus is charged its amount.
const COOLDOWN_POINTS: u32 = 20;

fn bonus_ok(b: &Bonus) -> bool {
    match *b {
        Bonus::Stat { bps, .. } => (1..=MAX_STAT_BONUS_BPS).contains(&bps),
        Bonus::Cooldown => true,
        Bonus::EnergyCost { amount } => (1..=MAX_ENERGY_BONUS).contains(&amount),
        Bonus::EffectPct { bps } => (1..=MAX_EFFECT_BONUS_BPS).contains(&bps),
    }
}

/// The power a hero gains at C6: the rise in `stat_score + kit_score` plus a fixed charge for the
/// bonuses those scores cannot see.
pub fn c6_power_gain(stats: &Stats, kit: &Kit, bonuses: &[Bonus; 6]) -> u32 {
    let s6 = effective_stats(stats, bonuses, MAX_CONSTELLATION);
    let k6 = effective_kit(kit, bonuses, MAX_CONSTELLATION);
    let fixed: u32 = bonuses
        .iter()
        .map(|b| match *b {
            Bonus::Cooldown => COOLDOWN_POINTS,
            Bonus::EnergyCost { amount } => u32::from(amount),
            _ => 0,
        })
        .sum();
    (stat_score(&s6) - stat_score(stats)) + (kit_score(&k6) - kit_score(kit)) + fixed
}

/// Every bonus is in range and `c6_power_gain <= 15%` of the base power. Checked on the validated
/// base stats and kit, so the budget scales with the rarity band the hero already sits in.
pub fn validate_constellations(stats: &Stats, kit: &Kit, bonuses: &[Bonus; 6]) -> Result<()> {
    let base = u64::from(stat_score(stats) + kit_score(kit));
    let within = u64::from(c6_power_gain(stats, kit, bonuses)) * 10_000 <= base * MAX_C6_BPS;
    require!(bonuses.iter().all(bonus_ok) && within, MonomonsError::BadConstellation);
    Ok(())
}

pub fn validate_hero(rarity: Rarity, stats: &Stats, kit: &Kit) -> Result<()> {
    let ok = validate(rarity, stats, kit);
    require!(ok, MonomonsError::BadAbility);
    Ok(())
}

fn validate(rarity: Rarity, stats: &Stats, kit: &Kit) -> bool {
    let abilities = [&kit.basic, &kit.skill, &kit.burst];
    let stats_ok = stats.hp > 0
        && stats.atk > 0
        && stats.def > 0
        && stats.spd > 0
        && stats.hp <= MAX_HP
        && stats.atk <= MAX_OTHER_STAT
        && stats.def <= MAX_OTHER_STAT
        && stats.spd <= MAX_OTHER_STAT;
    let kit_ok = abilities.iter().all(|a| a.effects.iter().all(effect_ok) && no_gaps(a))
        && kit.basic.cooldown == 0
        && kit.basic.cost == 0
        && kit.skill.cost == 0
        && (1..=5).contains(&kit.skill.cooldown)
        && kit.burst.cooldown == 0
        && (40..=100).contains(&kit.burst.cost)
        && abilities.iter().map(|a| extra_turns(a)).sum::<usize>() <= 1
        && extra_turns(&kit.basic) == 0;
    let (s_lo, s_hi) = STAT_BAND[band(rarity)];
    let (k_lo, k_hi) = KIT_BAND[band(rarity)];
    let (s, k) = (stat_score(stats), kit_score(kit));
    stats_ok && kit_ok && (s_lo..=s_hi).contains(&s) && (k_lo..=k_hi).contains(&k)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn st(hp: u16, atk: u16, def: u16, spd: u16) -> Stats {
        Stats { hp, atk, def, spd }
    }
    const N: Effect = Effect::None;
    fn d(p: u16) -> Effect {
        Effect::Damage { pct_atk: p, pierce_bps: 0, lifesteal_bps: 0 }
    }
    fn dx(p: u16, pierce_bps: u16, lifesteal_bps: u16) -> Effect {
        Effect::Damage { pct_atk: p, pierce_bps, lifesteal_bps }
    }
    fn dot(p: u16, t: u8) -> Effect {
        Effect::Dot { pct_atk: p, turns: t }
    }
    fn md(target: Who, stat: BuffStat, bps: i16, turns: u8) -> Effect {
        Effect::Modify { target, stat, bps, turns }
    }
    fn en(target: Who, amount: i8) -> Effect {
        Effect::Energy { target, amount }
    }
    const STUN: Effect = Effect::Stun { turns: 1 };
    fn ab(cooldown: u8, cost: u8, e: [Effect; 3]) -> Ability {
        Ability { cooldown, cost, effects: e }
    }
    fn kit(basic: [Effect; 3], skill: (u8, [Effect; 3]), burst: (u8, [Effect; 3])) -> Kit {
        Kit { basic: ab(0, 0, basic), skill: ab(skill.0, 0, skill.1), burst: ab(0, burst.0, burst.1) }
    }
    const B: [Effect; 3] = [Effect::Damage { pct_atk: 100, pierce_bps: 0, lifesteal_bps: 0 }, N, N];
    use BuffStat::{Atk, Def};
    use Who::{Foe, Me};

    /// Section 4 starter roster: (id, rarity, stats, kit).
    pub fn roster() -> Vec<(u16, Rarity, Stats, Kit)> {
        use Rarity::*;
        let heal = |p| Effect::Heal { pct_max_hp: p };
        let sh = |p| Effect::Shield { pct_max_hp: p };
        let cl = Effect::Cleanse;
        let ex = Effect::ExtraTurn;
        vec![
            (101, Five, st(130, 24, 14, 16), kit(B, (2, [d(80), dot(40, 3), N]), (80, [d(150), dot(80, 3), N]))),
            (102, Five, st(175, 17, 26, 9), kit([d(90), sh(5), N], (3, [sh(25), md(Me, Def, 4000, 2), N]), (100, [d(120), STUN, sh(20)]))),
            (103, Five, st(112, 28, 10, 24), kit(B, (2, [d(70), ex, N]), (70, [dx(220, 5000, 0), N, N]))),
            (104, Five, st(145, 19, 17, 15), kit([dx(90, 0, 3000), N, N], (3, [heal(25), cl, N]), (80, [d(110), en(Foe, -50), md(Foe, Atk, -3000, 2)]))),
            (201, Four, st(140, 22, 9, 12), kit(B, (2, [d(160), md(Me, Def, -3000, 2), N]), (60, [dx(120, 0, 5000), N, N]))),
            (202, Four, st(118, 18, 12, 16), kit(B, (2, [md(Foe, Def, -3500, 2), d(60), N]), (80, [dx(130, 3000, 0), md(Foe, Atk, -2500, 2), N]))),
            (203, Four, st(115, 20, 11, 19), kit(B, (3, [dx(90, 10_000, 0), N, N]), (70, [d(80), dot(50, 3), N]))),
            (204, Four, st(135, 16, 14, 14), kit(B, (2, [dot(60, 2), heal(10), N]), (80, [heal(30), cl, sh(15)]))),
            (205, Four, st(150, 17, 16, 11), kit(B, (3, [sh(20), md(Me, Atk, 3000, 2), N]), (90, [d(130), STUN, N]))),
            (206, Four, st(112, 19, 11, 20), kit(B, (2, [d(80), en(Foe, -30), en(Me, 30)]), (60, [d(100), ex, N]))),
            (301, Three, st(92, 14, 9, 13), kit(B, (2, [dot(50, 2), d(50), N]), (100, [d(150), N, N]))),
            (302, Three, st(120, 9, 16, 5), kit(B, (3, [sh(20), N, N]), (100, [d(100), sh(20), N]))),
            (303, Three, st(88, 11, 9, 16), kit(B, (3, [md(Foe, Atk, -2000, 2), N, N]), (100, [d(60), STUN, N]))),
            (304, Three, st(100, 16, 10, 8), kit(B, (2, [d(140), md(Me, Def, -2000, 1), N]), (100, [d(180), N, N]))),
            (305, Three, st(96, 10, 10, 14), kit(B, (3, [heal(15), N, N]), (100, [heal(20), cl, N]))),
            (306, Three, st(90, 12, 9, 17), kit(B, (3, [d(60), md(Me, Atk, 2000, 2), N]), (100, [d(90), en(Foe, -40), N]))),
        ]
    }

    #[test]
    fn starter_roster_validates() {
        for (id, r, s, k) in roster() {
            assert!(validate(r, &s, &k), "hero {id}: stats {} kit {}", stat_score(&s), kit_score(&k));
        }
    }

    #[test]
    fn rejects_rule_breaks() {
        let (_, r, s, k) = roster()[0];
        assert!(validate(r, &s, &k));
        let mut x = k;
        x.basic.cost = 1;
        assert!(!validate(r, &s, &x));
        let mut x = k;
        x.burst.cost = 39;
        assert!(!validate(r, &s, &x));
        let mut x = k;
        x.skill.cooldown = 0;
        assert!(!validate(r, &s, &x));
        let mut x = k;
        x.skill.effects = [N, d(80), N];
        assert!(!validate(r, &s, &x), "gap");
        let mut x = k;
        x.basic.effects[1] = Effect::ExtraTurn;
        assert!(!validate(r, &s, &x), "extra turn in basic");
        let mut x = k;
        x.burst.effects[0] = d(301);
        assert!(!validate(r, &s, &x));
        let mut x = k;
        x.skill.effects[1] = Effect::Stun { turns: 2 };
        assert!(!validate(r, &s, &x));
        assert!(!validate(r, &st(0, 24, 14, 16), &k));
        assert!(!validate(r, &st(130, 61, 14, 16), &k));
    }

    #[test]
    fn the_buffed_loaner_302_stays_a_three_star() {
        let sh = |p| Effect::Shield { pct_max_hp: p };
        let (s, k) = (st(120, 12, 16, 7), kit([d(80), sh(5), N], (3, [sh(20), N, N]), (100, [d(120), sh(20), N])));
        assert!(validate(Rarity::Three, &s, &k));
        assert!(!validate(Rarity::Four, &s, &k), "still below the 4-star band");
    }

    #[test]
    fn two_extra_turns_rejected() {
        let (_, r, s, k) = roster()[2];
        let mut x = k;
        x.burst.effects[1] = Effect::ExtraTurn;
        assert!(!validate(r, &s, &x));
    }

    #[test]
    fn a_three_star_cannot_use_four_star_power() {
        let (_, _, _, k) = roster()[0];
        assert!(!validate(Rarity::Three, &st(92, 14, 9, 13), &k), "5-star kit on a 3-star");
        assert!(!validate(Rarity::Three, &st(175, 28, 26, 24), &roster()[10].3), "5-star stats on a 3-star");
        assert!(!validate(Rarity::Five, &st(92, 14, 9, 13), &roster()[0].3), "3-star stats on a 5-star");
    }

    fn sample() -> [Bonus; 6] {
        let st = |stat, bps| Bonus::Stat { stat, bps };
        [
            st(StatKind::Hp, 300),
            st(StatKind::Atk, 300),
            Bonus::Cooldown,
            st(StatKind::Def, 300),
            Bonus::EnergyCost { amount: 10 },
            Bonus::EffectPct { bps: 500 },
        ]
    }

    #[test]
    fn the_whole_roster_affords_a_modest_c6() {
        for (id, _, s, k) in roster() {
            assert!(validate_constellations(&s, &k, &sample()).is_ok(), "hero {id}: gain {}", c6_power_gain(&s, &k, &sample()));
        }
    }

    #[test]
    fn c6_is_capped_at_fifteen_percent_of_base_power() {
        for (_, _, s, k) in roster() {
            let base = stat_score(&s) + kit_score(&k);
            let mut b = sample();
            let mut ok_gain = 0;
            // Grow the sixth bonus until the rule trips: the last accepted gain must sit at or below 15%.
            for bps in (100..=2_000).step_by(100) {
                b[5] = Bonus::EffectPct { bps };
                let gain = c6_power_gain(&s, &k, &b);
                let accepted = validate_constellations(&s, &k, &b).is_ok();
                assert_eq!(accepted, u64::from(gain) * 10_000 <= u64::from(base) * 1_500, "bps {bps} gain {gain} base {base}");
                if accepted {
                    ok_gain = gain;
                }
            }
            assert!(ok_gain * 100 <= base * 15);
        }
    }

    #[test]
    fn an_overpowered_or_malformed_constellation_is_refused() {
        let (_, _, s, k) = roster()[10];
        let big = [Bonus::EffectPct { bps: 2_000 }; 6];
        assert!(validate_constellations(&s, &k, &big).is_err(), "six +20% effect bonuses on a 3-star");
        let mut b = sample();
        b[0] = Bonus::Stat { stat: StatKind::Hp, bps: 0 };
        assert!(validate_constellations(&s, &k, &b).is_err(), "zero bonus");
        b[0] = Bonus::Stat { stat: StatKind::Hp, bps: 1_001 };
        assert!(validate_constellations(&s, &k, &b).is_err(), "single stat bonus over 10%");
        b[0] = Bonus::EnergyCost { amount: 21 };
        assert!(validate_constellations(&s, &k, &b).is_err(), "energy cut over 20");
    }
}
