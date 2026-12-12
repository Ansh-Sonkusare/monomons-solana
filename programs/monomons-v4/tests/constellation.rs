//! LiteSVM tests for constellations (`ascend`), loaner heroes and constellation-aware combat.
mod common;

use anchor_lang::prelude::Pubkey;
use common::*;
use monomons_v4::constellation::effective_stats;
use monomons_v4::errors::MonomonsError as E;
use monomons_v4::state::*;
use monomons_v4::types::*;
use solana_keypair::Keypair;
use solana_signer::Signer;

const HERO: u16 = 301;

/// `n` Characters of `HERO` owned by `owner`, on banner 1, with `minted` set to match.
fn copies(w: &mut World, owner: &Pubkey, n: u32) -> Vec<Pubkey> {
    w.set_minted(1, HERO, n);
    (0..n).map(|_| w.grant_character(owner, HERO)).collect()
}

fn burned(w: &World, hero_id: u16) -> (u32, u32, u32) {
    let b = w.banner(1);
    let s = b.slots().iter().find(|s| s.hero_id == hero_id).unwrap();
    (s.minted, s.burned, s.circulating())
}

// ---------- ascend ----------

#[test]
fn ascend_climbs_to_c6_closes_each_duplicate_and_counts_burns() {
    let mut w = World::with_banner();
    let me = w.player(0);
    let cs = copies(&mut w, &me.pubkey(), 8);
    let (main, dups) = (cs[0], &cs[1..]);
    for (i, dup) in dups.iter().take(6).enumerate() {
        let before = w.svm.get_balance(&me.pubkey()).unwrap();
        let rent = w.svm.get_balance(dup).unwrap();
        w.ascend(&me, &main, dup).unwrap();
        assert_eq!(w.character(&main).constellation, i as u8 + 1);
        assert!(!w.exists(dup), "dup {i} closed");
        let gained = w.svm.get_balance(&me.pubkey()).unwrap() + 5_000 - before;
        assert_eq!(gained, rent, "the dup's rent returns to the owner (minus the tx fee)");
    }
    assert_eq!(burned(&w, HERO), (8, 6, 2), "minted stays 8, burned 6, circulating 2");
    assert!(w.banner(1).slots().iter().all(|s| s.minted <= s.supply), "invariant 1");
    assert_error(w.ascend(&me, &main, &dups[6]), E::MaxConstellation);
    assert_eq!(burned(&w, HERO).1, 6, "a refused ascend burns nothing");
    assert!(w.exists(&dups[6]));
}

#[test]
fn ascend_works_on_a_real_pull() {
    let mut w = World::with_banner();
    let me = w.player(0);
    let rnd = w.pull_and_reveal(&me, 1, 10, value_for_roll(9_000));
    let b = w.banner(1);
    let pull_chars: Vec<Pubkey> = (0..10).map(|i| character_pda(&pull_pda(&rnd), i)).collect();
    let (main, dup) = pull_chars
        .iter()
        .enumerate()
        .flat_map(|(i, a)| pull_chars[i + 1..].iter().map(move |b| (*a, *b)))
        .find(|(a, b)| w.character(a).hero_id == w.character(b).hero_id)
        .expect("ten pulls of a 2-hero 3-star pool repeat a hero");
    let hero = w.character(&main).hero_id;
    w.ascend(&me, &main, &dup).unwrap();
    assert_eq!(w.character(&main).constellation, 1);
    let slot = |b: &Banner| *b.slots().iter().find(|s| s.hero_id == hero).unwrap();
    let after = slot(&w.banner(1));
    assert_eq!((after.burned, after.minted), (1, slot(&b).minted));
}

#[test]
fn ascend_refusals() {
    let mut w = World::with_banner();
    let me = w.player(0);
    let other = w.player(0);
    let cs = copies(&mut w, &me.pubkey(), 4);
    let (main, dup) = (cs[0], cs[1]);

    let theirs = w.grant_character(&other.pubkey(), HERO);
    assert_error(w.ascend(&me, &main, &theirs), E::NotOwner);
    assert_error(w.ascend(&other, &main, &dup), E::NotOwner);
    assert_error(w.ascend(&me, &main, &main), E::SameCharacter);

    let other_hero = w.grant_character(&me.pubkey(), 302);
    assert_error(w.ascend(&me, &main, &other_hero), E::NotSameHero);

    w.list(&me, &dup, 1_000).unwrap();
    assert_error(w.ascend(&me, &main, &dup), E::CharacterListed);
    assert_error(w.ascend(&me, &dup, &cs[2]), E::CharacterListed);
    w.cancel(&me, &dup).unwrap();

    w.create_challenge(&me, &cs[2], 10 * UNIT, None).unwrap();
    assert_error(w.ascend(&me, &main, &cs[2]), E::AlreadyInBattle);
    assert_error(w.ascend(&me, &cs[2], &cs[3]), E::AlreadyInBattle);

    w.edit_character(&main, |c| c.constellation = 6);
    assert_error(w.ascend(&me, &main, &dup), E::MaxConstellation);

    w.edit_character(&dup, |c| c.loaner = true);
    assert_error(w.ascend(&me, &cs[3], &dup), E::LoanerLocked);
    assert_error(w.ascend(&me, &dup, &cs[3]), E::LoanerLocked);

    w.edit_character(&dup, |c| c.loaner = false);
    let mut banner2 = test_banner();
    banner2.slots.truncate(6);
    w.create_banner(2, banner2).unwrap();
    assert_error(w.ascend_with(&me, &cs[3], &dup, &banner_pda(2)), E::WrongBanner);
    assert_eq!(burned(&w, HERO).1, 0, "no refusal burned anything");
}

// ---------- fuse ----------

/// opus L4: `initialize` left `fuse_reward` at 0, so until the admin called `set_fuse_reward` a fuse
/// destroyed a copy for nothing.
#[test]
fn fuse_pays_the_default_reward_without_set_fuse_reward() {
    let mut w = World::with_banner();
    let me = w.player(0);
    let cs = copies(&mut w, &me.pubkey(), 2);
    w.fuse(&me, &cs[0], &cs[1]).unwrap();
    assert_eq!(w.player_record(&me.pubkey()).shards, 9, "a 3-star fuses for the default fuse_reward[0]");
}

#[test]
fn fuse_burns_a_duplicate_for_shards_and_counts_the_burn() {
    let mut w = World::with_banner();
    let me = w.player(0);
    let admin = w.admin.insecure_clone();
    assert_error(w.set_fuse_reward(&me, [9, 28, 280]), E::NotAdmin);
    w.set_fuse_reward(&admin, [9, 28, 280]).unwrap();
    let cs = copies(&mut w, &me.pubkey(), 3);
    let supply = w.mono_supply();
    w.fuse(&me, &cs[0], &cs[1]).unwrap();
    assert!(!w.exists(&cs[1]), "the duplicate is closed");
    assert_eq!(w.player_record(&me.pubkey()).shards, 9, "a 3-star fuses for fuse_reward[0]");
    assert_eq!(burned(&w, HERO), (3, 1, 2));
    assert_eq!((w.mono(&me.pubkey()), w.mono_supply()), (GRANT, supply), "shards never touch MONO");

    w.set_minted(1, 101, 2);
    let fives = [w.grant_character(&me.pubkey(), 101), w.grant_character(&me.pubkey(), 101)];
    w.fuse(&me, &fives[0], &fives[1]).unwrap();
    assert_eq!(w.player_record(&me.pubkey()).shards, 9 + 280);
}

#[test]
fn fuse_refusals() {
    let mut w = World::with_banner();
    let me = w.player(0);
    let cs = copies(&mut w, &me.pubkey(), 3);
    assert_error(w.fuse(&me, &cs[0], &cs[0]), E::SameCharacter);
    let other = w.grant_character(&me.pubkey(), 302);
    assert_error(w.fuse(&me, &other, &cs[1]), E::NotSameHero);
    let thief = w.player(0);
    assert_error(w.fuse(&thief, &cs[0], &cs[1]), E::NotOwner);
    w.edit_character(&cs[1], |c| c.listed = true);
    assert_error(w.fuse(&me, &cs[0], &cs[1]), E::CharacterListed);
    w.edit_character(&cs[1], |c| {
        c.listed = false;
        c.in_battle = true;
    });
    assert_error(w.fuse(&me, &cs[0], &cs[1]), E::AlreadyInBattle);
    w.edit_character(&cs[1], |c| {
        c.in_battle = false;
        c.loaner = true;
    });
    assert_error(w.fuse(&me, &cs[0], &cs[1]), E::LoanerLocked);
    w.edit_character(&cs[2], |c| c.in_battle = true);
    w.edit_character(&cs[1], |c| c.loaner = false);
    w.fuse(&me, &cs[2], &cs[1]).unwrap();
    assert_eq!(burned(&w, HERO).1, 1, "only the fused copy is checked, the kept one may be busy");
}

// ---------- loaners ----------

fn loaner_world() -> World {
    let mut w = World::with_banner();
    w.set_loaners([301, 302, 901]).unwrap();
    w
}

#[test]
fn set_loaners_checks_admin_rarity_and_distinctness() {
    let mut w = World::with_banner();
    let mallory = w.wallet();
    assert_error(w.set_loaners_as(&mallory, [301, 302, 901]), E::NotAdmin);
    assert_error(w.set_loaners([301, 302, 201]), E::BadLoaners);
    assert_error(w.set_loaners([301, 301, 302]), E::BadLoaners);
    assert!(w.set_loaners([301, 302, 777]).is_err(), "a hero that does not exist");
    assert_eq!(w.config().loaners, None);
    w.set_loaners([301, 302, 901]).unwrap();
    assert_eq!(w.config().loaners, Some([301, 302, 901]));
}

#[test]
fn register_grants_three_loaners_that_stay_off_the_banner_supply() {
    let mut w = loaner_world();
    let me = w.player(0);
    for (i, hero) in [301u16, 302, 901].into_iter().enumerate() {
        let c = w.character(&loaner_pda(&me.pubkey(), i as u8));
        assert_eq!((c.owner, c.hero_id, c.loaner, c.constellation), (me.pubkey(), hero, true, 0));
        assert_eq!((c.banner, c.listed, c.in_battle), (Pubkey::default(), false, false));
    }
    assert_eq!(w.banner(1).minted(), 0, "loaners are not banner supply");
    assert_eq!(w.mono(&me.pubkey()), GRANT);
    assert_error(w.register(&me), E::AlreadyRegistered);
}

/// codex M7: a MONO starter grant is farmable with free wallets, so the shipped config grants none.
/// A new player still gets the three loaners and can play PvE and ranked with them.
#[test]
fn with_no_starter_grant_register_mints_no_mono_but_still_lends_the_loaners() {
    let mut w = World::bare();
    w.initialize(MONO_PRICE, 0, RESALE_FEE_BPS).unwrap();
    w.create_roster().unwrap();
    w.set_loaners([301, 302, 901]).unwrap();
    let k = w.funded_wallet(0);
    w.register(&k).unwrap();
    assert_eq!(w.mono(&k.pubkey()), 0);
    assert!((0..3).all(|i| w.character(&loaner_pda(&k.pubkey(), i)).loaner));
}

#[test]
fn register_needs_the_loaner_accounts_once_loaners_are_set() {
    let mut w = loaner_world();
    let k = w.funded_wallet(0);
    assert_error(w.register_with(&k, &[]), E::WrongCharacterAccount);
    let wrong = [loaner_pda(&k.pubkey(), 1), loaner_pda(&k.pubkey(), 0), loaner_pda(&k.pubkey(), 2)];
    assert_error(w.register_with(&k, &wrong), E::WrongCharacterAccount);
    w.register(&k).unwrap();
}

#[test]
fn register_without_configured_loaners_grants_none() {
    let mut w = World::with_banner();
    let me = w.player(0);
    assert!(!w.exists(&loaner_pda(&me.pubkey(), 0)));
}

#[test]
fn loaners_cannot_be_listed_ascended_or_wagered_in_pvp() {
    let mut w = loaner_world();
    let me = w.player(0);
    let foe = w.player(0);
    let l0 = loaner_pda(&me.pubkey(), 0);
    assert_error(w.list(&me, &l0, 1_000), E::LoanerLocked);
    assert!(!w.exists(&listing_pda(&l0)));
    assert_error(w.create_challenge(&me, &l0, 10 * UNIT, None), E::LoanerLocked);

    let normal = w.grant_character(&foe.pubkey(), 301);
    w.create_challenge(&foe, &normal, 10 * UNIT, None).unwrap();
    assert_error(w.accept_challenge(&me, &normal, &l0), E::LoanerLocked);

    let main = w.grant_character(&me.pubkey(), 301);
    w.set_minted(1, 301, 2);
    assert_error(w.ascend(&me, &main, &l0), E::LoanerLocked);
    assert_error(w.ascend(&me, &l0, &main), E::LoanerLocked);
}

#[test]
fn a_loaner_can_still_play_pve() {
    let mut w = loaner_world();
    let me = w.player(0);
    w.create_enemy(1, 901, 10 * UNIT, Rarity::Five).unwrap();
    let l0 = loaner_pda(&me.pubkey(), 0);
    w.start_pve(&me, &l0, 1).unwrap();
    assert!(w.character(&l0).in_battle);
}

// ---------- combat ----------

fn fresh_duel(c_main: u8, c_foe: u8) -> (World, Keypair, Keypair, Pubkey, Pubkey) {
    let mut w = World::with_banner();
    let (a, b) = (w.player(0), w.player(0));
    let ca = w.grant_character(&a.pubkey(), HERO);
    let cb = w.grant_character(&b.pubkey(), HERO);
    w.edit_character(&ca, |c| c.constellation = c_main);
    w.edit_character(&cb, |c| c.constellation = c_foe);
    w.create_challenge(&a, &ca, 10 * UNIT, None).unwrap();
    w.accept_challenge(&b, &ca, &cb).unwrap();
    (w, a, b, ca, cb)
}

#[test]
fn c6_fights_with_its_bonuses_and_c0_is_unchanged() {
    let hero = test_roster().into_iter().find(|(id, _)| *id == HERO).unwrap().1;
    let c6 = effective_stats(&hero.stats, &hero.constellations, 6);
    assert!(c6.hp > hero.stats.hp && c6.atk > hero.stats.atk && c6.def > hero.stats.def, "{c6:?}");

    let (w0, a0, _, ca0, _) = fresh_duel(0, 0);
    let d0 = w0.battle(&battle_pda(&ca0)).duel;
    assert_eq!((d0.sides[0].hp, d0.sides[1].hp), (hero.stats.hp, hero.stats.hp), "C0 starts at the stored HP");

    let (mut w6, a6, _, ca6, _) = fresh_duel(6, 0);
    let d6 = w6.battle(&battle_pda(&ca6)).duel;
    assert_eq!((d6.sides[0].hp, d6.sides[1].hp), (c6.hp, hero.stats.hp), "the C6 side starts at its effective HP");

    let mut w0 = w0;
    w0.take_turn(&a0, &ca0, Move::Basic).unwrap();
    w6.take_turn(&a6, &ca6, Move::Basic).unwrap();
    let foe_hp = |w: &World, c: &Pubkey| w.battle(&battle_pda(c)).duel.sides[1].hp;
    let hit0 = hero.stats.hp - foe_hp(&w0, &ca0);
    let hit6 = hero.stats.hp - foe_hp(&w6, &ca6);
    assert_eq!(hit0, hero.stats.atk - hero.stats.def / 2, "C0 damage is the base formula");
    assert!(hit6 > hit0, "C6 hits harder: {hit6} vs {hit0}");
}

#[test]
fn the_c0_side_of_a_mixed_duel_still_uses_base_stats_when_it_defends() {
    let (mut w, a, _, ca, _) = fresh_duel(0, 6);
    let hero = w.hero(HERO);
    let c6 = effective_stats(&hero.stats, &hero.constellations, 6);
    w.take_turn(&a, &ca, Move::Basic).unwrap();
    let d = w.battle(&battle_pda(&ca)).duel;
    assert_eq!(d.sides[1].hp, c6.hp - (hero.stats.atk - c6.def / 2), "the C6 defender's DEF counts");
}

// ---------- create_hero ----------

#[test]
fn create_hero_stores_constellations_and_refuses_an_over_budget_set() {
    let mut w = World::new();
    let mut def = test_roster().into_iter().find(|(id, _)| *id == HERO).unwrap().1;
    def.constellations = [Bonus::EffectPct { bps: 2_000 }; 6];
    assert_error(w.create_hero(HERO, def), E::BadConstellation);
    def.constellations[0] = Bonus::Stat { stat: StatKind::Hp, bps: 0 };
    assert_error(w.create_hero(HERO, def), E::BadConstellation);
    def.constellations = test_constellations();
    w.create_hero(HERO, def).unwrap();
    assert_eq!(w.hero(HERO).constellations, test_constellations());
}
