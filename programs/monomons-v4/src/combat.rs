//! v4 combat: data-driven abilities, deterministic. See docs/DESIGN-v4.md section 3.
//! Pure logic: no accounts, no randomness except the caller-supplied seed for `enemy_move`.
use anchor_lang::prelude::*;

use crate::constants::BPS;
use crate::errors::MonomonsError;
use crate::types::*;

pub struct Fighter<'a> {
    pub stats: Stats,
    pub kit: &'a Kit,
}

fn ko(duel: &Duel) -> bool {
    duel.sides[0].hp == 0 || duel.sides[1].hp == 0
}

/// hp = stats.hp, energy 0. Higher spd moves first; a tie goes to side 0.
pub fn new_duel(a: &Fighter, b: &Fighter) -> Duel {
    let mut d = Duel::default();
    d.sides[0].hp = a.stats.hp;
    d.sides[1].hp = b.stats.hp;
    d.to_move = u8::from(b.stats.spd > a.stats.spd);
    d
}

/// Resource check only (no turn or battle-over check) (cooldown, energy).
pub fn can(duel: &Duel, f: &Fighter, side: usize, mv: Move) -> Result<()> {
    let s = &duel.sides[side];
    match mv {
        Move::Skill => require!(s.skill_cd == 0, MonomonsError::SkillOnCooldown),
        Move::Burst => require!(s.energy >= f.kit.burst.cost, MonomonsError::NotEnoughEnergy),
        Move::Basic | Move::Guard => {}
    }
    Ok(())
}

/// No side effects. Order: battle over, turn, cooldown/energy.
pub fn check_legal(duel: &Duel, f: &Fighter, side: u8, mv: Move) -> Result<()> {
    require!(!ko(duel) && duel.turns < MAX_TURNS, MonomonsError::BattleOver);
    require!(side < 2 && duel.to_move == side, MonomonsError::NotYourTurn);
    can(duel, f, side as usize, mv)
}

pub(crate) fn gain(s: &mut HeroState, n: u8) {
    s.energy = s.energy.saturating_add(n).min(ENERGY_MAX);
}

/// stat · (10_000 + bps) / 10_000, with bps clamped to >= -9_000.
fn eff(stat: u16, m: Mod) -> u64 {
    let bps = i64::from(m.bps).max(-9_000);
    (u64::from(stat) * (10_000 + bps) as u64) / 10_000
}

fn clamp16(v: u64) -> u16 {
    v.min(u64::from(u16::MAX)) as u16
}

/// (`s[me]`, `s[1 - me]`).
pub(crate) fn pair_mut<T>(s: &mut [T; 2], me: usize) -> (&mut T, &mut T) {
    let [a, b] = s;
    if me == 0 {
        (a, b)
    } else {
        (b, a)
    }
}

/// One effect of `me`'s ability on itself or `foe`. `mult_bps` scales Damage only (the type chart;
/// `BPS` in a Duel). `ExtraTurn` sets `quick`.
pub(crate) fn apply_effect(
    me: &mut HeroState,
    foe: &mut HeroState,
    fm: &Stats,
    ff: &Stats,
    mult_bps: u64,
    e: &Effect,
    quick: &mut bool,
) {
    let max_hp = u64::from(fm.hp);
    match *e {
        Effect::None => {}
        Effect::Damage { pct_atk, pierce_bps, lifesteal_bps } => {
            let raw = eff(fm.atk, me.atk) * u64::from(pct_atk) / 100;
            let keep = 10_000 - u64::from(pierce_bps.min(10_000));
            let mit = eff(ff.def, foe.def) * keep / 10_000 / 2;
            let mut dmg = (raw.saturating_sub(mit).max(1) * mult_bps / BPS).max(1);
            if foe.guarding {
                dmg = (dmg / 2).max(1);
                foe.guarding = false;
            }
            let dmg = clamp16(dmg);
            let absorbed = foe.shield.min(dmg);
            foe.shield -= absorbed;
            let lost = foe.hp.min(dmg - absorbed);
            foe.hp -= lost;
            gain(foe, GAIN_HIT);
            let heal = u64::from(lost) * u64::from(lifesteal_bps) / 10_000;
            me.hp = clamp16((u64::from(me.hp) + heal).min(max_hp));
        }
        Effect::Dot { pct_atk, turns } => {
            let d = clamp16(eff(fm.atk, me.atk) * u64::from(pct_atk) / 100);
            if d >= foe.dot_dmg || foe.dot_turns == 0 {
                foe.dot_dmg = d;
            }
            foe.dot_turns = foe.dot_turns.max(turns);
        }
        Effect::Heal { pct_max_hp } => {
            me.hp = clamp16((u64::from(me.hp) + max_hp * u64::from(pct_max_hp) / 100).min(max_hp));
        }
        Effect::Shield { pct_max_hp } => {
            let cap = max_hp / 2;
            me.shield = clamp16((u64::from(me.shield) + max_hp * u64::from(pct_max_hp) / 100).min(cap));
        }
        Effect::Stun { turns } => {
            if !foe.stun_immune {
                foe.stun = turns;
            }
        }
        Effect::Modify { target, stat, bps, turns } => {
            let s = if target == Who::Me { me } else { foe };
            let m = Mod { bps, turns };
            match stat {
                BuffStat::Atk => s.atk = m,
                BuffStat::Def => s.def = m,
            }
        }
        Effect::Energy { target, amount } => {
            let s = if target == Who::Me { me } else { foe };
            let v = i16::from(s.energy) + i16::from(amount);
            s.energy = v.clamp(0, i16::from(ENERGY_MAX)) as u8;
        }
        Effect::Cleanse => {
            me.dot_dmg = 0;
            me.dot_turns = 0;
            me.stun = 0;
            if me.atk.bps < 0 {
                me.atk = Mod::default();
            }
            if me.def.bps < 0 {
                me.def = Mod::default();
            }
        }
        Effect::ExtraTurn => *quick = true,
        Effect::DispelShield => foe.shield = 0,
    }
}

pub(crate) fn tick(m: &mut Mod) {
    if m.turns > 0 {
        m.turns -= 1;
    }
    if m.turns == 0 {
        m.bps = 0;
    }
}

/// Hands the turn on: an extra turn for the actor, or the other side after its turn-start ticks.
/// A stunned side is skipped (and gets one turn of immunity); bounded to two hops.
fn advance(duel: &mut Duel, actor: usize, extra: bool) {
    if extra {
        duel.in_extra_turn = true;
        return;
    }
    duel.in_extra_turn = false;
    let mut next = 1 - actor;
    for _ in 0..2 {
        let s = &mut duel.sides[next];
        if s.dot_turns > 0 {
            s.hp = s.hp.saturating_sub(s.dot_dmg);
            s.dot_turns -= 1;
            if s.hp == 0 {
                break;
            }
        }
        tick(&mut s.atk);
        tick(&mut s.def);
        s.skill_cd = s.skill_cd.saturating_sub(1);
        if s.stun > 0 {
            s.stun -= 1;
            s.stun_immune = true;
            next = 1 - next;
            continue;
        }
        s.stun_immune = false;
        break;
    }
    duel.to_move = next as u8;
}

/// The whole turn. No state change on error.
pub fn act(duel: &mut Duel, f: [&Fighter; 2], side: u8, mv: Move) -> Result<()> {
    check_legal(duel, f[side as usize & 1], side, mv)?;
    let me = side as usize;
    duel.turns = duel.turns.saturating_add(1);
    duel.sides[me].guarding = false;
    let ability = match mv {
        Move::Guard => {
            duel.sides[me].guarding = true;
            gain(&mut duel.sides[me], GAIN_GUARD);
            advance(duel, me, false);
            return Ok(());
        }
        Move::Basic => f[me].kit.basic,
        Move::Skill => f[me].kit.skill,
        Move::Burst => f[me].kit.burst,
    };
    let s = &mut duel.sides[me];
    match mv {
        Move::Skill => {
            s.skill_cd = ability.cooldown;
            gain(s, GAIN_SKILL);
        }
        Move::Burst => s.energy = s.energy.saturating_sub(ability.cost),
        _ => gain(s, GAIN_BASIC),
    }
    let mut extra = false;
    for e in ability.effects.iter().take_while(|e| **e != Effect::None) {
        let (m, o) = pair_mut(&mut duel.sides, me);
        apply_effect(m, o, &f[me].stats, &f[1 - me].stats, BPS, e, &mut extra);
        if ko(duel) {
            return Ok(());
        }
    }
    advance(duel, me, extra && !duel.in_extra_turn);
    Ok(())
}

/// KO first; else at MAX_TURNS the higher hp/max_hp (cross-multiplied); exact tie -> side 0.
pub fn winner(duel: &Duel, max_hp: [u16; 2]) -> Option<u8> {
    let [a, b] = duel.sides;
    if a.hp == 0 {
        return Some(1);
    }
    if b.hp == 0 {
        return Some(0);
    }
    if duel.turns >= MAX_TURNS {
        let l = u32::from(a.hp) * u32::from(max_hp[1]);
        let r = u32::from(b.hp) * u32::from(max_hp[0]);
        return Some(u8::from(r > l));
    }
    None
}

/// A uniform value below 100 by rejection sampling: the first seed byte below 200 (a multiple of
/// 100), rehashing the seed in the 2^-70 case that every byte is 200 or more.
fn percentile(seed: &[u8; 32]) -> u8 {
    let mut s = *seed;
    loop {
        if let Some(b) = s.iter().find(|&&b| b < 200) {
            return b % 100;
        }
        s = solana_sha256_hasher::hashv(&[&s]).to_bytes();
    }
}

/// Burst 70% if affordable, skill 50% if off cooldown, else Guard 1 in 4, else Basic. Always legal
/// resource-wise for `side`.
pub fn enemy_move(duel: &Duel, enemy: &Fighter, side: u8, seed: &[u8; 32]) -> Move {
    let r = percentile(seed);
    let s = side as usize & 1;
    if can(duel, enemy, s, Move::Burst).is_ok() && r < 70 {
        Move::Burst
    } else if can(duel, enemy, s, Move::Skill).is_ok() && r < 50 {
        Move::Skill
    } else if r.is_multiple_of(4) {
        Move::Guard
    } else {
        Move::Basic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Ability = Ability { cooldown: 0, cost: 0, effects: [Effect::None; 3] };

    fn ab(cooldown: u8, cost: u8, e: &[Effect]) -> Ability {
        let mut effects = [Effect::None; 3];
        effects[..e.len()].copy_from_slice(e);
        Ability { cooldown, cost, effects }
    }
    fn dmg(pct_atk: u16) -> Effect {
        Effect::Damage { pct_atk, pierce_bps: 0, lifesteal_bps: 0 }
    }
    fn kit(basic: &[Effect]) -> Kit {
        Kit { basic: ab(0, 0, basic), skill: NONE, burst: NONE }
    }
    fn st(hp: u16, atk: u16, def: u16, spd: u16) -> Stats {
        Stats { hp, atk, def, spd }
    }
    /// Side 0 (spd 20) moves first.
    fn pair<'a>(ka: &'a Kit, kb: &'a Kit) -> ([Fighter<'a>; 2], Duel) {
        let f = [
            Fighter { stats: st(100, 20, 10, 20), kit: ka },
            Fighter { stats: st(100, 20, 10, 10), kit: kb },
        ];
        let d = new_duel(&f[0], &f[1]);
        (f, d)
    }
    fn go(d: &mut Duel, f: &[Fighter; 2], side: u8, mv: Move) {
        act(d, [&f[0], &f[1]], side, mv).unwrap();
    }
    fn fails(r: Result<()>, name: &str) {
        assert!(r.unwrap_err().to_string().contains(name));
    }

    #[test]
    fn new_duel_order_and_hp() {
        let k = kit(&[]);
        let a = Fighter { stats: st(90, 1, 1, 5), kit: &k };
        let b = Fighter { stats: st(80, 1, 1, 9), kit: &k };
        let d = new_duel(&a, &b);
        assert_eq!((d.sides[0].hp, d.sides[1].hp, d.to_move), (90, 80, 1));
        assert_eq!(new_duel(&a, &a).to_move, 0);
    }

    #[test]
    fn basic_damage_formula_and_energy() {
        let k = kit(&[dmg(100)]);
        let (f, mut d) = pair(&k, &k);
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!(d.sides[1].hp, 100 - (20 - 10 / 2));
        assert_eq!((d.sides[0].energy, d.sides[1].energy), (GAIN_BASIC, GAIN_HIT));
        assert_eq!((d.to_move, d.turns), (1, 1));
        // min 1
        let k1 = kit(&[dmg(1)]);
        let (f, mut d) = pair(&k1, &k1);
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!(d.sides[1].hp, 99);
    }

    #[test]
    fn pierce_ignores_def() {
        let k = kit(&[Effect::Damage { pct_atk: 100, pierce_bps: 10_000, lifesteal_bps: 0 }]);
        let (f, mut d) = pair(&k, &k);
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!(d.sides[1].hp, 80);
        let k = kit(&[Effect::Damage { pct_atk: 100, pierce_bps: 5_000, lifesteal_bps: 0 }]);
        let (f, mut d) = pair(&k, &k);
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!(d.sides[1].hp, 100 - (20 - 2));
    }

    #[test]
    fn lifesteal_uses_hp_actually_removed() {
        let k = kit(&[Effect::Damage { pct_atk: 300, pierce_bps: 0, lifesteal_bps: 5_000 }]);
        let (f, mut d) = pair(&k, &k);
        d.sides[0].hp = 50;
        d.sides[1].hp = 8; // raw 60-5=55 but only 8 removed -> heal 4
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!((d.sides[1].hp, d.sides[0].hp), (0, 54));
        // shield absorbs: nothing removed, nothing healed
        let (f, mut d) = pair(&k, &k);
        d.sides[0].hp = 50;
        d.sides[1].shield = 80;
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!((d.sides[1].shield, d.sides[1].hp, d.sides[0].hp), (25, 100, 50));
        // heal never exceeds max hp
        let (f, mut d) = pair(&k, &k);
        d.sides[0].hp = 99;
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!(d.sides[0].hp, 100);
    }

    #[test]
    fn shield_absorbs_first_and_caps_at_half_max() {
        let ks = kit(&[Effect::Shield { pct_max_hp: 40 }]);
        let kd = kit(&[dmg(100)]);
        let (f, mut d) = pair(&ks, &kd);
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!(d.sides[0].shield, 40);
        go(&mut d, &f, 1, Move::Basic); // 15 dmg
        assert_eq!((d.sides[0].shield, d.sides[0].hp), (25, 100));
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!(d.sides[0].shield, 50); // 25+40 capped at 50
        d.sides[0].shield = 10;
        go(&mut d, &f, 1, Move::Basic); // 15: shield 10 gone, 5 to hp
        assert_eq!((d.sides[0].shield, d.sides[0].hp), (0, 95));
    }

    #[test]
    fn guard_halves_next_hit_only() {
        let k = kit(&[dmg(100)]);
        let (f, mut d) = pair(&k, &k);
        go(&mut d, &f, 0, Move::Guard);
        assert_eq!(d.sides[0].energy, GAIN_GUARD);
        go(&mut d, &f, 1, Move::Basic);
        assert_eq!(d.sides[0].hp, 100 - 7);
        go(&mut d, &f, 0, Move::Basic);
        go(&mut d, &f, 1, Move::Basic);
        assert_eq!(d.sides[0].hp, 93 - 15);
    }

    #[test]
    fn burn_ticks_at_turn_start_ignoring_shield_and_def() {
        let k = kit(&[Effect::Dot { pct_atk: 50, turns: 2 }]); // 10 per tick
        let (f, mut d) = pair(&k, &k);
        d.sides[1].shield = 30;
        d.sides[1].guarding = true;
        d.sides[1].def = Mod { bps: 5_000, turns: 3 };
        go(&mut d, &f, 0, Move::Basic);
        // ticked as the turn passed to side 1, before it acts
        assert_eq!((d.sides[1].hp, d.sides[1].shield, d.sides[1].dot_turns), (90, 30, 1));
        assert!(d.sides[1].guarding);
        go(&mut d, &f, 1, Move::Guard);
        go(&mut d, &f, 0, Move::Guard);
        assert_eq!((d.sides[1].hp, d.sides[1].dot_turns), (80, 0));
    }

    #[test]
    fn dot_refreshes_to_stronger_only() {
        let weak = kit(&[Effect::Dot { pct_atk: 25, turns: 2 }]); // 5
        let strong = kit(&[Effect::Dot { pct_atk: 50, turns: 1 }]); // 10
        let (f, mut d) = pair(&strong, &weak);
        go(&mut d, &f, 0, Move::Basic);
        // side 1 ticked 10 already (turns 1 -> 0); reapply weak by hand to a fresh duel
        let (f, mut d2) = pair(&weak, &weak);
        d2.sides[1].dot_dmg = 10;
        d2.sides[1].dot_turns = 1;
        go(&mut d2, &f, 0, Move::Basic);
        // weak 5 < 10 -> kept 10 (ticked once), duration extended to 2 then ticked to 1
        assert_eq!((d2.sides[1].dot_dmg, d2.sides[1].dot_turns, d2.sides[1].hp), (10, 1, 90));
        assert_eq!(d.sides[1].hp, 90);
    }

    #[test]
    fn heal_capped_at_max_hp() {
        let k = kit(&[Effect::Heal { pct_max_hp: 50 }]);
        let (f, mut d) = pair(&k, &k);
        d.sides[0].hp = 80;
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!(d.sides[0].hp, 100);
    }

    #[test]
    fn stun_skips_one_turn_then_immunity() {
        let k = kit(&[Effect::Stun { turns: 1 }]);
        let kb = kit(&[dmg(100)]);
        let (f, mut d) = pair(&k, &kb);
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!((d.to_move, d.sides[1].stun, d.sides[1].stun_immune), (0, 0, true));
        go(&mut d, &f, 0, Move::Basic); // immune: no stun
        assert_eq!((d.to_move, d.sides[1].stun), (1, 0));
        go(&mut d, &f, 1, Move::Basic);
        go(&mut d, &f, 0, Move::Basic); // stunnable again
        assert_eq!((d.to_move, d.sides[1].stun), (0, 0));
        assert!(d.sides[1].stun_immune);
    }

    #[test]
    fn extra_turn_once_never_chains() {
        let k = kit(&[Effect::ExtraTurn]);
        let (f, mut d) = pair(&k, &k);
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!((d.to_move, d.in_extra_turn), (0, true));
        go(&mut d, &f, 0, Move::Basic); // would chain; must not
        assert_eq!((d.to_move, d.in_extra_turn), (1, false));
    }

    #[test]
    fn skill_cooldown_blocks_until_ticked() {
        let k = Kit { basic: kit(&[dmg(100)]).basic, skill: ab(2, 0, &[dmg(100)]), burst: NONE };
        let (f, mut d) = pair(&k, &k);
        go(&mut d, &f, 0, Move::Skill);
        assert_eq!(d.sides[0].energy, GAIN_SKILL);
        go(&mut d, &f, 1, Move::Basic);
        fails(act(&mut d, [&f[0], &f[1]], 0, Move::Skill), "SkillOnCooldown");
        assert_eq!(d.turns, 2); // failed act changed nothing
        go(&mut d, &f, 0, Move::Basic);
        go(&mut d, &f, 1, Move::Basic);
        go(&mut d, &f, 0, Move::Skill);
    }

    #[test]
    fn burst_needs_energy_and_spends_it() {
        let k = Kit { basic: NONE, skill: NONE, burst: ab(0, 50, &[dmg(100)]) };
        let (f, mut d) = pair(&k, &k);
        fails(act(&mut d, [&f[0], &f[1]], 0, Move::Burst), "NotEnoughEnergy");
        d.sides[0].energy = 60;
        go(&mut d, &f, 0, Move::Burst);
        assert_eq!(d.sides[0].energy, 10);
        assert_eq!(d.sides[1].hp, 85);
    }

    #[test]
    fn turn_order_and_battle_over_errors() {
        let k = kit(&[dmg(100)]);
        let (f, mut d) = pair(&k, &k);
        fails(act(&mut d, [&f[0], &f[1]], 1, Move::Basic), "NotYourTurn");
        d.sides[1].hp = 0;
        fails(act(&mut d, [&f[0], &f[1]], 0, Move::Basic), "BattleOver");
    }

    #[test]
    fn cleanse_removes_dot_stun_negative_mods() {
        let k = kit(&[Effect::Cleanse]);
        let (f, mut d) = pair(&k, &k);
        let s = &mut d.sides[0];
        s.dot_dmg = 9;
        s.dot_turns = 2;
        s.stun = 1;
        s.atk = Mod { bps: -3_000, turns: 2 };
        s.def = Mod { bps: 2_000, turns: 2 };
        go(&mut d, &f, 0, Move::Basic);
        let s = d.sides[0];
        assert_eq!((s.dot_turns, s.stun, s.atk), (0, 0, Mod::default()));
        assert_eq!(s.def.bps, 2_000);
    }

    #[test]
    fn dispel_shield_zeroes_foe_shield() {
        let k = kit(&[Effect::DispelShield]);
        let (f, mut d) = pair(&k, &k);
        d.sides[1].shield = 40;
        d.sides[0].shield = 7;
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!((d.sides[1].shield, d.sides[0].shield), (0, 7));
    }

    #[test]
    fn modify_atk_down_reduces_damage() {
        let ka = kit(&[Effect::Modify { target: Who::Foe, stat: BuffStat::Atk, bps: -5_000, turns: 3 }]);
        let kb = kit(&[dmg(100)]);
        let (f, mut d) = pair(&ka, &kb);
        go(&mut d, &f, 0, Move::Basic);
        go(&mut d, &f, 1, Move::Basic); // atk 10 -> 10-5
        assert_eq!(d.sides[0].hp, 95);
        // clamp: -20000 behaves like -9000 (atk 2 -> 2-5 -> min 1)
        let ka = kit(&[Effect::Modify { target: Who::Foe, stat: BuffStat::Atk, bps: -20_000, turns: 3 }]);
        let (f, mut d) = pair(&ka, &kb);
        go(&mut d, &f, 0, Move::Basic);
        go(&mut d, &f, 1, Move::Basic);
        assert_eq!(d.sides[0].hp, 99);
    }

    #[test]
    fn energy_effect_clamps() {
        let k = kit(&[
            Effect::Energy { target: Who::Foe, amount: -50 },
            Effect::Energy { target: Who::Me, amount: 100 },
        ]);
        let (f, mut d) = pair(&k, &k);
        d.sides[1].energy = 30;
        go(&mut d, &f, 0, Move::Basic);
        assert_eq!((d.sides[1].energy, d.sides[0].energy), (0, ENERGY_MAX));
    }

    #[test]
    fn turn_cap_picks_higher_hp_percent() {
        let k = kit(&[Effect::Heal { pct_max_hp: 1 }]);
        let f = [
            Fighter { stats: st(400, 1, 1, 20), kit: &k },
            Fighter { stats: st(200, 1, 1, 10), kit: &k },
        ];
        let mut d = new_duel(&f[0], &f[1]);
        d.sides[0].hp = 100; // 25%
        d.sides[1].hp = 100; // 50%
        let maxhp = [400, 200];
        assert_eq!(winner(&d, maxhp), None);
        while d.turns < MAX_TURNS {
            let s = d.to_move;
            go(&mut d, &f, s, Move::Basic);
            assert!(d.turns >= MAX_TURNS || winner(&d, maxhp).is_none());
        }
        assert_eq!(d.turns, MAX_TURNS);
        assert_eq!(winner(&d, maxhp), Some(1));
        let s = d.to_move;
        fails(act(&mut d, [&f[0], &f[1]], s, Move::Basic), "BattleOver");
        // exact tie -> side 0
        d.sides[0].hp = 200;
        d.sides[1].hp = 100;
        assert_eq!(winner(&d, maxhp), Some(0));
        // KO beats everything
        d.sides[0].hp = 0;
        assert_eq!(winner(&d, maxhp), Some(1));
    }

    fn script(seed: u64) -> Duel {
        let k = Kit {
            basic: ab(0, 0, &[dmg(100)]),
            skill: ab(2, 0, &[dmg(80), Effect::Dot { pct_atk: 40, turns: 2 }]),
            burst: ab(0, 40, &[dmg(150), Effect::ExtraTurn]),
        };
        let (f, mut d) = pair(&k, &k);
        let mut x = seed | 1;
        while winner(&d, [100, 100]).is_none() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let s = d.to_move;
            let mv = [Move::Basic, Move::Skill, Move::Burst, Move::Guard][(x % 4) as usize];
            let mv = if check_legal(&d, &f[s as usize], s, mv).is_ok() { mv } else { Move::Basic };
            go(&mut d, &f, s, mv);
        }
        d
    }

    #[test]
    fn deterministic() {
        assert_eq!(script(7), script(7));
        assert_ne!(script(7), script(8));
    }

    #[test]
    fn sim_brannoc_vs_mossback() {
        let brannoc = Kit {
            basic: ab(0, 0, &[dmg(100)]),
            skill: ab(2, 0, &[
                dmg(160),
                Effect::Modify { target: Who::Me, stat: BuffStat::Def, bps: -3_000, turns: 2 },
            ]),
            burst: ab(0, 60, &[Effect::Damage { pct_atk: 120, pierce_bps: 0, lifesteal_bps: 5_000 }]),
        };
        let mossback = Kit {
            basic: ab(0, 0, &[dmg(100)]),
            skill: ab(3, 0, &[Effect::Shield { pct_max_hp: 20 }]),
            burst: ab(0, 100, &[dmg(100), Effect::Shield { pct_max_hp: 20 }]),
        };
        let f = [
            Fighter { stats: st(140, 22, 9, 12), kit: &brannoc },
            Fighter { stats: st(120, 9, 16, 5), kit: &mossback },
        ];
        let maxhp = [140, 120];
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..200 {
            let mut d = new_duel(&f[0], &f[1]);
            assert_eq!(d.to_move, 0);
            while winner(&d, maxhp).is_none() {
                let s = d.to_move;
                let me = &f[s as usize];
                let r = next();
                let mv = if r % 3 == 0 {
                    let mut seed = [0u8; 32];
                    seed[0] = (r >> 8) as u8;
                    let m = enemy_move(&d, me, s, &seed);
                    check_legal(&d, me, s, m).expect("enemy_move must be legal");
                    m
                } else {
                    let mv = [Move::Basic, Move::Skill, Move::Burst, Move::Guard][((r >> 16) % 4) as usize];
                    if check_legal(&d, me, s, mv).is_ok() { mv } else { Move::Basic }
                };
                act(&mut d, [&f[0], &f[1]], s, mv).unwrap();
                assert!(d.turns <= MAX_TURNS);
            }
            assert!(winner(&d, maxhp).is_some());
        }
    }

    #[test]
    fn enemy_move_follows_thresholds() {
        let k = Kit { basic: NONE, skill: ab(2, 0, &[]), burst: ab(0, 40, &[]) };
        let (f, mut d) = pair(&k, &k);
        let seed = |b: u8| {
            let mut s = [0u8; 32];
            s[0] = b;
            s
        };
        assert_eq!(enemy_move(&d, &f[0], 0, &seed(10)), Move::Skill);
        assert_eq!(enemy_move(&d, &f[0], 0, &seed(61)), Move::Basic);
        assert_eq!(enemy_move(&d, &f[0], 0, &seed(64)), Move::Guard);
        d.sides[0].energy = 40;
        assert_eq!(enemy_move(&d, &f[0], 0, &seed(69)), Move::Burst);
        assert_eq!(enemy_move(&d, &f[0], 0, &seed(75)), Move::Basic);
    }

    /// codex L8: `seed[0] % 100` made Burst 196/256 likely instead of 70%. Only bytes below 200 count,
    /// so every percentile has the same odds, and a rejected byte defers to the next one.
    #[test]
    fn enemy_move_odds_are_uniform() {
        let k = Kit { basic: NONE, skill: ab(2, 0, &[]), burst: ab(0, 40, &[]) };
        let (f, mut d) = pair(&k, &k);
        d.sides[0].energy = 40;
        let seed = |a: u8, b: u8| {
            let mut s = [0u8; 32];
            (s[0], s[1]) = (a, b);
            s
        };
        let mut burst = 0;
        for b in 0..=255u8 {
            let mv = enemy_move(&d, &f[0], 0, &seed(b, 85));
            if b < 200 {
                burst += u32::from(mv == Move::Burst);
            } else {
                assert_eq!(mv, Move::Basic, "byte {b} is rejected, so 85 decides");
            }
        }
        assert_eq!(burst, 140, "70% of the accepted bytes");
    }
}
