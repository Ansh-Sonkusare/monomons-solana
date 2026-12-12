#![allow(clippy::result_large_err)]
//! LiteSVM tests for the v4 instructions: heroes, banners, pity pulls, reveal and ability combat.
//! Randomness is the SlotHashes sysvar, written directly by the tests.
mod common;

use common::*;
use monomons_v4::errors::MonomonsError as E;
use monomons_v4::gacha::draw_many;
use monomons_v4::randomness::SLOT_HASHES;
use monomons_v4::state::*;
use monomons_v4::types::*;
use solana_signer::Signer;

fn set_time(w: &mut World, ts: i64) {
    let mut clock = w.svm.get_sysvar::<anchor_lang::prelude::Clock>();
    clock.unix_timestamp = ts;
    w.svm.set_sysvar(&clock);
}

fn five_star() -> HeroInput {
    test_roster().into_iter().find(|(id, _)| *id == 101).unwrap().1
}

fn slot(hero_id: u16, supply: u32) -> SlotInput {
    SlotInput { hero_id, supply }
}

// ---------- create_hero ----------

#[test]
fn create_hero_stores_the_kit_unlocked() {
    let mut w = World::new();
    w.create_hero(101, five_star()).unwrap();
    let h = w.hero(101);
    assert_eq!((h.hero_id, h.rarity, h.locked), (101, Rarity::Five, false));
    assert_eq!(h.stats, five_star().stats);
    assert_eq!(h.kit, five_star().kit);
}

#[test]
fn create_hero_requires_admin() {
    let mut w = World::new();
    let mallory = w.wallet();
    assert_error(w.create_hero_as(&mallory, 101, five_star()), E::NotAdmin);
}

#[test]
fn create_hero_rejects_a_kit_outside_its_rarity_budget() {
    let mut w = World::new();
    let mut weak = five_star();
    weak.rarity = Rarity::Three;
    assert_error(w.create_hero(101, weak), E::BadAbility);
    let mut bad = five_star();
    bad.kit.burst.cost = 10;
    assert_error(w.create_hero(101, bad), E::BadAbility);
    let mut zero = five_star();
    zero.stats.hp = 0;
    assert_error(w.create_hero(101, zero), E::BadAbility);
}

#[test]
fn create_hero_twice_fails() {
    let mut w = World::new();
    w.create_hero(101, five_star()).unwrap();
    assert!(w.create_hero(101, five_star()).is_err());
}

// ---------- create_banner ----------

#[test]
fn create_banner_copies_rarity_and_locks_heroes() {
    let mut w = World::new();
    w.create_roster().unwrap();
    w.create_banner(1, test_banner()).unwrap();
    let b = w.banner(1);
    assert_eq!((b.slot_count, b.featured, b.pending, b.total_supply()), (6, Some(FEATURED), 0, 204));
    assert_eq!(b.slots()[0], HeroSlot { hero_id: 101, rarity: 2, supply: 6, minted: 0, burned: 0 });
    assert_eq!(b.slots()[3].rarity, 1);
    assert_eq!(b.slots()[5].rarity, 0);
    assert!(w.hero(101).locked && w.hero(302).locked);
    assert!(!w.hero(901).locked, "heroes outside the banner stay editable");
}

#[test]
fn create_banner_requires_admin() {
    let mut w = World::new();
    w.create_roster().unwrap();
    let mallory = w.wallet();
    assert_error(w.create_banner_as(&mallory, 1, test_banner()), E::NotAdmin);
}

#[test]
fn create_banner_rejects_an_empty_window() {
    let mut w = World::new();
    w.create_roster().unwrap();
    let mut input = test_banner();
    input.end_ts = input.start_ts;
    assert_error(w.create_banner(1, input), E::BadWindow);
}

#[test]
fn create_banner_rejects_bad_rosters() {
    let mut w = World::new();
    w.create_roster().unwrap();
    let with = |f: &dyn Fn(&mut BannerInput)| {
        let mut i = test_banner();
        f(&mut i);
        i
    };
    assert_error(w.create_banner(1, with(&|i| i.slots.clear())), E::BadRoster);
    assert_error(w.create_banner(1, with(&|i| i.slots[1].hero_id = 101)), E::BadRoster);
    assert_error(w.create_banner(1, with(&|i| i.slots[1].supply = 0)), E::BadRoster);
    assert_error(w.create_banner(1, with(&|i| i.featured = Some(201))), E::BadRoster);
    assert_error(w.create_banner(1, with(&|i| i.featured = Some(999))), E::BadRoster);
    assert_error(w.create_banner(1, with(&|i| i.slots.retain(|s| s.hero_id != 201))), E::BadRoster);
    assert_error(w.create_banner(1, with(&|i| i.slots.retain(|s| s.hero_id < 200))), E::BadRoster);
    let admin = w.admin.insecure_clone();
    let heroes = [hero_pda(101)];
    assert_error(w.create_banner_with_heroes(&admin, 1, test_banner(), &heroes), E::BadRoster);
    let too_many = with(&|i| i.slots = (0..17).map(|n| slot(100 + n, 1)).collect());
    assert_error(w.create_banner(1, too_many), E::BadRoster);
    assert!(w.svm.get_account(&banner_pda(1)).is_none_or(|a| a.lamports == 0), "no failed attempt left a banner");
}

#[test]
fn create_banner_rejects_a_hero_account_that_is_not_the_slot_hero() {
    let mut w = World::new();
    w.create_roster().unwrap();
    let admin = w.admin.insecure_clone();
    let mut heroes: Vec<_> = test_banner().slots.iter().map(|s| hero_pda(s.hero_id)).collect();
    heroes.swap(0, 1);
    assert_error(w.create_banner_with_heroes(&admin, 1, test_banner(), &heroes), E::WrongHeroDef);
    heroes.swap(0, 1);
    heroes[0] = hero_pda(901);
    assert_error(w.create_banner_with_heroes(&admin, 1, test_banner(), &heroes), E::WrongHeroDef);
}

// ---------- pull ----------

#[test]
fn single_pull_burns_reserves_and_marks_in_flight() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let supply = w.mono_supply();
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
    assert_eq!(w.mono(&p.pubkey()), GRANT - PULL_PRICE);
    assert_eq!(w.mono_supply(), supply - PULL_PRICE);
    assert_eq!(w.banner(1).pending, 1);
    assert_eq!(w.pity(1, &p.pubkey()).in_flight, Some(pull_pda(&rnd)));
    let pull = w.pull_account(&rnd);
    assert_eq!((pull.count, pull.revealed, pull.player), (1, false, p.pubkey()));
}

#[test]
fn ten_pull_burns_ten_prices_for_one_randomness_account() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 10).unwrap();
    assert_eq!(w.mono(&p.pubkey()), GRANT - 10 * PULL_PRICE);
    assert_eq!((w.banner(1).pending, w.pull_account(&rnd).count), (10, 10));
}

#[test]
fn pull_count_must_be_one_or_ten() {
    let mut w = World::with_banner();
    let p = w.player(0);
    for count in [0, 2, 9, 11] {
        let rnd = w.new_randomness();
        assert_error(w.pull(&p, 1, &rnd, count), E::BadPullCount);
    }
}

#[test]
fn pull_only_inside_the_banner_window() {
    let mut w = World::with_banner();
    let p = w.player(0);
    set_time(&mut w, T0 - 1);
    let rnd = w.new_randomness();
    assert_error(w.pull(&p, 1, &rnd, 1), E::BannerNotOpen);
    set_time(&mut w, T0 + DAY);
    assert_error(w.pull(&p, 1, &rnd, 1), E::BannerNotOpen);
    set_time(&mut w, T0 + DAY - 1);
    w.pull(&p, 1, &rnd, 1).unwrap();
}

#[test]
fn one_in_flight_pull_per_player_and_banner() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let first = w.new_randomness();
    w.pull(&p, 1, &first, 1).unwrap();
    let second = w.new_randomness();
    assert_error(w.pull(&p, 1, &second, 1), E::PullInFlight);
    let other = w.player(0);
    w.pull(&other, 1, &second, 1).unwrap();
}

#[test]
fn pull_is_refused_when_the_deck_is_reserved() {
    let mut w = World::new();
    w.create_roster().unwrap();
    let mut tiny = test_banner();
    tiny.slots = vec![slot(101, 1), slot(201, 1), slot(301, 1)];
    w.create_banner(1, tiny).unwrap();
    let p = w.player(0);
    let rnd = w.new_randomness();
    assert_error(w.pull(&p, 1, &rnd, 10), E::SoldOut);
    w.pull(&p, 1, &rnd, 1).unwrap();
    let q = w.player(0);
    let other = w.new_randomness();
    w.pull(&q, 1, &other, 1).unwrap();
    let r = w.player(0);
    let third = w.new_randomness();
    w.pull(&r, 1, &third, 1).unwrap();
    let s = w.player(0);
    let fourth = w.new_randomness();
    assert_error(w.pull(&s, 1, &fourth, 1), E::SoldOut);
}

#[test]
fn pull_needs_the_mono() {
    let mut w = World::with_banner();
    let p = w.player(0);
    w.pull_and_reveal(&p, 1, 10, [3; 32]);
    assert_eq!(w.mono(&p.pubkey()), 0);
    let rnd = w.new_randomness();
    assert_error(w.pull(&p, 1, &rnd, 1), E::NotEnoughMono);
}

// ---------- reveal ----------

/// What the pure functions award for `value`, from the banner and pity as stored right now.
fn expected(w: &World, player: &anchor_lang::prelude::Pubkey, value: [u8; 32], count: u8) -> (Vec<u16>, Vec<u32>, Banner, Pity) {
    let mut banner = w.banner(1);
    let mut pity = w.pity(1, player);
    let slots_before = banner.slots().to_vec();
    let featured = banner.featured;
    let odds = banner.odds;
    let awards = draw_many(banner.slots_mut(), featured, &odds, &mut pity.track, &value, count);
    let heroes = awards.iter().map(|a| slots_before[a.slot].hero_id).collect();
    let serials = awards.iter().map(|a| a.serial).collect();
    (heroes, serials, banner, pity)
}

#[test]
fn reveal_a_single_pull_mints_the_drawn_hero() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
    let hash = (0..=u16::MAX)
        .map(|i| [i as u8, (i >> 8) as u8].repeat(16).try_into().unwrap())
        .find(|h| w.hero(expected(&w, &p.pubkey(), w.pull_value(&rnd, *h), 1).0[0]).rarity == Rarity::Five)
        .unwrap();
    w.reveal_randomness(&rnd, hash);
    let (heroes, serials, banner, pity) = expected(&w, &p.pubkey(), w.pull_value(&rnd, hash), 1);
    w.reveal(&p, &p.pubkey(), 1, &rnd).unwrap();
    let c = w.character(&character_pda(&pull_pda(&rnd), 0));
    assert_eq!((c.hero_id, c.serial, c.owner), (heroes[0], serials[0], p.pubkey()));
    assert_eq!((c.banner, c.listed, c.in_battle), (banner_pda(1), false, false));
    assert_eq!(w.hero(c.hero_id).rarity, Rarity::Five);
    assert_eq!(w.banner(1).slots(), banner.slots());
    assert_eq!(w.banner(1).pending, 0);
    let after = w.pity(1, &p.pubkey());
    assert_eq!((after.track, after.in_flight), (pity.track, None));
    assert!(w.pull_account(&rnd).revealed);
}

#[test]
fn reveal_a_ten_pull_matches_draw_many_and_keeps_serials_unique() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 10).unwrap();
    w.reveal_randomness(&rnd, [42; 32]);
    let (heroes, serials, banner, pity) = expected(&w, &p.pubkey(), w.pull_value(&rnd, [42; 32]), 10);
    assert_eq!(heroes.len(), 10);
    w.reveal(&p, &p.pubkey(), 1, &rnd).unwrap();
    for i in 0..10u8 {
        let c = w.character(&character_pda(&pull_pda(&rnd), i));
        assert_eq!((c.hero_id, c.serial, c.owner), (heroes[i as usize], serials[i as usize], p.pubkey()));
    }
    assert_eq!(w.banner(1).slots(), banner.slots());
    assert_eq!(w.banner(1).minted(), 10);
    assert_eq!(w.pity(1, &p.pubkey()).track, pity.track);
    let ranks: Vec<_> = heroes.iter().map(|h| w.hero(*h).rarity).collect();
    assert!(ranks.iter().any(|r| *r >= Rarity::Four), "a 10-pull holds a 4-star or better");
}

#[test]
fn anyone_can_reveal_and_the_puller_gets_the_heroes() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
    w.reveal_randomness(&rnd, [9; 32]);
    let bystander = w.wallet();
    w.reveal(&bystander, &p.pubkey(), 1, &rnd).unwrap();
    assert_eq!(w.character(&character_pda(&pull_pda(&rnd), 0)).owner, p.pubkey());
}

#[test]
fn reveal_names_the_real_puller() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
    w.reveal_randomness(&rnd, [9; 32]);
    let other = w.player(0);
    let theirs = w.new_randomness();
    w.pull(&other, 1, &theirs, 1).unwrap();
    let chars = [character_pda(&pull_pda(&rnd), 0)];
    assert_error(w.reveal_with(&other, &other.pubkey(), 1, &rnd, &chars), E::WrongPuller);
}

#[test]
fn reveal_waits_for_the_target_slot() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
    let target = w.pull_account(&rnd).target_slot;
    w.warp(target - w.slot());
    w.set_slot_hashes(&[(target - 1, [1; 32])]);
    assert_error(w.reveal(&p, &p.pubkey(), 1, &rnd), E::RandomnessNotReady);
}

#[test]
fn reveal_twice_fails() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.pull_and_reveal(&p, 1, 1, [5; 32]);
    let chars = [character_pda(&pull_pda(&rnd), 0)];
    assert_error(w.reveal_with(&p, &p.pubkey(), 1, &rnd, &chars), E::AlreadyRevealed);
}

#[test]
fn reveal_needs_exactly_the_pull_characters_in_order() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 10).unwrap();
    w.reveal_randomness(&rnd, [5; 32]);
    let pull = pull_pda(&rnd);
    let mut chars: Vec<_> = (0..10).map(|i| character_pda(&pull, i)).collect();
    assert_error(w.reveal_with(&p, &p.pubkey(), 1, &rnd, &chars[..9]), E::WrongCharacterAccount);
    chars.swap(0, 1);
    assert_error(w.reveal_with(&p, &p.pubkey(), 1, &rnd, &chars), E::WrongCharacterAccount);
    chars.swap(0, 1);
    chars[3] = character_pda(&pull, 99);
    assert_error(w.reveal_with(&p, &p.pubkey(), 1, &rnd, &chars), E::WrongCharacterAccount);
}

#[test]
fn a_prefunded_character_account_does_not_block_reveal() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
    w.reveal_randomness(&rnd, [5; 32]);
    let griefer = w.wallet();
    let target = character_pda(&pull_pda(&rnd), 0);
    w.svm.airdrop(&target, 890_880).unwrap();
    w.reveal(&griefer, &p.pubkey(), 1, &rnd).unwrap();
    assert_eq!(w.character(&target).owner, p.pubkey());
}

fn set_pity(w: &mut World, banner_id: u64, player: &anchor_lang::prelude::Pubkey, track: PityTrack) {
    let banner = banner_pda(banner_id);
    let (_, bump) = anchor_lang::prelude::Pubkey::find_program_address(&[b"pity", banner.as_ref(), player.as_ref()], &monomons_v4::ID);
    let pity = Pity { track, in_flight: None, bump };
    let mut data = vec![];
    anchor_lang::AccountSerialize::try_serialize(&pity, &mut data).unwrap();
    data.resize(8 + <Pity as anchor_lang::Space>::INIT_SPACE, 0);
    let lamports = w.svm.minimum_balance_for_rent_exemption(data.len());
    let account = solana_account::Account { lamports, data, owner: monomons_v4::ID, executable: false, rent_epoch: 0 };
    w.svm.set_account(pity_pda(&banner, player), account).unwrap();
}

/// The locked premium banner: 12 MONO, 1.2% 5-star, soft pity 50, hard 70, always the featured hero.
fn premium_banner() -> BannerInput {
    BannerInput {
        price: 12 * UNIT,
        accepts_soft: false,
        odds: Odds { base5_bps: 120, soft5: 50, step5_bps: 500, hard5: 70, base4_bps: 510, featured_bps: 10_000 },
        ..test_banner()
    }
}

#[test]
fn a_premium_banner_uses_its_own_odds_hard_pity_70_and_always_featured() {
    let mut w = World::with_banner();
    w.create_banner(2, premium_banner()).unwrap();
    let p = w.player(0);
    for i in 0..6u8 {
        set_pity(&mut w, 2, &p.pubkey(), PityTrack { since_five: 69, since_four: 0, guaranteed: false });
        let rnd = w.pull_and_reveal(&p, 2, 1, [i; 32]);
        let c = w.character(&character_pda(&pull_pda(&rnd), 0));
        assert_eq!(c.hero_id, FEATURED, "the 70th premium pull is always the featured 5-star (the banner stocks 6)");
        assert_eq!(w.pity(2, &p.pubkey()).track, PityTrack::default());
    }
    assert_eq!(w.mono(&p.pubkey()), GRANT - 6 * 12 * UNIT);
}

#[test]
fn create_banner_refuses_bad_odds() {
    let mut w = World::new();
    w.create_roster().unwrap();
    let bad = [
        Odds { base5_bps: 0, ..Odds::MAIN },
        Odds { soft5: 91, ..Odds::MAIN },
        Odds { featured_bps: 10_001, ..Odds::MAIN },
        Odds { base5_bps: 9_000, base4_bps: 1_001, ..Odds::MAIN },
    ];
    for odds in bad {
        assert_error(w.create_banner(1, BannerInput { odds, ..test_banner() }), E::BadOdds);
    }
}

#[test]
fn hard_pity_awards_a_five_star_on_the_ninetieth_pull() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let banner = banner_pda(1);
    let mut pity = Pity { track: PityTrack { since_five: 89, since_four: 0, guaranteed: false }, in_flight: None, bump: 0 };
    let (_, bump) = anchor_lang::prelude::Pubkey::find_program_address(&[b"pity", banner.as_ref(), p.pubkey().as_ref()], &monomons_v4::ID);
    pity.bump = bump;
    let mut data = vec![];
    anchor_lang::AccountSerialize::try_serialize(&pity, &mut data).unwrap();
    data.resize(8 + <Pity as anchor_lang::Space>::INIT_SPACE, 0);
    let lamports = w.svm.minimum_balance_for_rent_exemption(data.len());
    w.svm
        .set_account(
            pity_pda(&banner, &p.pubkey()),
            solana_account::Account { lamports, data, owner: monomons_v4::ID, executable: false, rent_epoch: 0 },
        )
        .unwrap();
    let rnd = w.pull_and_reveal(&p, 1, 1, value_for_roll(9_999));
    let c = w.character(&character_pda(&pull_pda(&rnd), 0));
    assert_eq!(w.hero(c.hero_id).rarity, Rarity::Five);
    assert_eq!(w.pity(1, &p.pubkey()).track.since_five, 0);
}

#[test]
fn reveal_frees_the_pity_for_the_next_pull() {
    let mut w = World::with_banner();
    let p = w.player(0);
    w.pull_and_reveal(&p, 1, 1, [5; 32]);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd, 1).unwrap();
}

// ---------- create_enemy ----------

#[test]
fn create_enemy_locks_its_hero() {
    let mut w = World::with_banner();
    w.create_enemy(1, 901, 30 * UNIT, Rarity::Five).unwrap();
    let e: Enemy = w.fetch(&enemy_pda(1));
    assert_eq!((e.hero_id, e.reward, e.max_rarity), (901, 30 * UNIT, Rarity::Five));
    assert!(w.hero(901).locked);
}

#[test]
fn create_enemy_checks_admin() {
    let mut w = World::with_banner();
    let mallory = w.wallet();
    assert_error(w.create_enemy_as(&mallory, 1, 901, UNIT, Rarity::Five), E::NotAdmin);
}

// ---------- PvP ----------

/// Two registered players: 103 (fast) challenges 102 (slow).
fn duel_world(wager: u64) -> (World, solana_keypair::Keypair, solana_keypair::Keypair, anchor_lang::prelude::Pubkey, anchor_lang::prelude::Pubkey) {
    let mut w = World::with_banner();
    let a = w.player(0);
    let b = w.player(0);
    let ca = w.grant_character(&a.pubkey(), 103);
    let cb = w.grant_character(&b.pubkey(), 102);
    w.create_challenge(&a, &ca, wager, None).unwrap();
    w.accept_challenge(&b, &ca, &cb).unwrap();
    (w, a, b, ca, cb)
}

#[test]
fn accept_challenge_seeds_the_duel_from_the_heroes() {
    let (w, a, _, ca, _) = duel_world(10 * UNIT);
    let b = w.battle(&battle_pda(&ca));
    assert_eq!(b.status, Status::Active);
    assert_eq!((b.duel.sides[0].hp, b.duel.sides[1].hp), (112, 175));
    assert_eq!(b.duel.to_move, 0, "103 has the higher speed and moves first");
    assert_eq!(b.challenger, a.pubkey());
    assert_eq!(w.mono(&b.challenger), GRANT - 10 * UNIT);
}

#[test]
fn accept_challenge_with_the_wrong_hero_def_is_refused() {
    let mut w = World::with_banner();
    let a = w.player(0);
    let b = w.player(0);
    let ca = w.grant_character(&a.pubkey(), 103);
    let cb = w.grant_character(&b.pubkey(), 102);
    w.create_challenge(&a, &ca, 10 * UNIT, None).unwrap();
    let battle = battle_pda(&ca);
    let accounts = monomons_v4::accounts::AcceptChallenge {
        accepter: b.pubkey(),
        config: config_pda(),
        battle,
        escrow: escrow_pda(&battle),
        challenger_char: ca,
        challenger_hero: hero_pda(101),
        character: cb,
        hero: hero_pda(102),
        accepter_mono: ata(&b.pubkey(), &mono_mint()),
        token_program: anchor_spl::token::ID,
    };
    assert_error(w.send(&b, accounts, monomons_v4::instruction::AcceptChallenge {}), E::WrongHeroDef);
}

#[test]
fn a_turn_applies_the_hero_basic_and_hands_over() {
    let (mut w, a, b, ca, _) = duel_world(10 * UNIT);
    assert_error(w.take_turn(&b, &ca, Move::Basic), E::NotYourTurn);
    w.take_turn(&a, &ca, Move::Basic).unwrap();
    let duel = w.battle(&battle_pda(&ca)).duel;
    assert_eq!(duel.sides[1].hp, 175 - 15, "28 atk against 26 def: 28 - 13");
    assert_eq!(duel.to_move, 1);
    assert_eq!(duel.sides[0].energy, GAIN_BASIC);
}

#[test]
fn skill_cooldown_energy_and_extra_turn_follow_the_kit() {
    let (mut w, a, _, ca, _) = duel_world(10 * UNIT);
    w.take_turn(&a, &ca, Move::Skill).unwrap();
    let duel = w.battle(&battle_pda(&ca)).duel;
    assert_eq!(duel.to_move, 0, "103's skill grants an extra turn");
    assert!(duel.in_extra_turn);
    assert_error(w.take_turn(&a, &ca, Move::Skill), E::SkillOnCooldown);
    assert_error(w.take_turn(&a, &ca, Move::Burst), E::NotEnoughEnergy);
    w.take_turn(&a, &ca, Move::Guard).unwrap();
    assert_eq!(w.battle(&battle_pda(&ca)).duel.to_move, 1);
}

#[test]
fn a_late_move_is_refused_and_the_stalled_side_loses_on_timeout() {
    let (mut w, a, b, ca, cb) = duel_world(10 * UNIT);
    let anyone = w.wallet();
    assert_error(w.claim_timeout(&anyone, &ca), E::NotExpired);
    w.warp(TIMEOUT + 1);
    assert_error(w.take_turn(&a, &ca, Move::Basic), E::TurnExpired);
    let supply = w.mono_supply();
    w.claim_timeout(&anyone, &ca).unwrap();
    assert_eq!(w.mono(&b.pubkey()), GRANT - 10 * UNIT + 18_400_000, "side 0 stalled, so 102's owner takes 2w minus the 8% rake");
    assert_eq!((w.season_mono(), supply - w.mono_supply()), (640_000, 960_000), "40% of the rake to the vault, 60% burned");
    assert!(!w.character(&ca).in_battle && !w.character(&cb).in_battle);
    assert!(!w.exists(&battle_pda(&ca)) && !w.exists(&escrow_pda(&battle_pda(&ca))));
}

#[test]
fn a_pvp_duel_plays_to_a_ko_and_settles() {
    let (mut w, a, b, ca, cb) = duel_world(10 * UNIT);
    let supply = w.mono_supply();
    for _ in 0..200 {
        if !w.exists(&battle_pda(&ca)) {
            break;
        }
        let to_move = w.battle(&battle_pda(&ca)).duel.to_move;
        let who = if to_move == 0 { &a } else { &b };
        w.take_turn(who, &ca, Move::Basic).unwrap();
    }
    assert!(!w.exists(&battle_pda(&ca)), "the battle settles and closes");
    let total = w.mono(&a.pubkey()) + w.mono(&b.pubkey());
    assert_eq!(total, 2 * GRANT - 1_600_000, "the wagers stay with the players except the 8% rake");
    assert_eq!(w.season_mono(), 640_000);
    assert_eq!(w.mono_supply(), supply - 960_000, "60% of the rake is burned");
    assert!(!w.character(&ca).in_battle && !w.character(&cb).in_battle);
}

/// codex H2: one unsolicited MONO base unit in a battle escrow made its close fail, which rolled back
/// cancel, settle and timeout. The surplus is swept to the season vault.
#[test]
fn a_tip_into_the_escrow_does_not_freeze_cancel_settle_or_timeout() {
    fn tip(w: &mut World, ca: &anchor_lang::prelude::Pubkey) {
        let griefer = w.player(0);
        let escrow = escrow_pda(&battle_pda(ca));
        litesvm_token::Transfer::new(&mut w.svm, &griefer, &mono_mint(), &escrow, 1).send().unwrap();
    }

    let mut w = World::with_banner();
    let a = w.player(0);
    let ca = w.grant_character(&a.pubkey(), 103);
    w.create_challenge(&a, &ca, 10 * UNIT, None).unwrap();
    tip(&mut w, &ca);
    w.cancel_challenge(&a, &ca).unwrap();
    assert_eq!((w.mono(&a.pubkey()), w.season_mono()), (GRANT, 1));

    let (mut w, a, b, ca, _) = duel_world(10 * UNIT);
    tip(&mut w, &ca);
    for _ in 0..200 {
        if !w.exists(&battle_pda(&ca)) {
            break;
        }
        let who = if w.battle(&battle_pda(&ca)).duel.to_move == 0 { &a } else { &b };
        w.take_turn(who, &ca, Move::Basic).unwrap();
    }
    assert!(!w.exists(&battle_pda(&ca)));
    assert_eq!(w.season_mono(), 640_000 + 1, "the rake share plus the swept tip");

    let (mut w, a, _, ca, _) = duel_world(10 * UNIT);
    tip(&mut w, &ca);
    w.warp(TIMEOUT + 1);
    w.claim_timeout(&a, &ca).unwrap();
    assert!(!w.exists(&battle_pda(&ca)));
    assert_eq!(w.season_mono(), 640_000 + 1);
}

/// Wagers are table stakes only, and the rake on a big table stops at the cap.
#[test]
fn wagers_are_table_stakes_and_the_rake_is_capped() {
    let mut w = World::with_banner();
    let a = w.player(300 * UNIT);
    let b = w.player(300 * UNIT);
    w.buy_mono(&a, 3_000 * UNIT).unwrap();
    w.buy_mono(&b, 3_000 * UNIT).unwrap();
    let ca = w.grant_character(&a.pubkey(), 103);
    let cb = w.grant_character(&b.pubkey(), 102);
    for bad in [0, UNIT, 11 * UNIT, 3_001 * UNIT] {
        assert_error(w.create_challenge(&a, &ca, bad, None), E::NotATableStake);
    }
    w.create_challenge(&a, &ca, 3_000 * UNIT, None).unwrap();
    w.accept_challenge(&b, &ca, &cb).unwrap();
    let supply = w.mono_supply();
    w.warp(TIMEOUT + 1);
    w.claim_timeout(&a, &ca).unwrap();
    assert_eq!(w.mono(&b.pubkey()), GRANT + 6_000 * UNIT - 150 * UNIT, "3% of 6,000 is 180, capped at 150");
    assert_eq!((w.season_mono(), supply - w.mono_supply()), (60 * UNIT, 90 * UNIT));
}

// ---------- PvE ----------

/// Enemy 1 (hero 901) pays 30 Stardust a win; the cap is `PVE_CAP` = 100 a period.
fn pve_world() -> (World, solana_keypair::Keypair, anchor_lang::prelude::Pubkey) {
    let mut w = World::with_banner();
    w.create_enemy(1, 901, 30 * UNIT, Rarity::Five).unwrap();
    let p = w.player(0);
    let c = w.grant_character(&p.pubkey(), 103);
    (w, p, c)
}

#[test]
fn start_pve_seeds_the_duel_and_moves_no_mono() {
    let (mut w, p, c) = pve_world();
    w.start_pve(&p, &c, 1).unwrap();
    let b = w.battle(&battle_pda(&c));
    assert_eq!((b.mode, b.status, b.wager), (Mode::Pve, Status::Active, 0));
    assert_eq!((b.duel.sides[0].hp, b.duel.sides[1].hp, b.duel.to_move), (112, 100, 0));
    assert_eq!(w.mono(&p.pubkey()), GRANT);
    assert!(!w.exists(&escrow_pda(&battle_pda(&c))), "PvE has no escrow");
    assert!(w.character(&c).in_battle);
}

#[test]
fn start_pve_checks_rarity_and_registration() {
    let (mut w, p, c) = pve_world();
    w.create_hero(902, test_roster().into_iter().find(|(id, _)| *id == 301).unwrap().1).unwrap();
    w.create_enemy(2, 902, UNIT, Rarity::Four).unwrap();
    assert_error(w.start_pve(&p, &c, 2), E::RarityTooHigh);
    let weak = w.grant_character(&p.pubkey(), 301);
    w.start_pve(&p, &weak, 2).unwrap();
    let stranger = w.wallet();
    let theirs = w.grant_character(&stranger.pubkey(), 301);
    assert!(w.start_pve(&stranger, &theirs, 2).is_err(), "an unregistered wallet has no Player record to credit");
}

#[test]
fn a_pve_round_applies_the_move_then_the_enemy_vrf_move() {
    let b = (0..64u8)
        .find_map(|i| {
            let (mut w, p, c) = pve_world();
            w.start_pve(&p, &c, 1).unwrap();
            w.pve_round(&p, &c, Move::Basic, [i; 32]).unwrap();
            let b = w.battle(&battle_pda(&c));
            (b.duel.sides[1].hp == 100 - (28 - 5)).then_some(b)
        })
        .expect("some round lands 103's basic against 10 def unguarded");
    assert_eq!(b.status, Status::Active);
    assert!(b.duel.turns >= 2, "the enemy answered");
    assert_eq!(b.pending_target_slot, 0);
}

#[test]
fn commit_checks_the_move_resources_and_the_player() {
    let (mut w, p, c) = pve_world();
    w.start_pve(&p, &c, 1).unwrap();
    assert_error(w.commit_pve_turn(&p, &c, Move::Burst), E::NotEnoughEnergy);
    let other = w.player(0);
    assert_error(w.commit_pve_turn(&other, &c, Move::Basic), E::NotYourTurn);
    w.commit_pve_turn(&p, &c, Move::Basic).unwrap();
    let b = w.battle(&battle_pda(&c));
    assert_eq!(b.status, Status::AwaitingRandomness);
    assert!(b.pending_target_slot > w.slot(), "the round waits on a slot nobody has seen yet");
}

#[test]
fn resolve_needs_a_commit_the_sysvar_and_the_target_slot() {
    let (mut w, p, c) = pve_world();
    w.start_pve(&p, &c, 1).unwrap();
    assert_error(w.resolve_pve_turn(&p, &c, &SLOT_HASHES), E::NotAwaitingRandomness);
    w.commit_pve_turn(&p, &c, Move::Basic).unwrap();
    let wrong = w.new_randomness();
    assert_error(w.resolve_pve_turn(&p, &c, &wrong), E::WrongRandomness);
    assert_error(w.resolve_pve_turn(&p, &c, &SLOT_HASHES), E::RandomnessNotReady);
    let target = w.battle(&battle_pda(&c)).pending_target_slot;
    w.produce_slot(target, [1; 32]);
    let anyone = w.wallet();
    w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES).unwrap();
    assert_error(w.resolve_pve_turn(&anyone, &c, &SLOT_HASHES), E::NotAwaitingRandomness);
}

fn play_pve_to_the_end(w: &mut World, p: &solana_keypair::Keypair, c: &anchor_lang::prelude::Pubkey) {
    for round in 0..60u8 {
        if !w.exists(&battle_pda(c)) {
            return;
        }
        w.pve_round(p, c, Move::Basic, [round; 32]).unwrap();
    }
    panic!("the battle never ended");
}

/// One PvE win with a fresh 103 against enemy 1. Returns the Stardust it granted.
fn win_pve(w: &mut World, p: &solana_keypair::Keypair) -> u64 {
    let before = w.player_record(&p.pubkey()).stardust;
    let c = w.grant_character(&p.pubkey(), 103);
    w.start_pve(p, &c, 1).unwrap();
    play_pve_to_the_end(w, p, &c);
    assert!(!w.character(&c).in_battle);
    w.player_record(&p.pubkey()).stardust - before
}

/// The v4-final exploit: a staked PvE win paid `reward_bps` of the wager out of the shared vault, so a
/// strong hero farmed every other player's PvE losses. PvE is now unstaked and pays capped Stardust.
#[test]
fn a_pve_win_pays_capped_stardust_and_never_moves_mono() {
    let (mut w, p, _) = pve_world();
    let supply = w.mono_supply();
    let wins: Vec<u64> = (0..5).map(|_| win_pve(&mut w, &p)).collect();
    assert_eq!(wins, vec![30 * UNIT, 30 * UNIT, 30 * UNIT, 10 * UNIT, 0], "30 a win until the 100 cap");
    assert_eq!(w.player_record(&p.pubkey()).stardust, PVE_CAP);
    assert_eq!(w.config().stardust_granted, PVE_CAP);
    assert_eq!((w.mono(&p.pubkey()), w.mono_supply(), w.season_mono()), (GRANT, supply, 0), "no MONO moves");

    let mut clock = w.svm.get_sysvar::<anchor_lang::prelude::Clock>();
    clock.unix_timestamp += monomons_v4::constants::MONTH;
    w.svm.set_sysvar(&clock);
    assert_eq!(win_pve(&mut w, &p), 30 * UNIT, "a new period resets the cap");
    assert_eq!(w.config().stardust_granted, PVE_CAP + 30 * UNIT);
}

#[test]
fn a_pve_loss_or_timeout_pays_nothing() {
    let (mut w, p, c) = pve_world();
    w.start_pve(&p, &c, 1).unwrap();
    let anyone = w.wallet();
    w.warp(TIMEOUT + 1);
    w.claim_timeout(&anyone, &c).unwrap();
    assert_eq!((w.mono(&p.pubkey()), w.player_record(&p.pubkey()).stardust, w.season_mono()), (GRANT, 0, 0));
    assert!(!w.character(&c).in_battle && !w.exists(&battle_pda(&c)));
}

// ---------- Stardust ----------

fn shift_month(w: &mut World) {
    let mut clock = w.svm.get_sysvar::<anchor_lang::prelude::Clock>();
    clock.unix_timestamp += monomons_v4::constants::MONTH;
    w.svm.set_sysvar(&clock);
}

#[test]
fn claim_missions_pays_200_stardust_once_a_period() {
    let mut w = World::with_banner();
    let p = w.player(0);
    w.claim_missions(&p).unwrap();
    assert_eq!(w.player_record(&p.pubkey()).stardust, 200 * UNIT);
    assert_error(w.claim_missions(&p), E::MissionsClaimed);
    shift_month(&mut w);
    w.claim_missions(&p).unwrap();
    assert_eq!(w.player_record(&p.pubkey()).stardust, 400 * UNIT);
    assert_eq!(w.config().stardust_granted, 400 * UNIT);
    assert_eq!(w.mono(&p.pubkey()), GRANT, "Stardust is a counter, never MONO");
}

#[test]
fn stardust_pays_for_pulls_only_on_banners_that_accept_it() {
    let mut w = World::with_banner();
    let mut premium = test_banner();
    premium.accepts_soft = false;
    w.create_banner(2, premium).unwrap();
    let p = w.player(0);
    let rnd = w.new_randomness();
    assert_error(w.pull_paying(&p, 1, &rnd, 1, Currency::Stardust), E::NotEnoughStardust);
    w.claim_missions(&p).unwrap();
    let supply = w.mono_supply();
    assert_error(w.pull_paying(&p, 2, &rnd, 1, Currency::Stardust), E::SoftNotAccepted);
    w.pull_paying(&p, 1, &rnd, 1, Currency::Stardust).unwrap();
    assert_eq!(w.player_record(&p.pubkey()).stardust, 200 * UNIT - PULL_PRICE);
    assert_eq!((w.mono(&p.pubkey()), w.mono_supply()), (GRANT, supply), "no MONO burned");
    let c = w.config();
    assert_eq!((c.stardust_granted, c.stardust_burned), (200 * UNIT, PULL_PRICE));
    assert_eq!(w.banner(1).pending, 1);
}

// ---------- cosmetics ----------

fn cosmetic_pda(id: u8) -> anchor_lang::prelude::Pubkey {
    pda(&[b"cosmetic", &[id]])
}

fn create_cosmetic(w: &mut World, signer: &solana_keypair::Keypair, id: u8, price_mono: u64, price_shards: u64) -> litesvm::types::TransactionResult {
    let accounts = monomons_v4::accounts::CreateCosmetic {
        admin: signer.pubkey(),
        config: config_pda(),
        cosmetic: cosmetic_pda(id),
        system_program: anchor_lang::system_program::ID,
    };
    w.send(signer, accounts, monomons_v4::instruction::CreateCosmetic { id, price_mono, price_shards })
}

fn buy_cosmetic(w: &mut World, p: &solana_keypair::Keypair, id: u8, with_shards: bool) -> litesvm::types::TransactionResult {
    let accounts = monomons_v4::accounts::BuyCosmetic {
        player: p.pubkey(),
        cosmetic: cosmetic_pda(id),
        player_record: player_pda(&p.pubkey()),
        wardrobe: pda(&[b"cosmetics", p.pubkey().as_ref()]),
        mono_mint: mono_mint(),
        player_mono: ata(&p.pubkey(), &mono_mint()),
        token_program: anchor_spl::token::ID,
        system_program: anchor_lang::system_program::ID,
    };
    w.send(p, accounts, monomons_v4::instruction::BuyCosmetic { with_shards })
}

#[test]
fn cosmetics_burn_mono_or_spend_shards_once_each() {
    let mut w = World::with_banner();
    let admin = w.admin.insecure_clone();
    let p = w.player(0);
    assert_error(create_cosmetic(&mut w, &p, 3, UNIT, 0), E::NotAdmin);
    create_cosmetic(&mut w, &admin, 3, 30 * UNIT, 50).unwrap();
    create_cosmetic(&mut w, &admin, 200, 0, 10).unwrap();

    let supply = w.mono_supply();
    buy_cosmetic(&mut w, &p, 3, false).unwrap();
    assert_eq!((w.mono(&p.pubkey()), w.mono_supply()), (GRANT - 30 * UNIT, supply - 30 * UNIT), "MONO is burned");
    assert_error(buy_cosmetic(&mut w, &p, 3, true), E::AlreadyOwned);
    assert_error(buy_cosmetic(&mut w, &p, 200, false), E::NotForSale);
    assert_error(buy_cosmetic(&mut w, &p, 200, true), E::NotEnoughShards);

    let key = player_pda(&p.pubkey());
    let mut rec = w.player_record(&p.pubkey());
    rec.shards = 25;
    let mut acc = w.svm.get_account(&key).unwrap();
    let mut data = vec![];
    anchor_lang::AccountSerialize::try_serialize(&rec, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    w.svm.set_account(key, acc).unwrap();
    buy_cosmetic(&mut w, &p, 200, true).unwrap();
    assert_eq!(w.player_record(&p.pubkey()).shards, 15);
    let wardrobe: Wardrobe = w.fetch(&pda(&[b"cosmetics", p.pubkey().as_ref()]));
    assert_eq!((wardrobe.owned[0], wardrobe.owned[25]), (1 << 3, 1));
}
