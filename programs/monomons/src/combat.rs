//! Pure combat rules shared by PvP and PvE.
use anchor_lang::prelude::*;

use crate::errors::MonomonsError;
use crate::state::{Battle, Stats};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
    Attack,
    Special,
    Guard,
}

impl TryFrom<u8> for Move {
    type Error = Error;
    fn try_from(v: u8) -> Result<Self> {
        match v {
            0 => Ok(Move::Attack),
            1 => Ok(Move::Special),
            2 => Ok(Move::Guard),
            _ => err!(MonomonsError::BadMove),
        }
    }
}

pub fn check_special(battle: &Battle, side: u8, mv: Move) -> Result<()> {
    require!(
        !(mv == Move::Special && battle.special_used[side as usize]),
        MonomonsError::SpecialUsed
    );
    Ok(())
}

/// Applies `side`'s move against the other side. `stats` is indexed by side.
pub fn apply(battle: &mut Battle, stats: &[Stats; 2], side: u8, mv: Move) -> Result<()> {
    check_special(battle, side, mv)?;
    let (me, them) = (side as usize, 1 - side as usize);
    let (atk, def) = (stats[me].atk, stats[them].def);
    let raw = match mv {
        Move::Guard => {
            battle.guarding[me] = true;
            return Ok(());
        }
        Move::Attack => atk.saturating_sub(def / 2),
        Move::Special => {
            battle.special_used[me] = true;
            atk.saturating_mul(2).saturating_sub(def / 2)
        }
    };
    let mut damage = raw.max(1);
    if battle.guarding[them] {
        battle.guarding[them] = false;
        damage = (damage / 2).max(1);
    }
    battle.hp[them] = battle.hp[them].saturating_sub(damage);
    Ok(())
}

/// The winning side once the other side is at 0 HP.
pub fn winner(battle: &Battle) -> Option<u8> {
    match battle.hp {
        [0, _] => Some(1),
        [_, 0] => Some(0),
        _ => None,
    }
}

/// The side that moves first: higher speed, the challenger on a tie.
pub fn first_mover(challenger: &Stats, opponent: &Stats) -> u8 {
    if opponent.spd > challenger.spd {
        1
    } else {
        0
    }
}

/// The enemy's move from the turn's randomness: 60% attack, 20% guard, 20% special (attack once special is spent).
pub fn enemy_move(value: &[u8; 32], special_used: bool) -> Move {
    match value[0] % 10 {
        0..=5 => Move::Attack,
        6..=7 => Move::Guard,
        _ if special_used => Move::Attack,
        _ => Move::Special,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Mode, Status};

    fn battle() -> Battle {
        Battle {
            mode: Mode::Pvp,
            status: Status::Active,
            challenger: Pubkey::default(),
            challenger_char: Pubkey::default(),
            opponent: Pubkey::default(),
            opponent_char: Pubkey::default(),
            target: None,
            enemy: Pubkey::default(),
            wager: 0,
            hp: [100, 100],
            special_used: [false; 2],
            guarding: [false; 2],
            to_move: 0,
            turn: 0,
            deadline_slot: 0,
            pending_move: 0,
            pending_randomness: Pubkey::default(),
            winner: 0,
            bump: 0,
        }
    }

    const S: [Stats; 2] = [
        Stats { hp: 100, atk: 12, def: 10, spd: 10 },
        Stats { hp: 100, atk: 20, def: 30, spd: 9 },
    ];

    #[test]
    fn attack_and_special_damage() {
        let mut b = battle();
        apply(&mut b, &S, 1, Move::Attack).unwrap();
        assert_eq!(b.hp[0], 100 - (20 - 5));
        apply(&mut b, &S, 1, Move::Special).unwrap();
        assert_eq!(b.hp[0], 85 - (40 - 5));
        assert!(apply(&mut b, &S, 1, Move::Special).is_err());
    }

    #[test]
    fn damage_is_at_least_one() {
        let mut b = battle();
        apply(&mut b, &S, 0, Move::Attack).unwrap();
        assert_eq!(b.hp[1], 99);
    }

    #[test]
    fn guard_halves_only_the_next_hit() {
        let mut b = battle();
        apply(&mut b, &S, 0, Move::Guard).unwrap();
        apply(&mut b, &S, 1, Move::Attack).unwrap();
        assert_eq!(b.hp[0], 100 - 7);
        apply(&mut b, &S, 1, Move::Attack).unwrap();
        assert_eq!(b.hp[0], 93 - 15);
    }

    #[test]
    fn ko_names_the_winner() {
        let mut b = battle();
        b.hp = [100, 1];
        apply(&mut b, &S, 0, Move::Attack).unwrap();
        assert_eq!(winner(&b), Some(0));
    }

    #[test]
    fn faster_side_moves_first_and_ties_go_to_challenger() {
        assert_eq!(first_mover(&S[0], &S[1]), 0);
        assert_eq!(first_mover(&S[1], &S[0]), 1);
        assert_eq!(first_mover(&S[0], &S[0]), 0);
    }
}
