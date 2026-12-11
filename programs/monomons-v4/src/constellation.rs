//! Constellation levels: pure stat and kit modifiers. Level 0 returns the base unchanged, byte for byte.
use crate::types::*;

fn applied(bonuses: &[Bonus; 6], level: u8) -> &[Bonus] {
    &bonuses[..level.min(MAX_CONSTELLATION) as usize]
}

/// `v` plus `bps` of itself, rounded up.
fn up(v: u64, bps: u64) -> u64 {
    v + (v * bps).div_ceil(10_000)
}

fn up16(v: u16, bps: u64) -> u16 {
    up(u64::from(v), bps).min(u64::from(u16::MAX)) as u16
}

/// Stat bonuses add their bps per stat first, then round up once.
pub fn effective_stats(base: &Stats, bonuses: &[Bonus; 6], level: u8) -> Stats {
    let mut bps = [0u64; 4];
    for b in applied(bonuses, level) {
        if let Bonus::Stat { stat, bps: v } = *b {
            bps[stat as usize] += u64::from(v);
        }
    }
    Stats {
        atk: up16(base.atk, bps[StatKind::Atk as usize]),
        def: up16(base.def, bps[StatKind::Def as usize]),
        hp: up16(base.hp, bps[StatKind::Hp as usize]),
        spd: up16(base.spd, bps[StatKind::Spd as usize]),
    }
}

fn scale_effect(e: Effect, bps: u64) -> Effect {
    match e {
        Effect::Damage { pct_atk, pierce_bps, lifesteal_bps } => {
            Effect::Damage { pct_atk: up16(pct_atk, bps), pierce_bps, lifesteal_bps }
        }
        Effect::Dot { pct_atk, turns } => Effect::Dot { pct_atk: up16(pct_atk, bps), turns },
        Effect::Heal { pct_max_hp } => Effect::Heal { pct_max_hp: up16(u16::from(pct_max_hp), bps).min(255) as u8 },
        Effect::Shield { pct_max_hp } => Effect::Shield { pct_max_hp: up16(u16::from(pct_max_hp), bps).min(255) as u8 },
        other => other,
    }
}

pub fn effective_kit(base: &Kit, bonuses: &[Bonus; 6], level: u8) -> Kit {
    let (mut cooldowns, mut cost_cut, mut pct) = (0u8, 0u8, 0u64);
    for b in applied(bonuses, level) {
        match *b {
            Bonus::Cooldown => cooldowns += 1,
            Bonus::EnergyCost { amount } => cost_cut = cost_cut.saturating_add(amount),
            Bonus::EffectPct { bps } => pct += u64::from(bps),
            Bonus::Stat { .. } => {}
        }
    }
    let mut kit = *base;
    if cooldowns > 0 {
        kit.skill.cooldown = kit.skill.cooldown.saturating_sub(cooldowns).max(1);
    }
    if cost_cut > 0 {
        kit.burst.cost = kit.burst.cost.saturating_sub(cost_cut).max(MIN_BURST_COST);
    }
    if pct > 0 {
        for a in [&mut kit.basic, &mut kit.skill, &mut kit.burst] {
            a.effects = a.effects.map(|e| scale_effect(e, pct));
        }
    }
    kit
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: [Bonus; 6] = [
        Bonus::Stat { stat: StatKind::Atk, bps: 500 },
        Bonus::Cooldown,
        Bonus::EnergyCost { amount: 10 },
        Bonus::EffectPct { bps: 1_000 },
        Bonus::Stat { stat: StatKind::Atk, bps: 500 },
        Bonus::Stat { stat: StatKind::Hp, bps: 1 },
    ];
    fn stats() -> Stats {
        Stats { hp: 100, atk: 20, def: 10, spd: 12 }
    }
    fn kit() -> Kit {
        let d = |p| Effect::Damage { pct_atk: p, pierce_bps: 0, lifesteal_bps: 0 };
        let a = |cooldown, cost, e| Ability { cooldown, cost, effects: [e, Effect::None, Effect::None] };
        Kit { basic: a(0, 0, d(100)), skill: a(2, 0, Effect::Dot { pct_atk: 50, turns: 2 }), burst: a(0, 50, Effect::Heal { pct_max_hp: 20 }) }
    }

    #[test]
    fn level_zero_is_the_base() {
        assert_eq!(effective_stats(&stats(), &B, 0), stats());
        assert_eq!(effective_kit(&kit(), &B, 0), kit());
    }

    #[test]
    fn levels_apply_in_order_and_stat_bps_add_before_rounding() {
        assert_eq!(effective_stats(&stats(), &B, 1).atk, 21);
        assert_eq!(effective_kit(&kit(), &B, 1), kit(), "C1 is a stat bonus only");
        let k2 = effective_kit(&kit(), &B, 2);
        assert_eq!((k2.skill.cooldown, k2.burst.cost), (1, 50));
        let k3 = effective_kit(&kit(), &B, 3);
        assert_eq!(k3.burst.cost, 40);
        let k4 = effective_kit(&kit(), &B, 4);
        assert_eq!(k4.basic.effects[0], Effect::Damage { pct_atk: 110, pierce_bps: 0, lifesteal_bps: 0 });
        assert_eq!(k4.skill.effects[0], Effect::Dot { pct_atk: 55, turns: 2 });
        assert_eq!(k4.burst.effects[0], Effect::Heal { pct_max_hp: 22 });
        assert_eq!(effective_stats(&stats(), &B, 5).atk, 22, "+10% of 20");
        assert_eq!(effective_stats(&stats(), &B, 6).hp, 101, "1 bps still rounds up to +1");
    }

    #[test]
    fn level_clamps_at_six() {
        assert_eq!(effective_stats(&stats(), &B, 6), effective_stats(&stats(), &B, 200));
    }
}
