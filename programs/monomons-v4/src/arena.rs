//! Arena 3v3: both sides pick an action, then `resolve_turn` runs the pair. docs/DESIGN-v4-arena.md section 1.
//! Pure and deterministic given (field, snaps, actions, coin). The ability math is `combat::apply_effect`.
use crate::combat::{apply_effect, gain, pair_mut, tick};
use crate::types::*;

pub type Snaps = [[Snap; TEAM]; 2];

const BASIC: Action = Action::Use(Move::Basic);

/// Full hp, slot 0 leads.
pub fn new_field(s: &Snaps) -> Field {
    let mut f = Field::default();
    for (team, snaps) in f.team.iter_mut().zip(s) {
        for (h, snap) in team.iter_mut().zip(snaps) {
            h.hp = snap.stats.hp;
        }
    }
    f
}

pub fn active(f: &Field, side: usize) -> &HeroState {
    &f.team[side][f.active[side] as usize]
}

fn active_snap(f: &Field, s: &Snaps, side: usize) -> Snap {
    s[side][f.active[side] as usize]
}

/// A live team slot other than the active one.
pub fn can_switch(f: &Field, side: usize, slot: u8) -> bool {
    (slot as usize) < TEAM && slot != f.active[side] && f.team[side][slot as usize].hp > 0
}

fn usable(h: &HeroState, kit: &Kit, m: Move) -> bool {
    match m {
        Move::Skill => h.skill_cd == 0,
        Move::Burst => h.energy >= kit.burst.cost,
        Move::Basic | Move::Guard => true,
    }
}

/// Checked against the field at the start of the turn; an illegal action resolves as `Use(Basic)`.
pub fn legal(f: &Field, s: &Snaps, side: usize, a: Action) -> bool {
    match a {
        Action::Switch(slot) => can_switch(f, side, slot),
        Action::Use(m) => usable(active(f, side), &active_snap(f, s, side).kit, m),
    }
}

fn priority(a: Action, quick: bool) -> u8 {
    let p = match a {
        Action::Switch(_) => 3,
        Action::Use(Move::Guard) => 2,
        Action::Use(_) => 0,
    };
    p + u8::from(quick)
}

/// Switching out clears the volatiles; hp, energy, cooldown and burn stay with the hero.
fn switch(f: &mut Field, side: usize, slot: u8) {
    let h = &mut f.team[side][f.active[side] as usize];
    h.atk = Mod::default();
    h.def = Mod::default();
    h.shield = 0;
    h.guarding = false;
    h.stun = 0;
    h.stun_immune = false;
    f.active[side] = slot;
}

/// Replaces `side`'s active with `slot`, or with its first live backup if `slot` can't be switched to.
/// No-op when the side has no live backup.
pub fn replace(f: &mut Field, side: usize, slot: u8) {
    let slot = if can_switch(f, side, slot) {
        Some(slot)
    } else {
        (0..TEAM as u8).find(|&i| can_switch(f, side, i))
    };
    if let Some(slot) = slot {
        switch(f, side, slot);
    }
}

fn act(f: &mut Field, s: &Snaps, side: usize, a: Action) {
    let foe = 1 - side;
    let (mi, fi) = (f.active[side] as usize, f.active[foe] as usize);
    if f.team[side][mi].hp == 0 {
        return;
    }
    let m = match a {
        Action::Switch(slot) => return switch(f, side, slot),
        Action::Use(m) => m,
    };
    if m != Move::Guard && f.team[foe][fi].hp == 0 {
        return;
    }
    let (sm, sf) = (s[side][mi], s[foe][fi]);
    let (mine, theirs) = pair_mut(&mut f.team, side);
    let (me, them) = (&mut mine[mi], &mut theirs[fi]);
    if me.stun > 0 {
        me.stun = 0;
        me.stun_immune = true;
        return;
    }
    // The foe may have drained this hero's energy earlier in the turn.
    let m = if usable(me, &sm.kit, m) { m } else { Move::Basic };
    let ability = match m {
        Move::Guard => {
            me.guarding = true;
            return gain(me, GAIN_GUARD);
        }
        Move::Basic => sm.kit.basic,
        Move::Skill => sm.kit.skill,
        Move::Burst => sm.kit.burst,
    };
    match m {
        Move::Skill => {
            me.skill_cd = ability.cooldown;
            gain(me, GAIN_SKILL);
        }
        Move::Burst => me.energy = me.energy.saturating_sub(ability.cost),
        _ => gain(me, GAIN_BASIC),
    }
    let mult = u64::from(CHART[sm.element as usize][sf.element as usize]);
    // Guard halves every hit this turn; apply_effect clears it after one hit, so restore it.
    let guarded = them.guarding;
    let mut quick = false;
    for e in ability.effects.iter().take_while(|e| **e != Effect::None) {
        apply_effect(me, them, &sm.stats, &sf.stats, mult, e, &mut quick);
        them.guarding = guarded;
        if me.hp == 0 || them.hp == 0 {
            break;
        }
    }
    if quick {
        f.quick[side] = true;
    }
}

fn alive(f: &Field, side: usize) -> usize {
    f.team[side].iter().filter(|h| h.hp > 0).count()
}

/// More heroes alive, then the higher Σhp / Σmax_hp (cross-multiplied), then a draw.
fn on_cap(f: &Field, s: &Snaps) -> Outcome {
    let (a0, a1) = (alive(f, 0), alive(f, 1));
    if a0 != a1 {
        return Outcome::Win(u8::from(a1 > a0));
    }
    let hp = |side: usize| f.team[side].iter().map(|h| u64::from(h.hp)).sum::<u64>();
    let max = |side: usize| s[side].iter().map(|x| u64::from(x.stats.hp)).sum::<u64>();
    let (l, r) = (hp(0) * max(1), hp(1) * max(0));
    match l.cmp(&r) {
        core::cmp::Ordering::Greater => Outcome::Win(0),
        core::cmp::Ordering::Less => Outcome::Win(1),
        core::cmp::Ordering::Equal => Outcome::Draw,
    }
}

/// One simultaneous turn: order by (priority, speed, coin), act, then end-of-turn ticks.
pub fn resolve_turn(f: &mut Field, s: &Snaps, a: [Action; 2], coin: bool) -> Outcome {
    let a = [0, 1].map(|i| if legal(f, s, i, a[i]) { a[i] } else { BASIC });
    let prio = [0, 1].map(|i| priority(a[i], f.quick[i]));
    f.quick = [false; 2];
    let spd = [0, 1].map(|i| active_snap(f, s, i).stats.spd);
    let first = if prio[0] != prio[1] {
        usize::from(prio[1] > prio[0])
    } else if spd[0] != spd[1] {
        usize::from(spd[1] > spd[0])
    } else {
        usize::from(coin)
    };
    let immune_before = [0, 1].map(|i| active(f, i).stun_immune);
    for side in [first, 1 - first] {
        act(f, s, side, a[side]);
    }
    // The two actives' ticks touch only themselves, so their order is unobservable.
    for (side, was_immune) in immune_before.into_iter().enumerate() {
        let i = f.active[side] as usize;
        let h = &mut f.team[side][i];
        h.guarding = false;
        if h.hp == 0 {
            continue;
        }
        if h.dot_turns > 0 {
            h.hp = h.hp.saturating_sub(h.dot_dmg);
            h.dot_turns -= 1;
        }
        tick(&mut h.atk);
        tick(&mut h.def);
        h.skill_cd = h.skill_cd.saturating_sub(1);
        if was_immune {
            h.stun_immune = false;
        }
    }
    f.turn = f.turn.saturating_add(1);

    match (alive(f, 0), alive(f, 1)) {
        (0, 0) => return Outcome::Draw,
        (0, _) => return Outcome::Win(1),
        (_, 0) => return Outcome::Win(0),
        _ => {}
    }
    if f.turn >= ARENA_MAX_TURNS {
        return on_cap(f, s);
    }
    let down = [0, 1].map(|i| active(f, i).hp == 0);
    if down[0] || down[1] {
        Outcome::Replace(down)
    } else {
        Outcome::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::tests::roster;
    use Element::*;

    const N: Effect = Effect::None;
    const NONE: Ability = Ability { cooldown: 0, cost: 0, effects: [N; 3] };

    fn ab(cooldown: u8, cost: u8, e: &[Effect]) -> Ability {
        let mut effects = [N; 3];
        effects[..e.len()].copy_from_slice(e);
        Ability { cooldown, cost, effects }
    }
    fn dmg(pct_atk: u16) -> Effect {
        Effect::Damage { pct_atk, pierce_bps: 0, lifesteal_bps: 0 }
    }
    fn st(hp: u16, atk: u16, def: u16, spd: u16) -> Stats {
        Stats { hp, atk, def, spd }
    }
    fn kit(basic: &[Effect]) -> Kit {
        Kit { basic: ab(0, 0, basic), skill: NONE, burst: NONE }
    }
    fn snap(stats: Stats, kit: Kit, element: Element) -> Snap {
        Snap { hero_id: 0, element, stats, kit }
    }
    /// The proposed roster mapping of section 1.1.
    fn element_of(id: u16) -> Element {
        match id {
            101 | 201 | 301 => Fire,
            102 | 302 | 304 => Earth,
            103 | 206 | 306 => Wind,
            104 | 203 | 305 => Water,
            202 | 204 => Shadow,
            _ => Light,
        }
    }
    fn hero(id: u16) -> Snap {
        let (_, _, stats, kit) = roster().into_iter().find(|h| h.0 == id).unwrap();
        Snap { hero_id: id, element: element_of(id), stats, kit }
    }
    fn team(ids: [u16; 3]) -> [Snap; 3] {
        ids.map(hero)
    }
    /// Three copies of `x` per side; side 0 has spd 20, side 1 spd 10.
    fn duo(k0: Kit, k1: Kit) -> (Snaps, Field) {
        let s = [[snap(st(100, 20, 10, 20), k0, Fire); 3], [snap(st(100, 20, 10, 10), k1, Fire); 3]];
        (s, new_field(&s))
    }
    const B: Action = Action::Use(Move::Basic);
    const G: Action = Action::Use(Move::Guard);
    const SK: Action = Action::Use(Move::Skill);

    #[test]
    fn chart_cycle_and_light_shadow() {
        let c = |a: Element, d: Element| CHART[a as usize][d as usize];
        for (a, d) in [(Water, Fire), (Fire, Wind), (Wind, Earth), (Earth, Water), (Light, Shadow), (Shadow, Light)] {
            assert_eq!((c(a, d), c(d, a)), (15_000, if matches!(a, Light | Shadow) { 15_000 } else { 7_500 }));
        }
        for e in [Fire, Water, Wind, Earth, Light, Shadow] {
            assert_eq!(c(e, e), 10_000);
        }
        assert_eq!(c(Fire, Earth), 10_000);
        assert_eq!(c(Light, Fire), 10_000);
    }

    #[test]
    fn worked_example_ilyth_switches_out_of_korrath_def_up() {
        let s = [team([103, 101, 301]), team([102, 302, 304])];
        let mut f = new_field(&s);
        assert_eq!(resolve_turn(&mut f, &s, [B, SK], false), Outcome::Continue);
        let k = f.team[1][0];
        assert_eq!((k.hp, k.shield, k.def), (153, 43, Mod { bps: 4_000, turns: 1 }));
        assert_eq!((f.team[0][0].energy, k.energy), (GAIN_BASIC, GAIN_HIT + GAIN_SKILL));

        assert_eq!(resolve_turn(&mut f, &s, [Action::Switch(1), B], false), Outcome::Continue);
        assert_eq!(f.active, [1, 0]);
        assert_eq!(f.team[0][1].hp, 122, "Korrath's Basic hit the incoming Seravine");
        assert_eq!(f.team[0][0].hp, 112);
        let k = f.team[1][0];
        assert_eq!((k.shield, k.def, k.skill_cd), (51, Mod::default(), 1));
        assert_eq!(f.turn, 2);
    }

    #[test]
    fn chart_scales_damage_but_not_burn() {
        let k = kit(&[dmg(100), Effect::Dot { pct_atk: 50, turns: 1 }]);
        let hit = |att: Element, def: Element| {
            let s = [[snap(st(100, 20, 10, 20), k, att); 3], [snap(st(100, 1, 10, 10), kit(&[]), def); 3]];
            let mut f = new_field(&s);
            resolve_turn(&mut f, &s, [B, G], false);
            100 - f.team[1][0].hp
        };
        // base 15, guard halves; burn 10 at end of turn is neutral
        assert_eq!(hit(Fire, Fire), 7 + 10);
        assert_eq!(hit(Fire, Wind), 11 + 10);
        assert_eq!(hit(Fire, Water), 5 + 10);
    }

    #[test]
    fn switch_clears_volatiles_and_keeps_status() {
        let (s, mut f) = duo(kit(&[]), kit(&[]));
        let h = &mut f.team[0][0];
        *h = HeroState {
            hp: 50,
            shield: 9,
            energy: 40,
            skill_cd: 2,
            stun: 0,
            stun_immune: true,
            guarding: true,
            dot_dmg: 5,
            dot_turns: 2,
            atk: Mod { bps: 2_000, turns: 2 },
            def: Mod { bps: -2_000, turns: 2 },
        };
        resolve_turn(&mut f, &s, [Action::Switch(2), G], false);
        assert_eq!(f.active[0], 2);
        let h = f.team[0][0];
        assert_eq!((h.hp, h.energy, h.skill_cd, h.dot_dmg, h.dot_turns), (50, 40, 2, 5, 2), "benched: no ticks");
        assert_eq!((h.shield, h.atk, h.def, h.guarding, h.stun_immune), (0, Mod::default(), Mod::default(), false, false));
    }

    #[test]
    fn slower_guard_moves_before_a_faster_attack_and_halves_every_hit() {
        let (s, mut f) = duo(kit(&[dmg(100), dmg(100)]), kit(&[]));
        resolve_turn(&mut f, &s, [B, G], false);
        assert_eq!(f.team[1][0].hp, 100 - 7 - 7);
        assert!(!f.team[1][0].guarding, "guard clears at end of turn");
        resolve_turn(&mut f, &s, [B, B], false);
        assert_eq!(f.team[1][0].hp, 86 - 15 - 15);
    }

    #[test]
    fn switch_goes_first_and_takes_the_hit() {
        let (s, mut f) = duo(kit(&[]), kit(&[dmg(100)]));
        resolve_turn(&mut f, &s, [Action::Switch(1), B], false);
        assert_eq!((f.team[0][0].hp, f.team[0][1].hp), (100, 85));
    }

    #[test]
    fn quick_gives_the_next_action_priority() {
        let stun = Effect::Stun { turns: 1 };
        let slow = Kit { basic: ab(0, 0, &[stun]), skill: ab(2, 0, &[Effect::ExtraTurn]), burst: NONE };
        let (s, mut f) = duo(kit(&[dmg(100)]), slow);
        resolve_turn(&mut f, &s, [B, SK], false);
        assert_eq!(f.quick, [false, true]);
        // Quick Basic (priority 1) beats the faster side's Basic: its stun cancels that action.
        resolve_turn(&mut f, &s, [B, B], false);
        assert_eq!(f.team[1][0].hp, 85, "only turn 1's hit landed");
        assert_eq!(f.quick, [false, false], "consumed");
        assert!(f.team[0][0].stun_immune);
    }

    #[test]
    fn exact_speed_tie_goes_to_the_coin_side() {
        let k = kit(&[Effect::Stun { turns: 1 }, dmg(100)]);
        let s = [[snap(st(100, 20, 10, 15), k, Fire); 3]; 2];
        for coin in [false, true] {
            let mut f = new_field(&s);
            resolve_turn(&mut f, &s, [B, B], coin);
            let (w, l) = if coin { (1, 0) } else { (0, 1) };
            assert_eq!((f.team[w][0].hp, f.team[l][0].hp), (100, 85));
            assert!(f.team[l][0].stun_immune);
        }
    }

    #[test]
    fn stun_cancels_an_unacted_action_then_one_turn_of_immunity() {
        let (s, mut f) = duo(kit(&[Effect::Stun { turns: 1 }]), kit(&[dmg(100)]));
        resolve_turn(&mut f, &s, [B, B], false);
        assert_eq!(f.team[0][0].hp, 100, "cancelled");
        assert_eq!((f.team[1][0].stun, f.team[1][0].stun_immune), (0, true));
        resolve_turn(&mut f, &s, [B, B], false);
        assert_eq!(f.team[0][0].hp, 85, "immune: acts");
        assert!(!f.team[1][0].stun_immune, "immunity lasted one turn");
        resolve_turn(&mut f, &s, [B, B], false);
        assert_eq!(f.team[0][0].hp, 85, "stunnable again");
    }

    #[test]
    fn stun_after_the_target_acted_cancels_its_next_action() {
        let (s, mut f) = duo(kit(&[dmg(100)]), kit(&[Effect::Stun { turns: 1 }]));
        resolve_turn(&mut f, &s, [B, B], false);
        assert_eq!((f.team[1][0].hp, f.team[0][0].stun), (85, 1));
        resolve_turn(&mut f, &s, [B, B], false);
        assert_eq!(f.team[1][0].hp, 85);
        assert_eq!((f.team[0][0].stun, f.team[0][0].stun_immune), (0, true));
    }

    #[test]
    fn a_fainted_active_skips_its_action_and_asks_for_a_replacement() {
        let (s, mut f) = duo(kit(&[dmg(300)]), kit(&[dmg(100)]));
        f.team[1][0].hp = 30;
        assert_eq!(resolve_turn(&mut f, &s, [B, B], false), Outcome::Replace([false, true]));
        assert_eq!(f.team[0][0].hp, 100);
        assert_eq!(f.team[1][0].energy, GAIN_HIT, "no energy spent or gained by the fainted hero's action");
        replace(&mut f, 1, 0);
        assert_eq!(f.active[1], 1, "a fainted slot is coerced to the first live backup");
        replace(&mut f, 1, 2);
        assert_eq!(f.active[1], 2);
    }

    #[test]
    fn ability_into_a_fainted_foe_is_skipped() {
        let (s, mut f) = duo(kit(&[dmg(300)]), kit(&[]));
        f.team[1][0].hp = 1;
        f.team[1][0].dot_dmg = 9;
        f.team[1][0].dot_turns = 1;
        // side 1 faster via Guard priority: guards, then side 0 KOs through it
        resolve_turn(&mut f, &s, [B, G], false);
        assert_eq!(f.team[1][0].hp, 0);
    }

    #[test]
    fn illegal_actions_resolve_as_basic() {
        let k = Kit { basic: ab(0, 0, &[dmg(100)]), skill: ab(2, 0, &[dmg(300)]), burst: ab(0, 50, &[dmg(300)]) };
        for a in [Action::Switch(0), Action::Switch(1), Action::Switch(3), SK, Action::Use(Move::Burst)] {
            let (s, mut f) = duo(k, kit(&[]));
            f.team[0][0].skill_cd = 1;
            f.team[0][1].hp = 0;
            resolve_turn(&mut f, &s, [a, G], false);
            assert_eq!((f.active[0], f.team[1][0].hp), (0, 93), "{a:?}");
        }
    }

    #[test]
    fn drained_energy_turns_a_burst_into_a_basic() {
        let drain = kit(&[Effect::Energy { target: Who::Foe, amount: -60 }]);
        let k = Kit { basic: ab(0, 0, &[dmg(100)]), skill: NONE, burst: ab(0, 50, &[dmg(300)]) };
        let (s, mut f) = duo(drain, k);
        f.team[1][0].energy = 50;
        resolve_turn(&mut f, &s, [B, Action::Use(Move::Burst)], false);
        assert_eq!(f.team[0][0].hp, 85);
        assert_eq!(f.team[1][0].energy, GAIN_BASIC);
    }

    #[test]
    fn end_of_turn_burn_mods_and_cooldown() {
        let k = Kit {
            basic: ab(0, 0, &[Effect::Dot { pct_atk: 50, turns: 2 }]),
            skill: ab(2, 0, &[Effect::Modify { target: Who::Foe, stat: BuffStat::Def, bps: -5_000, turns: 2 }]),
            burst: NONE,
        };
        let (s, mut f) = duo(k, kit(&[]));
        f.team[1][0].shield = 30;
        resolve_turn(&mut f, &s, [B, G], false);
        let h = f.team[1][0];
        assert_eq!((h.hp, h.shield, h.dot_turns), (90, 30, 1), "burn ignores shield and guard");
        resolve_turn(&mut f, &s, [SK, G], false);
        assert_eq!((f.team[1][0].hp, f.team[1][0].def), (80, Mod { bps: -5_000, turns: 1 }));
        assert_eq!(f.team[0][0].skill_cd, 1);
        assert!(!legal(&f, &s, 0, SK));
        resolve_turn(&mut f, &s, [B, G], false);
        assert_eq!(f.team[1][0].def, Mod::default(), "a 2-turn mod lasts the turn it lands plus one");
        assert!(legal(&f, &s, 0, SK));
    }

    #[test]
    fn last_hero_down_wins_and_a_double_wipe_draws() {
        let (s, mut f) = duo(kit(&[dmg(300)]), kit(&[dmg(300)]));
        f.team[1] = [HeroState { hp: 5, ..Default::default() }, HeroState::default(), HeroState::default()];
        assert_eq!(resolve_turn(&mut f, &s, [B, B], false), Outcome::Win(0));

        let (s, mut f) = duo(kit(&[]), kit(&[]));
        for side in 0..2 {
            f.team[side] = [HeroState { hp: 5, dot_dmg: 9, dot_turns: 1, ..Default::default() }, HeroState::default(), HeroState::default()];
        }
        assert_eq!(resolve_turn(&mut f, &s, [G, G], false), Outcome::Draw);
    }

    #[test]
    fn turn_cap_decides_on_heroes_left_then_hp_share_then_draw() {
        let (s, f0) = duo(kit(&[]), kit(&[]));
        let mut f = f0;
        f.turn = ARENA_MAX_TURNS - 1;
        f.team[0][2].hp = 0;
        assert_eq!(resolve_turn(&mut f, &s, [G, G], false), Outcome::Win(1));
        let mut f = f0;
        f.turn = ARENA_MAX_TURNS - 1;
        f.team[0][2].hp = 99;
        assert_eq!(resolve_turn(&mut f, &s, [G, G], false), Outcome::Win(1));
        let mut f = f0;
        f.turn = ARENA_MAX_TURNS - 1;
        assert_eq!(resolve_turn(&mut f, &s, [G, G], false), Outcome::Draw);
        let mut f = f0;
        f.turn = ARENA_MAX_TURNS - 2;
        assert_eq!(resolve_turn(&mut f, &s, [G, G], false), Outcome::Continue);
    }

    /// A random legal-or-not script over the real roster, replacing fainted actives as needed.
    fn script(seed: u64) -> (Field, Outcome) {
        let s = [team([103, 202, 305]), team([102, 204, 301])];
        let mut f = new_field(&s);
        let mut x = seed | 1;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        loop {
            let a = [0, 1].map(|_| {
                let r = next();
                match r % 6 {
                    0..=3 => Action::Use([Move::Basic, Move::Skill, Move::Burst, Move::Guard][(r % 4) as usize]),
                    _ => Action::Switch(((r >> 8) % 3) as u8),
                }
            });
            match resolve_turn(&mut f, &s, a, next() & 1 == 1) {
                Outcome::Continue => {}
                Outcome::Replace(down) => {
                    for (side, _) in down.iter().enumerate().filter(|d| *d.1) {
                        replace(&mut f, side, (next() % 3) as u8);
                    }
                }
                o => return (f, o),
            }
            assert!(f.turn <= ARENA_MAX_TURNS);
        }
    }

    #[test]
    fn deterministic_and_always_ends() {
        assert_eq!(script(7), script(7));
        assert_ne!(script(7), script(8));
        for seed in 0..300 {
            let (f, o) = script(seed);
            assert!(matches!(o, Outcome::Win(_) | Outcome::Draw));
            assert!(f.turn <= ARENA_MAX_TURNS);
        }
    }
}
