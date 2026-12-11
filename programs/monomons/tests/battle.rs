#![allow(dead_code)]
//! Battle system (IX-10 to IX-18) behaviour tests and the B1 to B7 invariant fuzz.

mod common;

use std::collections::{BTreeMap, HashMap};

use anchor_lang::{error::ERROR_CODE_OFFSET, prelude::Pubkey};
use anchor_spl::token;
use common::*;
use litesvm::types::TransactionResult;
use monomons::{accounts, constants::STAT_RANGES, errors::MonomonsError as E, gacha, instruction, state::*};
use solana_keypair::Keypair;
use solana_signer::Signer;

// ---------- characters with chosen stats ----------

#[derive(Clone, Copy)]
struct Spec {
    tier: usize,
    hp: u16,
    atk: u16,
    def: u16,
    spd: u16,
}

const MID: Spec = Spec { tier: 0, hp: 90, atk: 12, def: 10, spd: 10 };
const FAST: Spec = Spec { tier: 0, hp: 90, atk: 12, def: 10, spd: 12 };
const WEAK: Spec = Spec { tier: 0, hp: 80, atk: 10, def: 8, spd: 8 };
const STRONG: Spec = Spec { tier: 3, hp: 150, atk: 24, def: 19, spd: 19 };

/// A VRF value that lands on `s.tier` (banner 1 bands) and rolls exactly `s`.
fn exact_value(s: Spec) -> [u8; 32] {
    let roll = [0u64, 7_000, 9_000, 9_800][s.tier];
    let r = &STAT_RANGES[s.tier];
    for k in 0..100_000u64 {
        let mut v = [0u8; 32];
        v[..8].copy_from_slice(&(roll + 10_000 * k).to_le_bytes());
        v[8..16].copy_from_slice(&((s.hp - r.hp.0) as u64).to_le_bytes());
        v[16..24].copy_from_slice(&((s.atk - r.atk.0) as u64).to_le_bytes());
        v[24..32].copy_from_slice(&((s.def - r.def.0) as u64).to_le_bytes());
        if gacha::roll_stats(s.tier, &v).spd == s.spd {
            return v;
        }
    }
    panic!("no value rolls spd {}", s.spd);
}

fn mint_spec(w: &mut World, player: &Keypair, s: Spec) -> Pubkey {
    let c = w.mint_character_with(player, 1, exact_value(s));
    let ch = w.character(&c);
    assert_eq!(ch.tier as usize, s.tier);
    assert_eq!(ch.stats, Stats { hp: s.hp, atk: s.atk, def: s.def, spd: s.spd });
    c
}

fn stats(s: Spec) -> Stats {
    Stats { hp: s.hp, atk: s.atk, def: s.def, spd: s.spd }
}

/// The damage rules from the spec, restated.
fn dmg(atk: u16, def: u16, special: bool, guarded: bool) -> u16 {
    let raw = if special { (2 * atk).saturating_sub(def / 2) } else { atk.saturating_sub(def / 2) };
    let d = raw.max(1);
    if guarded {
        (d / 2).max(1)
    } else {
        d
    }
}

fn vb(first_byte: u8) -> [u8; 32] {
    let mut v = [0u8; 32];
    v[0] = first_byte;
    v
}

const W: u64 = 10 * UNIT;
const ATTACK: u8 = 0;
const SPECIAL: u8 = 1;
const GUARD: u8 = 2;

fn fee_of(wager: u64) -> u64 {
    2 * wager * BATTLE_FEE_BPS as u64 / 10_000
}

fn bps(a: u64, b: u16) -> u64 {
    (a as u128 * b as u128 / 10_000) as u64
}

fn lamports(w: &World, k: &Pubkey) -> u64 {
    w.svm.get_account(k).map(|a| a.lamports).unwrap_or(0)
}

fn snap(w: &World, keys: &[Pubkey]) -> Vec<Option<Vec<u8>>> {
    keys.iter()
        .map(|k| w.exists(k).then(|| w.svm.get_account(k).unwrap().data))
        .collect()
}

fn bal(w: &World, k: &Keypair) -> u64 {
    w.mono(&k.pubkey())
}

fn ata_of(k: &Keypair) -> Pubkey {
    ata(&k.pubkey(), &mono_mint())
}

// ---------- PvP fixture ----------

struct Pvp {
    w: World,
    a: Keypair,
    b: Keypair,
    ca: Pubkey,
    cb: Pubkey,
}

impl Pvp {
    fn new(sa: Spec, sb: Spec) -> Self {
        let mut w = World::with_banner();
        let a = w.player(0);
        let b = w.player(0);
        let ca = mint_spec(&mut w, &a, sa);
        let cb = mint_spec(&mut w, &b, sb);
        Pvp { w, a, b, ca, cb }
    }
    fn bk(&self) -> Pubkey {
        battle_pda(&self.ca)
    }
    fn ek(&self) -> Pubkey {
        escrow_pda(&self.bk())
    }
    fn battle(&self) -> Battle {
        self.w.battle(&self.bk())
    }
    fn escrow(&self) -> u64 {
        self.w.token_balance(&self.ek())
    }
    fn open(&mut self, wager: u64) {
        let a = self.a.insecure_clone();
        self.w.create_challenge(&a, &self.ca, wager, None).unwrap();
    }
    fn start(&mut self, wager: u64) {
        self.open(wager);
        let b = self.b.insecure_clone();
        self.w.accept_challenge(&b, &self.ca, &self.cb).unwrap();
    }
    fn mover(&self) -> Keypair {
        if self.battle().to_move == 0 { self.a.insecure_clone() } else { self.b.insecure_clone() }
    }
    fn waiter(&self) -> Keypair {
        if self.battle().to_move == 0 { self.b.insecure_clone() } else { self.a.insecure_clone() }
    }
    fn mv(&mut self, mv: u8) {
        let m = self.mover();
        self.w.take_turn(&m, &self.ca, mv).unwrap();
    }
    fn keys(&self) -> Vec<Pubkey> {
        vec![self.ca, self.cb, self.bk(), self.ek(), arena_vault(), ata_of(&self.a), ata_of(&self.b)]
    }
    fn play_out(&mut self) {
        for _ in 0..500 {
            if !self.w.exists(&self.bk()) {
                return;
            }
            self.mv(ATTACK);
        }
        panic!("battle did not end");
    }
}

// ---------- IX-10 create_enemy ----------

#[test]
fn battle_create_enemy_stores_enemy() {
    let mut w = World::with_banner();
    let s = Stats { hp: 70, atk: 11, def: 9, spd: 13 };
    w.create_enemy(7, s, 2_500, UNIT, 20 * UNIT).unwrap();
    let e: Enemy = w.fetch(&enemy_pda(7));
    assert_eq!((e.enemy_id, e.stats, e.reward_bps, e.min_wager, e.max_wager, e.max_tier), (7, s, 2_500, UNIT, 20 * UNIT, 3));
}

#[test]
fn battle_create_enemy_refuses_non_admin() {
    let mut w = World::with_banner();
    let rando = w.wallet();
    let res = w.create_enemy_as(&rando, 7, Stats { hp: 1, atk: 1, def: 1, spd: 1 }, 100, UNIT, 2 * UNIT);
    assert_error(res, E::NotAdmin);
    assert!(!w.exists(&enemy_pda(7)));
}

#[test]
fn battle_create_enemy_refuses_inverted_wager_range() {
    let mut w = World::with_banner();
    let res = w.create_enemy(7, Stats { hp: 1, atk: 1, def: 1, spd: 1 }, 100, 5 * UNIT, UNIT);
    assert_error(res, E::WagerOutOfRange);
    assert!(!w.exists(&enemy_pda(7)));
}

// ---------- IX-11 create_challenge ----------

#[test]
fn battle_create_challenge_locks_character_and_escrows_wager() {
    let mut f = Pvp::new(MID, MID);
    let before = bal(&f.w, &f.a);
    let c = f.w.create_challenge(&f.a.insecure_clone(), &f.ca, W, Some(f.b.pubkey()));
    c.unwrap();
    let b = f.battle();
    assert_eq!((b.mode, b.status), (Mode::Pvp, Status::Open));
    assert_eq!((b.challenger, b.challenger_char), (f.a.pubkey(), f.ca));
    assert_eq!((b.opponent, b.opponent_char, b.target), (Pubkey::default(), Pubkey::default(), Some(f.b.pubkey())));
    assert_eq!(b.wager, W);
    assert!(f.w.character(&f.ca).in_battle);
    assert!(!f.w.character(&f.cb).in_battle);
    assert_eq!(f.escrow(), W);
    assert_eq!(bal(&f.w, &f.a), before - W);
}

#[test]
fn battle_create_challenge_refuses_non_owner() {
    let mut f = Pvp::new(MID, MID);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.create_challenge(&f.b.insecure_clone(), &f.ca, W, None), E::NotOwner);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.exists(&f.bk()));
}

#[test]
fn battle_create_challenge_refuses_listed_character() {
    let mut f = Pvp::new(MID, MID);
    f.w.list(&f.a.insecure_clone(), &f.ca, 5 * UNIT).unwrap();
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.create_challenge(&f.a.insecure_clone(), &f.ca, W, None), E::CharacterListed);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.exists(&f.bk()));
}

#[test]
fn battle_create_challenge_refuses_character_already_in_battle() {
    let mut f = Pvp::new(MID, MID);
    f.open(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.create_challenge(&f.a.insecure_clone(), &f.ca, 2 * W, None), E::AlreadyInBattle);
    assert_eq!(before, snap(&f.w, &keys));
    assert_eq!(f.escrow(), W);
}

#[test]
fn battle_create_challenge_refuses_wager_above_balance() {
    let mut f = Pvp::new(MID, MID);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_eq!(bal(&f.w, &f.a), GRANT - PULL_PRICE);
    assert_error(f.w.create_challenge(&f.a.insecure_clone(), &f.ca, GRANT - PULL_PRICE + 1, None), E::NotEnoughMono);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.exists(&f.bk()));
    assert!(!f.w.character(&f.ca).in_battle);
}

#[test]
fn battle_create_challenge_refuses_zero_wager() {
    let mut f = Pvp::new(MID, MID);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.create_challenge(&f.a.insecure_clone(), &f.ca, 0, None), E::ZeroWager);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.exists(&f.bk()));
}

#[test]
fn battle_list_refuses_character_in_battle() {
    let mut f = Pvp::new(MID, MID);
    f.open(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.list(&f.a.insecure_clone(), &f.ca, 5 * UNIT), E::AlreadyInBattle);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.exists(&listing_pda(&f.ca)));
}

// ---------- IX-12 cancel_challenge ----------

#[test]
fn battle_cancel_challenge_refunds_unlocks_and_returns_rent() {
    let mut f = Pvp::new(MID, MID);
    let before = bal(&f.w, &f.a);
    f.open(W);
    let rent = lamports(&f.w, &f.bk()) + lamports(&f.w, &f.ek());
    let lam = lamports(&f.w, &f.a.pubkey());
    f.w.cancel_challenge(&f.a.insecure_clone(), &f.ca).unwrap();
    assert_eq!(bal(&f.w, &f.a), before);
    assert!(!f.w.character(&f.ca).in_battle);
    assert!(!f.w.exists(&f.bk()) && !f.w.exists(&f.ek()));
    let gain = lamports(&f.w, &f.a.pubkey()) + 10_000 - lam;
    assert!(gain >= rent && gain <= rent + 10_000, "rent back to the challenger: gain {gain} rent {rent}");
    assert_eq!(f.w.vault_mono(), 0);
}

#[test]
fn battle_cancel_challenge_refuses_non_challenger() {
    let mut f = Pvp::new(MID, MID);
    f.open(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.cancel_challenge(&f.b.insecure_clone(), &f.ca), E::NotChallenger);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_cancel_challenge_refuses_active_battle() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.cancel_challenge(&f.a.insecure_clone(), &f.ca), E::NotOpen);
    assert_eq!(before, snap(&f.w, &keys));
    assert_eq!(f.escrow(), 2 * W);
}

// ---------- IX-13 accept_challenge ----------

#[test]
fn battle_accept_challenge_activates_battle() {
    let mut f = Pvp::new(MID, MID);
    let b_before = bal(&f.w, &f.b);
    f.open(W);
    f.w.warp(7);
    f.w.accept_challenge(&f.b.insecure_clone(), &f.ca, &f.cb).unwrap();
    let b = f.battle();
    assert_eq!(b.status, Status::Active);
    assert_eq!((b.opponent, b.opponent_char), (f.b.pubkey(), f.cb));
    assert_eq!(b.hp, [MID.hp, MID.hp]);
    assert_eq!(b.to_move, 0, "equal speed: the challenger moves first");
    assert_eq!(b.deadline_slot, f.w.slot() + TIMEOUT);
    assert_eq!(b.turn, 0);
    assert_eq!(f.escrow(), 2 * W);
    assert!(f.w.character(&f.ca).in_battle && f.w.character(&f.cb).in_battle);
    assert_eq!(bal(&f.w, &f.b), b_before - W);
}

#[test]
fn battle_accept_challenge_faster_opponent_moves_first() {
    let mut f = Pvp::new(MID, FAST);
    f.start(W);
    assert_eq!(f.battle().to_move, 1);
}

#[test]
fn battle_accept_challenge_refuses_non_open_battle() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    let c = f.w.player(0);
    let cc = mint_spec(&mut f.w, &c, MID);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.accept_challenge(&c, &f.ca, &cc), E::NotOpen);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.character(&cc).in_battle);
}

#[test]
fn battle_accept_challenge_refuses_wallet_other_than_target() {
    let mut f = Pvp::new(MID, MID);
    let c = f.w.player(0);
    let cc = mint_spec(&mut f.w, &c, MID);
    f.w.create_challenge(&f.a.insecure_clone(), &f.ca, W, Some(c.pubkey())).unwrap();
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.accept_challenge(&f.b.insecure_clone(), &f.ca, &f.cb), E::NotTarget);
    assert_eq!(before, snap(&f.w, &keys));
    f.w.accept_challenge(&c, &f.ca, &cc).unwrap();
    assert_eq!(f.battle().opponent, c.pubkey());
}

#[test]
fn battle_accept_challenge_refuses_own_challenge() {
    let mut f = Pvp::new(MID, MID);
    let a2 = f.w.mint_character_with(&f.a.insecure_clone(), 1, exact_value(MID));
    f.open(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.accept_challenge(&f.a.insecure_clone(), &f.ca, &a2), E::OwnChallenge);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.character(&a2).in_battle);
}

#[test]
fn battle_accept_challenge_refuses_listed_character() {
    let mut f = Pvp::new(MID, MID);
    f.w.list(&f.b.insecure_clone(), &f.cb, 5 * UNIT).unwrap();
    f.open(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.accept_challenge(&f.b.insecure_clone(), &f.ca, &f.cb), E::CharacterListed);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_accept_challenge_refuses_character_already_in_battle() {
    let mut f = Pvp::new(MID, MID);
    f.w.create_challenge(&f.b.insecure_clone(), &f.cb, W, None).unwrap();
    f.open(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.accept_challenge(&f.b.insecure_clone(), &f.ca, &f.cb), E::AlreadyInBattle);
    assert_eq!(before, snap(&f.w, &keys));
    assert_eq!(f.battle().status, Status::Open);
}

#[test]
fn battle_accept_challenge_refuses_insufficient_mono() {
    let mut f = Pvp::new(MID, MID);
    let b = f.b.insecure_clone();
    let cb2 = mint_spec(&mut f.w, &b, MID);
    f.w.create_challenge(&b, &cb2, 40 * UNIT, None).unwrap();
    assert_eq!(bal(&f.w, &b), 40 * UNIT);
    f.w.create_challenge(&f.a.insecure_clone(), &f.ca, 60 * UNIT, None).unwrap();
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.accept_challenge(&b, &f.ca, &f.cb), E::NotEnoughMono);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.character(&f.cb).in_battle);
}

// ---------- IX-14 take_turn ----------

#[test]
fn battle_take_turn_attack_damages_opponent_and_passes_turn() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    f.w.warp(20);
    f.mv(ATTACK);
    let b = f.battle();
    assert_eq!(b.hp, [MID.hp, MID.hp - dmg(MID.atk, MID.def, false, false)]);
    assert_eq!((b.to_move, b.turn), (1, 1));
    assert_eq!(b.deadline_slot, f.w.slot() + TIMEOUT);
    assert_eq!(b.status, Status::Active);
    assert_eq!(f.w.character(&f.cb).stats, stats(MID), "character stats never change");
}

#[test]
fn battle_take_turn_special_and_guard_follow_the_damage_rules() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    f.mv(SPECIAL);
    let b = f.battle();
    assert!(b.special_used[0] && !b.special_used[1]);
    let after_special = MID.hp - dmg(MID.atk, MID.def, true, false);
    assert_eq!(b.hp[1], after_special);
    f.mv(GUARD);
    assert!(f.battle().guarding[1]);
    assert_eq!(f.battle().hp, [MID.hp, after_special]);
    f.mv(ATTACK);
    let b = f.battle();
    assert_eq!(b.hp[1], after_special - dmg(MID.atk, MID.def, false, true));
    assert!(!b.guarding[1], "guard is spent by the hit it halves");
}

#[test]
fn battle_take_turn_refuses_wrong_player() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let waiter = f.waiter();
    assert_error(f.w.take_turn(&waiter, &f.ca, ATTACK), E::NotYourTurn);
    let outsider = f.w.wallet();
    assert_error(f.w.take_turn(&outsider, &f.ca, ATTACK), E::NotYourTurn);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_take_turn_refuses_after_deadline() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    f.w.warp(TIMEOUT + 1);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let m = f.mover();
    assert_error(f.w.take_turn(&m, &f.ca, ATTACK), E::TurnExpired);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_take_turn_accepts_move_in_the_deadline_slot() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    f.w.warp(TIMEOUT);
    assert_eq!(f.w.slot(), f.battle().deadline_slot);
    f.mv(ATTACK);
    assert_eq!(f.battle().turn, 1);
}

#[test]
fn battle_take_turn_refuses_second_special() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    f.mv(SPECIAL);
    f.mv(GUARD);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let m = f.mover();
    assert_error(f.w.take_turn(&m, &f.ca, SPECIAL), E::SpecialUsed);
    assert_eq!(before, snap(&f.w, &keys));
    f.mv(ATTACK);
}

#[test]
fn battle_take_turn_refuses_unknown_move() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let m = f.mover();
    assert_error(f.w.take_turn(&m, &f.ca, 3), E::BadMove);
    assert_error(f.w.take_turn(&m, &f.ca, 255), E::BadMove);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_take_turn_refuses_battle_that_is_not_an_active_pvp() {
    let mut f = Pvp::new(MID, MID);
    f.open(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let a = f.a.insecure_clone();
    let battle_key = f.bk();
    let b = f.battle();
    let accounts = accounts::TakeTurn {
        player: a.pubkey(),
        config: config_pda(),
        battle: battle_key,
        escrow: f.ek(),
        arena_vault: arena_vault(),
        challenger_char: b.challenger_char,
        opponent_char: None,
        challenger_mono: ata_of(&a),
        opponent_mono: None,
        challenger: a.pubkey(),
        token_program: token::ID,
    };
    assert_error(f.w.send(&a, accounts, instruction::TakeTurn { mv: ATTACK }), E::NotActive);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_take_turn_challenger_ko_pays_winner_and_fee_to_vault() {
    let mut f = Pvp::new(STRONG, WEAK);
    f.start(W);
    let (a_before, b_before) = (bal(&f.w, &f.a), bal(&f.w, &f.b));
    let supply = f.w.mono_supply();
    f.play_out();
    assert_eq!(bal(&f.w, &f.a), a_before + 2 * W - fee_of(W));
    assert_eq!(bal(&f.w, &f.b), b_before);
    assert_eq!(f.w.vault_mono(), fee_of(W));
    assert_eq!(f.w.mono_supply(), supply, "a battle never mints or burns");
    assert!(!f.w.character(&f.ca).in_battle && !f.w.character(&f.cb).in_battle);
}

#[test]
fn battle_take_turn_opponent_ko_pays_winner_and_fee_to_vault() {
    let mut f = Pvp::new(WEAK, STRONG);
    f.start(W);
    assert_eq!(f.battle().to_move, 1);
    let (a_before, b_before) = (bal(&f.w, &f.a), bal(&f.w, &f.b));
    f.play_out();
    assert_eq!(bal(&f.w, &f.b), b_before + 2 * W - fee_of(W));
    assert_eq!(bal(&f.w, &f.a), a_before);
    assert_eq!(f.w.vault_mono(), fee_of(W));
    assert!(!f.w.character(&f.ca).in_battle && !f.w.character(&f.cb).in_battle);
}

#[test]
fn battle_take_turn_ko_closes_battle_and_escrow_and_returns_rent_to_challenger() {
    let mut f = Pvp::new(WEAK, STRONG);
    f.start(W);
    for _ in 0..500 {
        let rent = lamports(&f.w, &f.bk()) + lamports(&f.w, &f.ek());
        let lam = lamports(&f.w, &f.a.pubkey());
        let mover = f.mover();
        f.w.take_turn(&mover, &f.ca, ATTACK).unwrap();
        if !f.w.exists(&f.bk()) {
            assert_eq!(mover.pubkey(), f.b.pubkey(), "the winner makes the final move and pays the fee");
            assert!(!f.w.exists(&f.ek()));
            assert_eq!(lamports(&f.w, &f.a.pubkey()), lam + rent);
            return;
        }
    }
    panic!("battle did not end");
}

// ---------- IX-15 start_pve ----------

const PUSHOVER: Stats = Stats { hp: 1, atk: 1, def: 0, spd: 1 };
const KILLER: Stats = Stats { hp: 60_000, atk: 1_000, def: 0, spd: 1 };
const TANK: Stats = Stats { hp: 200, atk: 20, def: 10, spd: 1 };

struct Pve {
    w: World,
    p: Keypair,
    ch: Pubkey,
    other: Keypair,
}

impl Pve {
    fn new(spec: Spec, enemy: Stats, reward_bps: u16, min: u64, max: u64) -> Self {
        let mut w = World::with_banner();
        let p = w.player(0);
        let ch = mint_spec(&mut w, &p, spec);
        w.create_enemy(1, enemy, reward_bps, min, max).unwrap();
        let other = w.wallet();
        Pve { w, p, ch, other }
    }
    fn tank() -> Self {
        Pve::new(MID, TANK, 5_000, UNIT, 100 * UNIT)
    }
    fn bk(&self) -> Pubkey {
        battle_pda(&self.ch)
    }
    fn ek(&self) -> Pubkey {
        escrow_pda(&self.bk())
    }
    fn battle(&self) -> Battle {
        self.w.battle(&self.bk())
    }
    fn start(&mut self, wager: u64) {
        let p = self.p.insecure_clone();
        self.w.start_pve(&p, &self.ch, 1, wager).unwrap();
    }
    fn commit(&mut self, mv: u8) -> Pubkey {
        let rnd = self.w.new_randomness();
        let p = self.p.insecure_clone();
        self.w.commit_pve_turn(&p, &self.ch, mv, &rnd).unwrap();
        rnd
    }
    fn resolve_with(&mut self, rnd: &Pubkey, value: [u8; 32]) -> TransactionResult {
        self.w.reveal_randomness(rnd, value);
        let r = self.other.insecure_clone();
        self.w.resolve_pve_turn(&r, &self.ch, rnd)
    }
    fn round(&mut self, mv: u8, value: [u8; 32]) {
        let rnd = self.commit(mv);
        self.resolve_with(&rnd, value).unwrap();
    }
    fn keys(&self) -> Vec<Pubkey> {
        vec![self.ch, self.bk(), self.ek(), arena_vault(), ata_of(&self.p)]
    }
}

/// A PvE loss that adds `amount` MONO to the arena vault.
fn fund_vault(w: &mut World, amount: u64) {
    if !w.exists(&enemy_pda(99)) {
        w.create_enemy(99, KILLER, 0, 1, 1_000 * UNIT).unwrap();
    }
    let p = w.player(0);
    let c = mint_spec(w, &p, WEAK);
    let before = w.vault_mono();
    w.start_pve(&p, &c, 99, amount).unwrap();
    w.pve_round(&p, &c, ATTACK, vb(0)).unwrap();
    assert_eq!(w.vault_mono(), before + amount);
}

#[test]
fn battle_create_enemy_refuses_tier_cap_past_legendary() {
    let mut w = World::with_banner();
    let admin = w.admin.insecure_clone();
    let res = w.create_enemy_full(&admin, 7, Stats { hp: 1, atk: 1, def: 1, spd: 1 }, 100, UNIT, 2 * UNIT, 4);
    assert_error(res, E::BadTier);
    assert!(!w.exists(&enemy_pda(7)));
}

#[test]
fn battle_start_pve_refuses_character_above_enemy_tier_cap() {
    let mut w = World::with_banner();
    let admin = w.admin.insecure_clone();
    w.create_enemy_full(&admin, 7, stats(MID), 5_000, UNIT, 20 * UNIT, 0).unwrap();
    let p = w.player(0);
    let legendary = mint_spec(&mut w, &p, STRONG);
    let common = mint_spec(&mut w, &p, MID);
    let before = bal(&w, &p);
    assert_error(w.start_pve(&p, &legendary, 7, W), E::TierTooHigh);
    assert!(!w.character(&legendary).in_battle, "refused character stays unlocked");
    assert_eq!(bal(&w, &p), before, "no wager escrowed");
    w.start_pve(&p, &common, 7, W).unwrap();
    assert!(w.character(&common).in_battle, "a character at the cap may fight");
}

#[test]
fn battle_start_pve_locks_character_and_escrows_wager() {
    let mut f = Pve::tank();
    let before = bal(&f.w, &f.p);
    f.start(W);
    let b = f.battle();
    assert_eq!((b.mode, b.status), (Mode::Pve, Status::Active));
    assert_eq!((b.challenger, b.challenger_char, b.enemy), (f.p.pubkey(), f.ch, enemy_pda(1)));
    assert_eq!((b.opponent, b.opponent_char), (Pubkey::default(), Pubkey::default()));
    assert_eq!((b.wager, b.hp, b.turn, b.to_move), (W, [MID.hp, TANK.hp], 0, 0));
    assert_eq!(b.deadline_slot, f.w.slot() + TIMEOUT);
    assert!(f.w.character(&f.ch).in_battle);
    assert_eq!(f.w.token_balance(&f.ek()), W);
    assert_eq!(bal(&f.w, &f.p), before - W);
}

#[test]
fn battle_start_pve_faster_enemy_acts_first() {
    let mut f = Pve::new(MID, Stats { spd: 50, ..TANK }, 5_000, UNIT, 100 * UNIT);
    f.start(W);
    assert_eq!(f.battle().to_move, 1);
}

#[test]
fn battle_start_pve_refuses_non_owner() {
    let mut f = Pve::tank();
    let o = f.w.player(0);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.start_pve(&o, &f.ch, 1, W), E::NotOwner);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.exists(&f.bk()));
}

#[test]
fn battle_start_pve_refuses_listed_character() {
    let mut f = Pve::tank();
    f.w.list(&f.p.insecure_clone(), &f.ch, 5 * UNIT).unwrap();
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.start_pve(&f.p.insecure_clone(), &f.ch, 1, W), E::CharacterListed);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_start_pve_refuses_character_already_in_battle() {
    let mut f = Pve::tank();
    f.start(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.start_pve(&f.p.insecure_clone(), &f.ch, 1, W), E::AlreadyInBattle);
    assert_eq!(before, snap(&f.w, &keys));
    assert_eq!(f.w.token_balance(&f.ek()), W);
}

#[test]
fn battle_start_pve_refuses_wager_outside_enemy_range() {
    let mut f = Pve::new(MID, TANK, 5_000, 5 * UNIT, 20 * UNIT);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let p = f.p.insecure_clone();
    assert_error(f.w.start_pve(&p, &f.ch, 1, 5 * UNIT - 1), E::WagerOutOfRange);
    assert_error(f.w.start_pve(&p, &f.ch, 1, 20 * UNIT + 1), E::WagerOutOfRange);
    assert_error(f.w.start_pve(&p, &f.ch, 1, 0), E::WagerOutOfRange);
    assert_eq!(before, snap(&f.w, &keys));
    f.w.start_pve(&p, &f.ch, 1, 5 * UNIT).unwrap();
}

#[test]
fn battle_start_pve_refuses_wager_above_balance() {
    let mut f = Pve::new(MID, TANK, 5_000, UNIT, 500 * UNIT);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let p = f.p.insecure_clone();
    assert_error(f.w.start_pve(&p, &f.ch, 1, GRANT - PULL_PRICE + 1), E::NotEnoughMono);
    assert_eq!(before, snap(&f.w, &keys));
    assert!(!f.w.character(&f.ch).in_battle);
}

// ---------- IX-16 commit_pve_turn ----------

#[test]
fn battle_commit_pve_turn_stores_move_and_randomness() {
    let mut f = Pve::tank();
    f.start(W);
    f.w.warp(20);
    let rnd = f.commit(SPECIAL);
    let b = f.battle();
    assert_eq!(b.status, Status::AwaitingRandomness);
    assert_eq!((b.pending_move, b.pending_randomness), (SPECIAL, rnd));
    assert_eq!(b.deadline_slot, f.w.slot() + TIMEOUT);
    assert_eq!((b.turn, b.hp), (0, [MID.hp, TANK.hp]));
    assert!(!b.special_used[0], "the special is spent when the round resolves");
}

#[test]
fn battle_commit_pve_turn_refuses_other_wallet() {
    let mut f = Pve::tank();
    f.start(W);
    let rnd = f.w.new_randomness();
    let o = f.w.player(0);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.commit_pve_turn(&o, &f.ch, ATTACK, &rnd), E::NotYourTurn);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_commit_pve_turn_refuses_second_commit_while_awaiting() {
    let mut f = Pve::tank();
    f.start(W);
    f.commit(ATTACK);
    let rnd2 = f.w.new_randomness();
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.commit_pve_turn(&f.p.insecure_clone(), &f.ch, ATTACK, &rnd2), E::NotYourTurn);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_commit_pve_turn_refuses_after_deadline() {
    let mut f = Pve::tank();
    f.start(W);
    f.w.warp(TIMEOUT + 1);
    let rnd = f.w.new_randomness();
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.commit_pve_turn(&f.p.insecure_clone(), &f.ch, ATTACK, &rnd), E::TurnExpired);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_commit_pve_turn_refuses_stale_randomness() {
    let mut f = Pve::tank();
    f.start(W);
    let seeded_earlier = f.w.new_randomness();
    f.w.warp(1);
    let revealed = f.w.new_randomness();
    f.w.reveal_randomness(&revealed, vb(0));
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let p = f.p.insecure_clone();
    assert_error(f.w.commit_pve_turn(&p, &f.ch, ATTACK, &seeded_earlier), E::RandomnessAlreadyRevealed);
    assert_error(f.w.commit_pve_turn(&p, &f.ch, ATTACK, &revealed), E::RandomnessAlreadyRevealed);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_commit_pve_turn_refuses_second_special() {
    let mut f = Pve::tank();
    f.start(W);
    f.round(SPECIAL, vb(6));
    assert!(f.battle().special_used[0]);
    let rnd = f.w.new_randomness();
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.commit_pve_turn(&f.p.insecure_clone(), &f.ch, SPECIAL, &rnd), E::SpecialUsed);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_commit_pve_turn_refuses_unknown_move() {
    let mut f = Pve::tank();
    f.start(W);
    let rnd = f.w.new_randomness();
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    assert_error(f.w.commit_pve_turn(&f.p.insecure_clone(), &f.ch, 3, &rnd), E::BadMove);
    assert_eq!(before, snap(&f.w, &keys));
}

// ---------- IX-17 resolve_pve_turn ----------

#[test]
fn battle_resolve_pve_turn_applies_player_then_enemy_attack() {
    let mut f = Pve::tank();
    f.start(W);
    f.w.warp(5);
    let rnd = f.commit(ATTACK);
    f.resolve_with(&rnd, vb(0)).unwrap();
    let b = f.battle();
    assert_eq!(b.hp, [MID.hp - dmg(TANK.atk, MID.def, false, false), TANK.hp - dmg(MID.atk, TANK.def, false, false)]);
    assert_eq!((b.status, b.turn, b.pending_randomness), (Status::Active, 1, Pubkey::default()));
    assert_eq!(b.deadline_slot, f.w.slot() + TIMEOUT);
}

#[test]
fn battle_resolve_pve_turn_faster_enemy_acts_before_the_player() {
    let mut f = Pve::new(MID, Stats { spd: 50, ..TANK }, 5_000, UNIT, 100 * UNIT);
    f.start(W);
    f.round(GUARD, vb(0));
    let hit = dmg(TANK.atk, MID.def, false, false);
    let b = f.battle();
    assert_eq!(b.hp[0], MID.hp - hit, "the enemy struck before the player's guard went up");
    assert!(b.guarding[0]);
    f.round(ATTACK, vb(0));
    let b = f.battle();
    assert_eq!(b.hp[0], MID.hp - hit - dmg(TANK.atk, MID.def, false, true));
    assert!(!b.guarding[0]);
    assert_eq!(b.hp[1], TANK.hp - dmg(MID.atk, TANK.def, false, false));
}

#[test]
fn battle_resolve_pve_turn_enemy_guard_halves_the_next_player_hit() {
    let mut f = Pve::tank();
    f.start(W);
    f.round(ATTACK, vb(6));
    let b = f.battle();
    assert!(b.guarding[1]);
    assert_eq!(b.hp[0], MID.hp, "a guarding enemy deals no damage");
    let first = TANK.hp - dmg(MID.atk, TANK.def, false, false);
    assert_eq!(b.hp[1], first);
    f.round(ATTACK, vb(7));
    assert_eq!(f.battle().hp[1], first - dmg(MID.atk, TANK.def, false, false) / 2);
}

#[test]
fn battle_resolve_pve_turn_enemy_special_once_then_attacks() {
    let mut f = Pve::tank();
    f.start(W);
    f.round(GUARD, vb(8));
    let b = f.battle();
    assert!(b.special_used[1]);
    let special = dmg(TANK.atk, MID.def, true, true);
    assert_eq!(b.hp[0], MID.hp - special, "player is acting second, so the guard is already up");
    f.round(GUARD, vb(9));
    let b = f.battle();
    assert_eq!(b.hp[0], MID.hp - special - dmg(TANK.atk, MID.def, false, true).min(dmg(TANK.atk, MID.def, false, false)));
}

#[test]
fn battle_resolve_pve_turn_player_special_hits_hard_once() {
    let mut f = Pve::tank();
    f.start(W);
    f.round(SPECIAL, vb(6));
    let b = f.battle();
    assert!(b.special_used[0]);
    assert_eq!(b.hp[1], TANK.hp - dmg(MID.atk, TANK.def, true, false));
}

#[test]
fn battle_resolve_pve_turn_anyone_can_resolve() {
    let mut f = Pve::tank();
    f.start(W);
    let rnd = f.commit(ATTACK);
    f.w.reveal_randomness(&rnd, vb(0));
    let stranger = f.w.wallet();
    f.w.resolve_pve_turn(&stranger, &f.ch, &rnd).unwrap();
    assert_eq!(f.battle().status, Status::Active);
}

#[test]
fn battle_resolve_pve_turn_refuses_unrevealed_randomness() {
    let mut f = Pve::tank();
    f.start(W);
    let rnd = f.commit(ATTACK);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let r = f.other.insecure_clone();
    assert_error(f.w.resolve_pve_turn(&r, &f.ch, &rnd), E::RandomnessNotReady);
    assert_eq!(before, snap(&f.w, &keys));
    f.resolve_with(&rnd, vb(0)).unwrap();
}

#[test]
fn battle_resolve_pve_turn_refuses_randomness_revealed_in_an_earlier_slot() {
    let mut f = Pve::tank();
    f.start(W);
    let rnd = f.commit(ATTACK);
    f.w.reveal_randomness(&rnd, vb(0));
    f.w.warp(1);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let r = f.other.insecure_clone();
    assert_error(f.w.resolve_pve_turn(&r, &f.ch, &rnd), E::RandomnessNotReady);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_resolve_pve_turn_refuses_wrong_randomness() {
    let mut f = Pve::tank();
    f.start(W);
    f.commit(ATTACK);
    let other_rnd = f.w.new_randomness();
    f.w.reveal_randomness(&other_rnd, vb(0));
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let r = f.other.insecure_clone();
    assert_error(f.w.resolve_pve_turn(&r, &f.ch, &other_rnd), E::WrongRandomness);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_resolve_pve_turn_refuses_when_not_awaiting() {
    let mut f = Pve::tank();
    f.start(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let r = f.other.insecure_clone();
    assert_error(f.w.resolve_pve_turn(&r, &f.ch, &Pubkey::default()), E::NotAwaitingRandomness);
    assert_eq!(before, snap(&f.w, &keys));
}

#[test]
fn battle_resolve_pve_turn_win_with_empty_vault_returns_only_the_wager() {
    let mut f = Pve::new(MID, PUSHOVER, 5_000, UNIT, 100 * UNIT);
    let before = bal(&f.w, &f.p);
    f.start(W);
    f.round(ATTACK, vb(0));
    assert_eq!(bal(&f.w, &f.p), before, "reward is capped by the empty vault");
    assert_eq!(f.w.vault_mono(), 0);
    assert!(!f.w.character(&f.ch).in_battle);
    assert!(!f.w.exists(&f.bk()) && !f.w.exists(&f.ek()));
}

#[test]
fn battle_resolve_pve_turn_win_pays_reward_from_funded_vault() {
    let mut f = Pve::new(MID, PUSHOVER, 5_000, UNIT, 100 * UNIT);
    fund_vault(&mut f.w, 20 * UNIT);
    let before = bal(&f.w, &f.p);
    let supply = f.w.mono_supply();
    f.start(W);
    f.round(ATTACK, vb(0));
    let reward = bps(W, 5_000);
    assert_eq!(bal(&f.w, &f.p), before + reward);
    assert_eq!(f.w.vault_mono(), 20 * UNIT - reward);
    assert_eq!(f.w.mono_supply(), supply, "rewards come from the vault, never minted");
}

#[test]
fn battle_resolve_pve_turn_win_reward_is_capped_by_vault_balance() {
    let mut f = Pve::new(MID, PUSHOVER, 5_000, UNIT, 100 * UNIT);
    fund_vault(&mut f.w, 3 * UNIT);
    let before = bal(&f.w, &f.p);
    f.start(W);
    assert!(bps(W, 5_000) > 3 * UNIT);
    f.round(ATTACK, vb(0));
    assert_eq!(bal(&f.w, &f.p), before + 3 * UNIT);
    assert_eq!(f.w.vault_mono(), 0);
}

#[test]
fn battle_resolve_pve_turn_win_by_the_faster_enemys_target_still_settles() {
    let mut f = Pve::new(MID, Stats { spd: 50, ..PUSHOVER }, 10_000, UNIT, 100 * UNIT);
    fund_vault(&mut f.w, 50 * UNIT);
    let before = bal(&f.w, &f.p);
    f.start(W);
    f.round(ATTACK, vb(6));
    assert_eq!(bal(&f.w, &f.p), before + W);
    assert_eq!(f.w.vault_mono(), 40 * UNIT);
}

#[test]
fn battle_resolve_pve_turn_loss_sends_wager_to_vault() {
    let mut f = Pve::new(WEAK, KILLER, 5_000, UNIT, 100 * UNIT);
    let before = bal(&f.w, &f.p);
    f.start(W);
    f.round(ATTACK, vb(0));
    assert_eq!(bal(&f.w, &f.p), before - W);
    assert_eq!(f.w.vault_mono(), W);
    assert!(!f.w.character(&f.ch).in_battle);
}

#[test]
fn battle_resolve_pve_turn_settlement_closes_accounts_and_returns_rent_to_player() {
    let mut f = Pve::new(WEAK, KILLER, 5_000, UNIT, 100 * UNIT);
    f.start(W);
    let rnd = f.commit(ATTACK);
    let rent = lamports(&f.w, &f.bk()) + lamports(&f.w, &f.ek());
    let lam = lamports(&f.w, &f.p.pubkey());
    f.resolve_with(&rnd, vb(0)).unwrap();
    assert!(!f.w.exists(&f.bk()) && !f.w.exists(&f.ek()));
    assert_eq!(lamports(&f.w, &f.p.pubkey()), lam + rent, "a third party resolved, so the player pays no fee");
}

// ---------- IX-18 claim_timeout ----------

#[test]
fn battle_claim_timeout_pvp_challenger_to_move_loses() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    assert_eq!(f.battle().to_move, 0);
    let (a_before, b_before) = (bal(&f.w, &f.a), bal(&f.w, &f.b));
    f.w.warp(TIMEOUT + 1);
    let stranger = f.w.wallet();
    f.w.claim_timeout(&stranger, &f.ca).unwrap();
    assert_eq!(bal(&f.w, &f.b), b_before + 2 * W - fee_of(W));
    assert_eq!(bal(&f.w, &f.a), a_before);
    assert_eq!(f.w.vault_mono(), fee_of(W));
    assert!(!f.w.character(&f.ca).in_battle && !f.w.character(&f.cb).in_battle);
}

#[test]
fn battle_claim_timeout_pvp_opponent_to_move_loses() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    f.mv(ATTACK);
    assert_eq!(f.battle().to_move, 1);
    let (a_before, b_before) = (bal(&f.w, &f.a), bal(&f.w, &f.b));
    f.w.warp(TIMEOUT + 1);
    let stranger = f.w.wallet();
    f.w.claim_timeout(&stranger, &f.ca).unwrap();
    assert_eq!(bal(&f.w, &f.a), a_before + 2 * W - fee_of(W));
    assert_eq!(bal(&f.w, &f.b), b_before);
    assert_eq!(f.w.vault_mono(), fee_of(W));
}

#[test]
fn battle_claim_timeout_closes_accounts_and_returns_rent_to_challenger() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    let rent = lamports(&f.w, &f.bk()) + lamports(&f.w, &f.ek());
    let lam = lamports(&f.w, &f.a.pubkey());
    f.w.warp(TIMEOUT + 1);
    let stranger = f.w.wallet();
    f.w.claim_timeout(&stranger, &f.ca).unwrap();
    assert!(!f.w.exists(&f.bk()) && !f.w.exists(&f.ek()));
    assert_eq!(lamports(&f.w, &f.a.pubkey()), lam + rent);
}

#[test]
fn battle_claim_timeout_pve_active_player_loses_wager_to_vault() {
    let mut f = Pve::tank();
    let before = bal(&f.w, &f.p);
    f.start(W);
    f.w.warp(TIMEOUT + 1);
    let stranger = f.w.wallet();
    f.w.claim_timeout(&stranger, &f.ch).unwrap();
    assert_eq!(bal(&f.w, &f.p), before - W);
    assert_eq!(f.w.vault_mono(), W);
    assert!(!f.w.character(&f.ch).in_battle);
    assert!(!f.w.exists(&f.bk()) && !f.w.exists(&f.ek()));
}

#[test]
fn battle_claim_timeout_pve_awaiting_randomness_player_loses_wager_to_vault() {
    let mut f = Pve::tank();
    let before = bal(&f.w, &f.p);
    f.start(W);
    f.commit(ATTACK);
    assert_eq!(f.battle().status, Status::AwaitingRandomness);
    f.w.warp(TIMEOUT + 1);
    let stranger = f.w.wallet();
    f.w.claim_timeout(&stranger, &f.ch).unwrap();
    assert_eq!(bal(&f.w, &f.p), before - W);
    assert_eq!(f.w.vault_mono(), W);
    assert!(!f.w.exists(&f.bk()) && !f.w.exists(&f.ek()));
}

#[test]
fn battle_claim_timeout_refuses_before_deadline() {
    let mut f = Pvp::new(MID, MID);
    f.start(W);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let stranger = f.w.wallet();
    assert_error(f.w.claim_timeout(&stranger, &f.ca), E::NotExpired);
    f.w.warp(TIMEOUT);
    assert_eq!(f.w.slot(), f.battle().deadline_slot);
    assert_error(f.w.claim_timeout(&stranger, &f.ca), E::NotExpired);
    assert_eq!(before, snap(&f.w, &keys));
    f.w.warp(1);
    f.w.claim_timeout(&stranger, &f.ca).unwrap();
}

#[test]
fn battle_claim_timeout_refuses_open_challenge() {
    let mut f = Pvp::new(MID, MID);
    f.open(W);
    f.w.warp(TIMEOUT * 4);
    let keys = f.keys();
    let before = snap(&f.w, &keys);
    let stranger = f.w.wallet();
    let b = f.battle();
    let accounts = accounts::ClaimTimeout {
        claimer: stranger.pubkey(),
        config: config_pda(),
        battle: f.bk(),
        escrow: f.ek(),
        arena_vault: arena_vault(),
        challenger_char: b.challenger_char,
        challenger_mono: ata_of(&f.a),
        opponent_char: None,
        opponent_mono: None,
        challenger: b.challenger,
        token_program: token::ID,
    };
    assert_error(f.w.send(&stranger, accounts, instruction::ClaimTimeout {}), E::NotActive);
    assert_eq!(before, snap(&f.w, &keys));
}

// ---------- stats rolled at reveal ----------

#[test]
fn battle_reveal_stats_stay_in_the_awarded_tier_range() {
    let mut w = World::with_banner();
    let mut rng = Rng(11);
    for (tier, roll) in [0u64, 7_000, 9_000, 9_800].into_iter().enumerate() {
        for _ in 0..3 {
            let mut v = rng.value();
            v[..8].copy_from_slice(&(roll + 10_000 * rng.below(1_000)).to_le_bytes());
            let p = w.player(0);
            let c = { let k = w.mint_character_with(&p, 1, v); w.character(&k) };
            assert_eq!(c.tier as usize, tier);
            assert!(STAT_RANGES[tier].contains(&c.stats), "tier {tier} stats {:?}", c.stats);
            assert!(!c.in_battle && !c.listed);
        }
    }
}

#[test]
fn battle_reveal_stats_are_exactly_the_value_slices() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let c = mint_spec(&mut w, &p, STRONG);
    assert_eq!(w.character(&c).stats, stats(STRONG));
}

#[test]
fn battle_reveal_fallback_tier_rolls_stats_in_the_awarded_tier() {
    let mut w = World::with_banner();
    w.create_banner(2, PULL_PRICE, [(7_000, 5), (2_000, 5), (800, 5), (200, 1)]).unwrap();
    let mut legendary_roll = [0u8; 32];
    legendary_roll[..8].copy_from_slice(&9_999u64.to_le_bytes());
    let p1 = w.player(0);
    let first = { let k = w.mint_character_with(&p1, 2, legendary_roll); w.character(&k) };
    assert_eq!(first.tier, 3);
    assert!(STAT_RANGES[3].contains(&first.stats));
    let p2 = w.player(0);
    let second = { let k = w.mint_character_with(&p2, 2, legendary_roll); w.character(&k) };
    assert_eq!(second.tier, 2, "Legendary is sold out, so the nearest lower tier is awarded");
    assert!(STAT_RANGES[2].contains(&second.stats), "{:?}", second.stats);
    assert!(!STAT_RANGES[3].contains(&second.stats), "{:?}", second.stats);

    w.create_banner(3, PULL_PRICE, [(7_000, 0), (2_000, 3), (800, 3), (200, 3)]).unwrap();
    let p3 = w.player(0);
    let up = { let k = w.mint_character_with(&p3, 3, vb(0)); w.character(&k) };
    assert_eq!(up.tier, 1, "no lower tier has stock, so the nearest higher tier is awarded");
    assert!(STAT_RANGES[1].contains(&up.stats), "{:?}", up.stats);
}

// ---------- deterministic PRNG ----------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    fn value(&mut self) -> [u8; 32] {
        let mut v = [0u8; 32];
        for c in v.chunks_mut(8) {
            c.copy_from_slice(&self.next().to_le_bytes());
        }
        v
    }
}

// ---------- invariant fuzz ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Other,
    Move,
    Resolve,
    Claim,
    Cancel,
}

#[derive(Default, Debug)]
struct Report {
    actions: u32,
    refused: u32,
    errors: BTreeMap<String, u32>,
    pvp_settled: u32,
    pve_won: u32,
    pve_lost: u32,
    pve_rewarded: u32,
    pve_reward_capped: u32,
    cancelled: u32,
    timeouts: u32,
    battles_started: u32,
    max_live: usize,
    listing_blocked: u32,
}

struct Snap {
    data: Vec<Option<Vec<u8>>>,
    mono: Vec<u64>,
    vault: u64,
    battles: Vec<Option<Battle>>,
}

struct Fuzz {
    w: World,
    rng: Rng,
    players: Vec<Keypair>,
    chars: Vec<Pubkey>,
    owner: Vec<usize>,
    expected_supply: u64,
    report: Report,
}

const ENEMY_WEAK: u64 = 1;
const ENEMY_STRONG: u64 = 2;

impl Fuzz {
    fn new(seed: u64) -> Self {
        let mut w = World::with_banner();
        let mut rng = Rng(seed);
        let players: Vec<Keypair> = (0..5).map(|_| w.player(500 * UNIT)).collect();
        let mut expected_supply = 5 * GRANT;
        let mut chars = vec![];
        let mut owner = vec![];
        for (i, p) in players.iter().enumerate() {
            for _ in 0..2 {
                chars.push(w.mint_character_with(p, 1, rng.value()));
                owner.push(i);
                expected_supply -= PULL_PRICE;
            }
        }
        w.create_enemy(ENEMY_WEAK, Stats { hp: 20, atk: 8, def: 4, spd: 1 }, 5_000, UNIT, 30 * UNIT).unwrap();
        w.create_enemy(ENEMY_STRONG, Stats { hp: 300, atk: 45, def: 12, spd: 40 }, 30_000, 5 * UNIT, 40 * UNIT)
            .unwrap();
        let mut f = Fuzz { w, rng, players, chars, owner, expected_supply, report: Report::default() };
        f.check(&f.snapshot(), Kind::Other);
        f
    }

    fn pk(&self, i: usize) -> Pubkey {
        self.players[i].pubkey()
    }
    fn kp(&self, i: usize) -> Keypair {
        self.players[i].insecure_clone()
    }
    fn idx_of(&self, wallet: &Pubkey) -> usize {
        self.players.iter().position(|p| p.pubkey() == *wallet).expect("known wallet")
    }
    fn mono_of(&self, i: usize) -> u64 {
        self.w.mono(&self.pk(i))
    }
    fn rand_player(&mut self) -> usize {
        self.rng.below(self.players.len() as u64) as usize
    }
    fn rand_char(&mut self) -> usize {
        self.rng.below(self.chars.len() as u64) as usize
    }
    fn bk(&self, ci: usize) -> Pubkey {
        battle_pda(&self.chars[ci])
    }
    fn battle_at(&self, ci: usize) -> Option<Battle> {
        self.w.exists(&self.bk(ci)).then(|| self.w.battle(&self.bk(ci)))
    }
    fn live(&self, f: impl Fn(&Battle) -> bool) -> Vec<(usize, Battle)> {
        (0..self.chars.len())
            .filter_map(|ci| self.battle_at(ci).map(|b| (ci, b)))
            .filter(|(_, b)| f(b))
            .collect()
    }
    fn pick(&mut self, v: &[(usize, Battle)]) -> (usize, Battle) {
        v[self.rng.below(v.len() as u64) as usize].clone()
    }

    fn snapshot(&self) -> Snap {
        let mut keys = vec![arena_vault()];
        for i in 0..self.players.len() {
            keys.push(ata_of(&self.players[i]));
        }
        for c in &self.chars {
            let bk = battle_pda(c);
            keys.extend([*c, bk, escrow_pda(&bk), listing_pda(c)]);
        }
        Snap {
            data: snap(&self.w, &keys),
            mono: (0..self.players.len()).map(|i| self.mono_of(i)).collect(),
            vault: self.w.vault_mono(),
            battles: (0..self.chars.len()).map(|ci| self.battle_at(ci)).collect(),
        }
    }

    /// Runs the result against the oracle. Returns whether the action was refused.
    fn judge(&mut self, what: &str, res: TransactionResult, exp: Option<E>) -> bool {
        eprintln!("#{} {what} -> {exp:?}", self.report.actions);
        match exp {
            None => {
                if let Err(e) = &res {
                    panic!("{what}: expected success, got {:?}\n{}", e.err, e.meta.logs.join("\n"));
                }
                false
            }
            Some(err) => {
                *self.report.errors.entry(format!("{err:?}")).or_default() += 1;
                self.report.refused += 1;
                let code = ERROR_CODE_OFFSET + err as u32;
                match res {
                    Ok(_) => panic!("{what}: expected refusal {code}, but it succeeded"),
                    Err(e) => assert!(
                        format!("{:?}", e.err).contains(&format!("Custom({code})")),
                        "{what}: expected {code}, got {:?}\n{}",
                        e.err,
                        e.meta.logs.join("\n")
                    ),
                }
                true
            }
        }
    }

    fn step(&mut self) {
        self.report.actions += 1;
        let before = self.snapshot();
        let pick = self.rng.below(137);
        let (kind, refused) = match pick {
            0..=13 => self.a_create(),
            14..=19 => self.a_cancel(),
            20..=33 => self.a_accept(),
            34..=55 => self.a_take_turn(),
            56..=65 => self.a_start_pve(),
            66..=77 => self.a_commit(),
            78..=89 => self.a_resolve(),
            90..=99 => self.a_claim(),
            100..=102 => {
                let n = 1 + self.rng.below(TIMEOUT + 30);
                self.w.warp(n);
                (Kind::Other, false)
            }
            103..=107 => self.a_list(),
            108..=110 => self.a_cancel_listing(),
            111..=113 => self.a_buy(),
            114..=116 => self.a_buy_mono(),
            _ => self.a_pve_round(),
        };
        if refused {
            let after = self.snapshot();
            assert_eq!(before.data, after.data, "a refused action changed state (#{})", self.report.actions);
        }
        self.check(&before, kind);
    }

    // ----- PvP actions -----

    fn a_create(&mut self) -> (Kind, bool) {
        let ci = self.rand_char();
        let si = if self.rng.chance(85) { self.owner[ci] } else { self.rand_player() };
        let wager = match self.rng.below(10) {
            0 => 0,
            9 => 500 * UNIT,
            _ => (1 + self.rng.below(25)) * UNIT,
        };
        let target = match self.rng.below(10) {
            0..=5 => None,
            6..=8 => { let r = self.rand_player(); Some(self.pk(r)) },
            _ => Some(Pubkey::new_unique()),
        };
        let c = self.w.character(&self.chars[ci]);
        let exp = if c.owner != self.pk(si) {
            Some(E::NotOwner)
        } else if c.listed {
            Some(E::CharacterListed)
        } else if c.in_battle {
            Some(E::AlreadyInBattle)
        } else if wager == 0 {
            Some(E::ZeroWager)
        } else if self.mono_of(si) < wager {
            Some(E::NotEnoughMono)
        } else {
            None
        };
        if matches!(exp, Some(E::CharacterListed)) {
            self.report.listing_blocked += 1;
        }
        if exp.is_none() {
            self.report.battles_started += 1;
        }
        let res = self.w.create_challenge(&self.kp(si), &self.chars[ci], wager, target);
        (Kind::Other, self.judge("create_challenge", res, exp))
    }

    fn a_cancel(&mut self) -> (Kind, bool) {
        let v = self.live(|_| true);
        if v.is_empty() {
            return (Kind::Other, false);
        }
        let (ci, b) = self.pick(&v);
        let si = if self.rng.chance(80) { self.idx_of(&b.challenger) } else { self.rand_player() };
        let exp = if b.challenger != self.pk(si) {
            Some(E::NotChallenger)
        } else if b.status != Status::Open {
            Some(E::NotOpen)
        } else {
            None
        };
        let res = self.w.cancel_challenge(&self.kp(si), &self.chars[ci]);
        let refused = self.judge("cancel_challenge", res, exp);
        (Kind::Cancel, refused)
    }

    fn a_accept(&mut self) -> (Kind, bool) {
        let v = self.live(|_| true);
        if v.is_empty() {
            return (Kind::Other, false);
        }
        let (ci, b) = self.pick(&v);
        let si = self.rand_player();
        let mine: Vec<usize> = (0..self.chars.len()).filter(|&j| j != ci && self.owner[j] == si).collect();
        let cj = if !mine.is_empty() && self.rng.chance(90) {
            mine[self.rng.below(mine.len() as u64) as usize]
        } else {
            let mut j = self.rand_char();
            if j == ci {
                j = (j + 1) % self.chars.len();
            }
            j
        };
        let c = self.w.character(&self.chars[cj]);
        let exp = if c.owner != self.pk(si) {
            Some(E::NotOwner)
        } else if b.status != Status::Open {
            Some(E::NotOpen)
        } else if b.target.is_some_and(|t| t != self.pk(si)) {
            Some(E::NotTarget)
        } else if b.challenger == self.pk(si) {
            Some(E::OwnChallenge)
        } else if c.listed {
            Some(E::CharacterListed)
        } else if c.in_battle {
            Some(E::AlreadyInBattle)
        } else if self.mono_of(si) < b.wager {
            Some(E::NotEnoughMono)
        } else {
            None
        };
        if matches!(exp, Some(E::CharacterListed)) {
            self.report.listing_blocked += 1;
        }
        let res = self.w.accept_challenge(&self.kp(si), &self.chars[ci], &self.chars[cj]);
        (Kind::Other, self.judge("accept_challenge", res, exp))
    }

    fn a_take_turn(&mut self) -> (Kind, bool) {
        let active = self.live(|b| b.mode == Mode::Pvp && b.status == Status::Active);
        if active.is_empty() || self.rng.chance(5) {
            let others = self.live(|b| !(b.mode == Mode::Pvp && b.status == Status::Active));
            if others.is_empty() {
                return (Kind::Other, false);
            }
            let (ci, b) = self.pick(&others);
            let a = self.players[self.idx_of(&b.challenger)].insecure_clone();
            let battle_key = self.bk(ci);
            let accounts = accounts::TakeTurn {
                player: a.pubkey(),
                config: config_pda(),
                battle: battle_key,
                escrow: escrow_pda(&battle_key),
                arena_vault: arena_vault(),
                challenger_char: b.challenger_char,
                opponent_char: None,
                challenger_mono: ata_of(&a),
                opponent_mono: None,
                challenger: a.pubkey(),
                token_program: token::ID,
            };
            let res = self.w.send(&a, accounts, instruction::TakeTurn { mv: ATTACK });
            eprintln!("#{} take_turn on a non-active-PvP battle", self.report.actions);
            assert_error(res, E::NotActive);
            self.report.refused += 1;
            return (Kind::Other, true);
        }
        let (ci, b) = self.pick(&active);
        let side = b.to_move as usize;
        let mover = if side == 0 { b.challenger } else { b.opponent };
        let si = if self.rng.chance(75) { self.idx_of(&mover) } else { self.rand_player() };
        let mv = match self.rng.below(100) {
            0..=49 => ATTACK,
            50..=71 => SPECIAL,
            72..=89 => GUARD,
            _ => 3 + self.rng.below(250) as u8,
        };
        let exp = if self.pk(si) != mover {
            Some(E::NotYourTurn)
        } else if self.w.slot() > b.deadline_slot {
            Some(E::TurnExpired)
        } else if mv > 2 {
            Some(E::BadMove)
        } else if mv == SPECIAL && b.special_used[side] {
            Some(E::SpecialUsed)
        } else {
            None
        };
        let res = self.w.take_turn(&self.kp(si), &self.chars[ci], mv);
        (Kind::Move, self.judge("take_turn", res, exp))
    }

    // ----- PvE actions -----

    fn a_start_pve(&mut self) -> (Kind, bool) {
        let ci = self.rand_char();
        let si = if self.rng.chance(85) { self.owner[ci] } else { self.rand_player() };
        let enemy_id = if self.rng.chance(65) { ENEMY_WEAK } else { ENEMY_STRONG };
        let wager = match self.rng.below(10) {
            0 => 0,
            9 => 500 * UNIT,
            _ => (1 + self.rng.below(45)) * UNIT,
        };
        let e: Enemy = self.w.fetch(&enemy_pda(enemy_id));
        let c = self.w.character(&self.chars[ci]);
        let exp = if c.owner != self.pk(si) {
            Some(E::NotOwner)
        } else if c.listed {
            Some(E::CharacterListed)
        } else if c.in_battle {
            Some(E::AlreadyInBattle)
        } else if wager < e.min_wager || wager > e.max_wager {
            Some(E::WagerOutOfRange)
        } else if self.mono_of(si) < wager {
            Some(E::NotEnoughMono)
        } else {
            None
        };
        if matches!(exp, Some(E::CharacterListed)) {
            self.report.listing_blocked += 1;
        }
        if exp.is_none() {
            self.report.battles_started += 1;
        }
        let res = self.w.start_pve(&self.kp(si), &self.chars[ci], enemy_id, wager);
        (Kind::Other, self.judge("start_pve", res, exp))
    }

    fn a_commit(&mut self) -> (Kind, bool) {
        let v = self.live(|b| b.mode == Mode::Pve);
        if v.is_empty() {
            return (Kind::Other, false);
        }
        let (ci, b) = self.pick(&v);
        let si = if self.rng.chance(88) { self.idx_of(&b.challenger) } else { self.rand_player() };
        let mv = match self.rng.below(100) {
            0..=44 => ATTACK,
            45..=64 => SPECIAL,
            65..=89 => GUARD,
            _ => 3,
        };
        let rnd = self.w.new_randomness();
        let stale = self.rng.chance(10);
        if stale {
            self.w.warp(1);
        }
        let slot = self.w.slot();
        let exp = if !(b.status == Status::Active && b.challenger == self.pk(si)) {
            Some(E::NotYourTurn)
        } else if slot > b.deadline_slot {
            Some(E::TurnExpired)
        } else if stale {
            Some(E::RandomnessAlreadyRevealed)
        } else if mv > 2 {
            Some(E::BadMove)
        } else if mv == SPECIAL && b.special_used[0] {
            Some(E::SpecialUsed)
        } else {
            None
        };
        let res = self.w.commit_pve_turn(&self.kp(si), &self.chars[ci], mv, &rnd);
        (Kind::Other, self.judge("commit_pve_turn", res, exp))
    }

    fn a_resolve(&mut self) -> (Kind, bool) {
        let v = self.live(|b| b.mode == Mode::Pve);
        if v.is_empty() {
            return (Kind::Other, false);
        }
        let (ci, b) = self.pick(&v);
        let value = self.rng.value();
        let key = match self.rng.below(100) {
            0..=59 if b.status == Status::AwaitingRandomness => {
                self.w.reveal_randomness(&b.pending_randomness, value);
                b.pending_randomness
            }
            0..=74 => b.pending_randomness,
            75..=87 => {
                let k = self.w.new_randomness();
                self.w.reveal_randomness(&k, value);
                k
            }
            _ => Pubkey::default(),
        };
        let slot = self.w.slot();
        let exp = if key != b.pending_randomness {
            Some(E::WrongRandomness)
        } else if b.status != Status::AwaitingRandomness {
            Some(E::NotAwaitingRandomness)
        } else {
            let d = self.w.svm.get_account(&key).unwrap().data;
            let reveal_slot = u64::from_le_bytes(d[144..152].try_into().unwrap());
            if reveal_slot != 0 && reveal_slot == slot { None } else { Some(E::RandomnessNotReady) }
        };
        let resolver = self.rand_player();
        let res = self.w.resolve_pve_turn(&self.kp(resolver), &self.chars[ci], &key);
        (Kind::Resolve, self.judge("resolve_pve_turn", res, exp))
    }

    /// A well-formed PvE round: commit, oracle reveal, anyone resolves.
    fn a_pve_round(&mut self) -> (Kind, bool) {
        let v = self.live(|b| b.mode == Mode::Pve && b.status == Status::Active);
        if v.is_empty() {
            return (Kind::Other, false);
        }
        let (ci, b) = self.pick(&v);
        if self.w.slot() > b.deadline_slot {
            return (Kind::Other, false);
        }
        let mv = match self.rng.below(10) {
            0..=5 => ATTACK,
            6..=7 if !b.special_used[0] => SPECIAL,
            _ => GUARD,
        };
        let pi = self.idx_of(&b.challenger);
        let rnd = self.w.new_randomness();
        let res = self.w.commit_pve_turn(&self.kp(pi), &self.chars[ci], mv, &rnd);
        self.judge("pve_round commit", res, None);
        let value = self.rng.value();
        self.w.reveal_randomness(&rnd, value);
        let r = self.rand_player();
        let res = self.w.resolve_pve_turn(&self.kp(r), &self.chars[ci], &rnd);
        (Kind::Resolve, self.judge("pve_round resolve", res, None))
    }

    // ----- timeouts and market -----

    fn a_claim(&mut self) -> (Kind, bool) {
        if self.rng.chance(60) {
            let n = self.rng.below(2 * TIMEOUT);
            self.w.warp(n);
        }
        let v = self.live(|_| true);
        if v.is_empty() {
            return (Kind::Other, false);
        }
        let (ci, b) = self.pick(&v);
        let r = self.rand_player();
        let claimer = self.kp(r);
        let res = if b.status == Status::Open {
            let accounts = accounts::ClaimTimeout {
                claimer: claimer.pubkey(),
                config: config_pda(),
                battle: self.bk(ci),
                escrow: escrow_pda(&self.bk(ci)),
                arena_vault: arena_vault(),
                challenger_char: b.challenger_char,
                challenger_mono: ata(&b.challenger, &mono_mint()),
                opponent_char: None,
                opponent_mono: None,
                challenger: b.challenger,
                token_program: token::ID,
            };
            self.w.send(&claimer, accounts, instruction::ClaimTimeout {})
        } else {
            self.w.claim_timeout(&claimer, &self.chars[ci])
        };
        let exp = if b.status == Status::Open {
            Some(E::NotActive)
        } else if self.w.slot() > b.deadline_slot {
            None
        } else {
            Some(E::NotExpired)
        };
        let refused = self.judge("claim_timeout", res, exp);
        if !refused {
            self.report.timeouts += 1;
        }
        (Kind::Claim, refused)
    }

    fn a_list(&mut self) -> (Kind, bool) {
        let ci = self.rand_char();
        let si = if self.rng.chance(85) { self.owner[ci] } else { self.rand_player() };
        let price = if self.rng.chance(10) { 0 } else { (1 + self.rng.below(20)) * UNIT };
        let c = self.w.character(&self.chars[ci]);
        let exp = if c.owner != self.pk(si) {
            Some(E::NotOwner)
        } else if c.listed {
            Some(E::AlreadyListed)
        } else if c.in_battle {
            self.report.listing_blocked += 1;
            Some(E::AlreadyInBattle)
        } else if price == 0 {
            Some(E::ZeroPrice)
        } else {
            None
        };
        let res = self.w.list(&self.kp(si), &self.chars[ci], price);
        (Kind::Other, self.judge("list", res, exp))
    }

    fn a_cancel_listing(&mut self) -> (Kind, bool) {
        let listed: Vec<usize> = (0..self.chars.len()).filter(|&i| self.w.character(&self.chars[i]).listed).collect();
        if listed.is_empty() {
            return (Kind::Other, false);
        }
        let ci = listed[self.rng.below(listed.len() as u64) as usize];
        let si = if self.rng.chance(85) { self.owner[ci] } else { self.rand_player() };
        let l: Listing = self.w.fetch(&listing_pda(&self.chars[ci]));
        let exp = if l.seller != self.pk(si) { Some(E::NotSeller) } else { None };
        let res = self.w.cancel(&self.kp(si), &self.chars[ci]);
        (Kind::Other, self.judge("cancel listing", res, exp))
    }

    fn a_buy(&mut self) -> (Kind, bool) {
        let listed: Vec<usize> = (0..self.chars.len()).filter(|&i| self.w.character(&self.chars[i]).listed).collect();
        if listed.is_empty() {
            return (Kind::Other, false);
        }
        let ci = listed[self.rng.below(listed.len() as u64) as usize];
        let bi = self.rand_player();
        let l: Listing = self.w.fetch(&listing_pda(&self.chars[ci]));
        let expected = if self.rng.chance(85) { l.price } else { l.price + 1 };
        let exp = if self.pk(bi) == l.seller {
            Some(E::BuyingOwnListing)
        } else if expected != l.price {
            Some(E::PriceChanged)
        } else if self.w.usdc_of(&self.pk(bi)) < l.price {
            Some(E::NotEnoughUsdc)
        } else {
            None
        };
        let res = self.w.buy(&self.kp(bi), &self.chars[ci], &l.seller, expected);
        let refused = self.judge("buy", res, exp);
        if !refused {
            self.owner[ci] = bi;
        }
        (Kind::Other, refused)
    }

    fn a_buy_mono(&mut self) -> (Kind, bool) {
        let i = self.rand_player();
        let amount = (1 + self.rng.below(60)) * UNIT;
        let res = self.w.buy_mono(&self.kp(i), amount);
        let refused = self.judge("buy_mono", res, None);
        self.expected_supply += amount;
        (Kind::Other, refused)
    }

    // ----- invariants B1 to B7, checked after every action -----

    fn check(&mut self, before: &Snap, kind: Kind) {
        let n = self.chars.len();
        let at = self.report.actions;
        let index: HashMap<Pubkey, usize> = self.chars.iter().enumerate().map(|(i, c)| (*c, i)).collect();

        // B1: the MONO supply is grants + bought - burned; battles never mint or burn.
        let supply = self.w.mono_supply();
        assert_eq!(supply, self.expected_supply, "B1 supply drifted (#{at})");

        let mut held = self.w.vault_mono() + (0..self.players.len()).map(|i| self.mono_of(i)).sum::<u64>();
        let mut locked = vec![false; n];
        let mut live = 0;
        for ci in 0..n {
            let ch = self.w.character(&self.chars[ci]);
            // B7: battles never change an owner (only a successful buy does, and the model follows it).
            assert_eq!(ch.owner, self.pk(self.owner[ci]), "B7 owner changed (#{at})");
            // B3: a locked character is never listed, and the listing account tracks the flag.
            assert!(!(ch.in_battle && ch.listed), "B3 character both listed and in a battle (#{at})");
            assert_eq!(ch.listed, self.w.exists(&listing_pda(&self.chars[ci])), "B3 listing flag (#{at})");

            let bk = self.bk(ci);
            let ek = escrow_pda(&bk);
            let Some(b) = self.battle_at(ci) else {
                // B2/B4: no battle, no escrow.
                assert!(!self.w.exists(&ek), "B2 escrow outlived its battle (#{at})");
                continue;
            };
            live += 1;
            // B4: a battle never sits in Finished; settling closes it in the same instruction.
            assert_ne!(b.status, Status::Finished, "B4 a finished battle is still open (#{at})");
            // B2: the escrow holds one wager per joined side.
            let sides = match (b.mode, b.status) {
                (Mode::Pvp, Status::Open) | (Mode::Pve, _) => 1,
                (Mode::Pvp, _) => 2,
            };
            let escrow = self.w.token_balance(&ek);
            assert_eq!(escrow, b.wager * sides, "B2 escrow balance (#{at})");
            held += escrow;
            // B6: an Active battle always has a legal move (Guard) and a deadline that lets anyone end it.
            if b.status != Status::Open {
                assert!(b.hp[0] > 0 && b.hp[1] > 0, "B6 a settled-looking battle is still active (#{at})");
                assert!(b.deadline_slot > 0 && b.to_move <= 1, "B6 (#{at})");
                assert_eq!(b.status == Status::AwaitingRandomness, b.pending_randomness != Pubkey::default(), "B6 (#{at})");
            } else {
                assert_eq!(b.mode, Mode::Pvp);
            }
            // B3: in_battle marks exactly the characters of live battles.
            assert!(ch.in_battle, "B3 challenger char not locked (#{at})");
            locked[ci] = true;
            if b.mode == Mode::Pvp && b.status != Status::Open {
                let oj = *index.get(&b.opponent_char).expect("opponent char");
                locked[oj] = true;
            }
            if let Some(old) = &before.battles[ci] {
                assert!(b.turn >= old.turn, "B4 turn went backwards (#{at})");
                assert_eq!((b.wager, b.challenger, b.mode), (old.wager, old.challenger, old.mode), "(#{at})");
                if old.status != Status::Open {
                    assert_ne!(b.status, Status::Open, "B4 battle went back to Open (#{at})");
                    assert!(b.hp[0] <= old.hp[0] && b.hp[1] <= old.hp[1], "hp rose (#{at})");
                }
            }
        }
        for ci in 0..n {
            assert_eq!(self.w.character(&self.chars[ci]).in_battle, locked[ci], "B3 lock flag out of step with battles (#{at})");
        }
        self.report.max_live = self.report.max_live.max(live);
        // B1/B4: every MONO is in a wallet, an escrow or the vault, so nothing was paid twice.
        assert_eq!(held, supply, "B1/B4 MONO leaked or was paid twice (#{at})");

        // B4/B5: settlement pays exactly once and the vault never pays more than it holds.
        let vanished: Vec<usize> = (0..n).filter(|&ci| before.battles[ci].is_some() && self.battle_at(ci).is_none()).collect();
        assert!(vanished.len() <= 1, "one action settled several battles (#{at})");
        let vault_delta = self.w.vault_mono() as i128 - before.vault as i128;
        let now: Vec<u64> = (0..self.players.len()).map(|i| self.mono_of(i)).collect();
        let delta = |i: usize| now[i] as i128 - before.mono[i] as i128;
        let Some(&ci) = vanished.first() else {
            assert_eq!(vault_delta, 0, "B5 the vault moved without a settlement (#{at})");
            return;
        };
        let b = before.battles[ci].clone().unwrap();
        let pi = self.idx_of(&b.challenger);
        let wager = b.wager as i128;
        let mut expect = vec![0i128; self.players.len()];
        let expect_vault: i128;
        match (b.mode, b.status) {
            (Mode::Pvp, Status::Open) => {
                assert_eq!(kind, Kind::Cancel, "(#{at})");
                expect[pi] = wager;
                expect_vault = 0;
                self.report.cancelled += 1;
            }
            (Mode::Pvp, _) => {
                let fee = bps(2 * b.wager, self.w.config().battle_fee_bps) as i128;
                let winner_side = match kind {
                    Kind::Move => b.to_move,
                    Kind::Claim => 1 - b.to_move,
                    k => panic!("PvP battle closed by {k:?} (#{at})"),
                };
                let winner = if winner_side == 0 { pi } else { self.idx_of(&b.opponent) };
                expect[winner] = 2 * wager - fee;
                expect_vault = fee;
                self.report.pvp_settled += 1;
            }
            (Mode::Pve, _) => {
                let e: Enemy = self.w.fetch(&b.enemy);
                let reward = bps(b.wager, e.reward_bps).min(before.vault) as i128;
                let won = match kind {
                    Kind::Claim => false,
                    Kind::Resolve => delta(pi) > 0,
                    k => panic!("PvE battle closed by {k:?} (#{at})"),
                };
                if won {
                    // B5: the reward never exceeds the vault balance.
                    assert!(reward <= before.vault as i128, "B5 (#{at})");
                    expect[pi] = wager + reward;
                    expect_vault = -reward;
                    self.report.pve_won += 1;
                    if reward > 0 {
                        self.report.pve_rewarded += 1;
                    }
                    if (bps(b.wager, e.reward_bps) as i128) > reward {
                        self.report.pve_reward_capped += 1;
                    }
                } else {
                    expect_vault = wager;
                    self.report.pve_lost += 1;
                }
            }
        }
        for i in 0..self.players.len() {
            assert_eq!(delta(i), expect[i], "B4 payout to player {i} (#{at})");
        }
        assert_eq!(vault_delta, expect_vault, "B4/B5 vault delta (#{at})");
    }

    /// B6: with every deadline passed, every battle can be ended by anyone.
    fn drain(&mut self) {
        self.w.warp(TIMEOUT + 1);
        for ci in 0..self.chars.len() {
            let Some(b) = self.battle_at(ci) else { continue };
            let before = self.snapshot();
            self.report.actions += 1;
            if b.status == Status::Open {
                let res = self.w.cancel_challenge(&self.kp(self.idx_of(&b.challenger)), &self.chars[ci]);
                self.judge("drain cancel", res, None);
                self.check(&before, Kind::Cancel);
            } else {
                let res = self.w.claim_timeout(&self.kp(0), &self.chars[ci]);
                self.judge("drain claim", res, None);
                self.check(&before, Kind::Claim);
            }
        }
        for ci in 0..self.chars.len() {
            assert!(self.battle_at(ci).is_none());
            assert!(!self.w.character(&self.chars[ci]).in_battle);
            assert!(!self.w.exists(&escrow_pda(&self.bk(ci))));
        }
        let held = self.w.vault_mono() + (0..self.players.len()).map(|i| self.mono_of(i)).sum::<u64>();
        assert_eq!(held, self.w.mono_supply());
    }
}

fn run_fuzz(seed: u64, actions: u32) -> Report {
    let mut f = Fuzz::new(seed);
    for _ in 0..actions {
        f.step();
    }
    f.drain();
    eprintln!("{:#?}", f.report);
    f.report
}

fn err_count(r: &Report, name: &str) -> u32 {
    r.errors.get(name).copied().unwrap_or(0)
}

#[test]
fn b1_battles_never_mint_or_burn_mono() {
    let r = run_fuzz(0xB1, 450);
    assert!(r.pvp_settled + r.pve_won + r.pve_lost >= 5, "{r:?}");
}

#[test]
fn b2_escrow_holds_one_wager_per_joined_side_until_settlement() {
    let r = run_fuzz(0xB2, 450);
    assert!(r.battles_started >= 10 && r.max_live >= 3, "{r:?}");
}

#[test]
fn b3_locked_characters_are_never_listed_and_listed_ones_never_battle() {
    let r = run_fuzz(0xB3, 450);
    assert!(r.listing_blocked >= 1, "{r:?}");
    assert!(err_count(&r, "AlreadyInBattle") >= 1, "{r:?}");
}

#[test]
fn b4_a_battle_pays_out_exactly_once_and_stays_closed() {
    let r = run_fuzz(0xB4, 450);
    assert!(r.pvp_settled >= 1 && r.pve_won + r.pve_lost >= 2, "{r:?}");
}

#[test]
fn b5_arena_vault_never_pays_more_than_it_holds() {
    let r = run_fuzz(0xB5, 450);
    assert!(r.pve_won >= 1 && r.pve_lost >= 1 && r.pve_rewarded >= 1, "{r:?}");
}

#[test]
fn b6_every_active_battle_can_be_finished() {
    let r = run_fuzz(0xB6, 450);
    assert!(r.timeouts >= 3, "{r:?}");
}

#[test]
fn b7_battles_never_change_a_character_owner() {
    let r = run_fuzz(0xB7, 450);
    assert!(r.battles_started >= 10, "{r:?}");
}
