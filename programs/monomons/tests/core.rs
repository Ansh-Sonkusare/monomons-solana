//! One Given/When/Then test per requirement REQ-01 to REQ-40, plus three extras.
mod common;
use anchor_lang::prelude::Pubkey;
use common::*;
use litesvm_token::{
    get_spl_account,
    spl_token::state::{Account as TokenAccount, Mint},
};
use monomons::{errors::MonomonsError, state::*};
use solana_keypair::Keypair;
use solana_signer::Signer;

const NO_ODDS: [(u16, u32); 4] = [(10_000, 1), (0, 0), (0, 0), (0, 0)];

fn lamports(w: &World, key: &Pubkey) -> u64 {
    w.svm.get_account(key).map_or(0, |a| a.lamports)
}

/// Banner 1 plus a seller holding a Rare character and a buyer with 100 USDC.
fn market() -> (World, Keypair, Keypair, Pubkey) {
    let mut w = World::with_banner();
    let seller = w.player(0);
    let buyer = w.player(100 * UNIT);
    let ch = w.mint_character(&seller, 1, 8_500);
    (w, seller, buyer, ch)
}

// ---------- IX-01 initialize ----------

#[test]
fn req_01_initialize_stores_config() {
    let w = World::new();
    let c = w.config();
    assert_eq!(c.admin, w.admin.pubkey(), "admin");
    assert_eq!(c.treasury, w.treasury, "treasury");
    assert_eq!(c.usdc_mint, w.usdc, "usdc mint");
    assert_eq!(c.mono_price, MONO_PRICE, "mono price");
    assert_eq!(c.starter_grant, GRANT, "starter grant");
    assert_eq!(c.resale_fee_bps, RESALE_FEE_BPS, "resale fee");
}

#[test]
fn req_02_initialize_creates_mono_mint_and_arena_vault() {
    let w = World::new();
    let mint = get_spl_account::<Mint>(&w.svm, &mono_mint()).unwrap();
    assert_eq!(mint.decimals, 6, "MONO decimals");
    let authority: Option<Pubkey> = mint.mint_authority.into();
    assert_eq!(authority, Some(config_pda()), "mint authority is the config PDA");
    let vault = get_spl_account::<TokenAccount>(&w.svm, &arena_vault()).unwrap();
    assert_eq!(vault.mint, mono_mint(), "vault holds MONO");
    assert_eq!(vault.owner, config_pda(), "vault authority is the config PDA");
    assert_eq!(vault.amount, 0, "vault starts empty");
}

#[test]
fn req_03_second_initialize_fails_and_changes_nothing() {
    let mut w = World::new();
    assert_error(w.initialize(1, 2, 3), MonomonsError::AlreadyInitialized);
    let c = w.config();
    assert_eq!(
        (c.mono_price, c.starter_grant, c.resale_fee_bps),
        (MONO_PRICE, GRANT, RESALE_FEE_BPS),
        "config unchanged"
    );
}

#[test]
fn req_04_fee_above_2000_bps_fails() {
    let mut w = World::bare();
    assert_error(w.initialize(MONO_PRICE, GRANT, 2_001), MonomonsError::FeeTooHigh);
    assert!(!w.exists(&config_pda()), "no config created");
}

#[test]
fn req_05_fee_of_exactly_2000_bps_is_accepted() {
    let mut w = World::bare();
    w.initialize(MONO_PRICE, GRANT, 2_000).unwrap();
    assert_eq!(w.config().resale_fee_bps, 2_000);
}

// ---------- IX-02 create_banner ----------

#[test]
fn req_06_create_banner_stores_price_tiers_and_total_supply() {
    let w = World::with_banner();
    let b = w.banner(1);
    assert_eq!(b.banner_id, 1);
    assert_eq!(b.price, PULL_PRICE, "price");
    for (i, (odds, supply)) in TEST_TIERS.iter().enumerate() {
        assert_eq!((b.tiers[i].odds_bps, b.tiers[i].supply), (*odds, *supply), "tier {i}");
    }
    assert_eq!(b.total_supply, 700 + 200 + 80 + 20, "total supply is the sum of tier supplies");
}

#[test]
fn req_07_create_banner_by_non_admin_fails() {
    let mut w = World::new();
    let rando = w.wallet();
    assert_error(w.create_banner_as(&rando, 1, PULL_PRICE, TEST_TIERS), MonomonsError::NotAdmin);
    assert!(!w.exists(&banner_pda(1)), "no banner created");
}

#[test]
fn req_08_odds_below_10000_fail() {
    let mut w = World::new();
    let tiers = [(6_999, 700), (2_000, 200), (800, 80), (200, 20)];
    assert_error(w.create_banner(1, PULL_PRICE, tiers), MonomonsError::BadOdds);
    assert!(!w.exists(&banner_pda(1)), "no banner created");
}

#[test]
fn req_09_odds_above_10000_fail() {
    let mut w = World::new();
    let tiers = [(7_001, 700), (2_000, 200), (800, 80), (200, 20)];
    assert_error(w.create_banner(1, PULL_PRICE, tiers), MonomonsError::BadOdds);
    assert!(!w.exists(&banner_pda(1)), "no banner created");
}

#[test]
fn req_10_new_banner_has_nothing_minted_or_pending() {
    let w = World::with_banner();
    let b = w.banner(1);
    assert!(b.tiers.iter().all(|t| t.minted == 0), "minted is 0 on every tier");
    assert_eq!(b.pending, 0, "pending");
}

#[test]
fn req_11_existing_banner_id_cannot_be_created_again() {
    let mut w = World::with_banner();
    let other_tiers = [(5_000, 5), (3_000, 5), (1_000, 5), (1_000, 5)];
    assert!(w.create_banner(1, 99 * UNIT, other_tiers).is_err(), "duplicate id must fail");
    let b = w.banner(1);
    assert_eq!(b.price, PULL_PRICE, "original banner untouched");
    assert_eq!(b.total_supply, 1_000, "original supply untouched");
}

#[test]
fn req_12_two_banners_keep_separate_supply() {
    let mut w = World::with_banner();
    w.create_banner(2, PULL_PRICE, TEST_TIERS).unwrap();
    let p = w.player(0);
    w.mint_character(&p, 1, 100);
    assert_eq!(w.banner(1).tiers[0].minted, 1, "banner 1 minted");
    assert_eq!(w.banner(2).tiers[0].minted, 0, "banner 2 untouched");
    w.mint_character(&p, 2, 100);
    w.mint_character(&p, 2, 100);
    assert_eq!(w.banner(1).tiers[0].minted, 1, "banner 1 unchanged by banner 2 pulls");
    assert_eq!(w.banner(2).tiers[0].minted, 2, "banner 2 minted");
}

// ---------- IX-03 register, IX-04 buy_mono ----------

#[test]
fn req_13_register_creates_player_and_grants_100_mono() {
    let mut w = World::new();
    let k = w.funded_wallet(0);
    w.register(&k).unwrap();
    let p: Player = w.fetch(&player_pda(&k.pubkey()));
    assert_eq!(p.wallet, k.pubkey(), "player record");
    assert_eq!(w.mono(&k.pubkey()), 100 * UNIT, "starter grant");
    assert_eq!(w.mono_supply(), 100 * UNIT, "grant was minted");
}

#[test]
fn req_14_second_register_fails_and_grants_nothing() {
    let mut w = World::new();
    let k = w.player(0);
    assert_error(w.register(&k), MonomonsError::AlreadyRegistered);
    assert_eq!(w.mono(&k.pubkey()), GRANT, "balance unchanged");
    assert_eq!(w.mono_supply(), GRANT, "supply unchanged");
}

#[test]
fn req_15_ten_usdc_buys_50_mono_leaving_5_usdc_and_treasury_gains_5() {
    let mut w = World::new();
    let p = w.player(10 * UNIT);
    let treasury_before = w.treasury_usdc();
    w.buy_mono(&p, 50 * UNIT).unwrap();
    assert_eq!(w.mono(&p.pubkey()), GRANT + 50 * UNIT, "MONO bought");
    assert_eq!(w.usdc_of(&p.pubkey()), 5 * UNIT, "player holds 5 USDC");
    assert_eq!(w.treasury_usdc(), treasury_before + 5 * UNIT, "treasury gained 5 USDC");
}

#[test]
fn req_16_buy_mono_without_enough_usdc_fails_and_moves_nothing() {
    let mut w = World::new();
    let p = w.player(UNIT);
    assert_error(w.buy_mono(&p, 50 * UNIT), MonomonsError::NotEnoughUsdc);
    assert_eq!(w.usdc_of(&p.pubkey()), UNIT, "usdc unchanged");
    assert_eq!(w.mono(&p.pubkey()), GRANT, "mono unchanged");
    assert_eq!(w.treasury_usdc(), 0, "treasury unchanged");
}

#[test]
fn req_17_buy_mono_with_wrong_treasury_fails() {
    let mut w = World::new();
    let p = w.player(10 * UNIT);
    let attacker = w.funded_wallet(0);
    let fake = ata(&attacker.pubkey(), &w.usdc);
    assert_error(w.buy_mono_with_treasury(&p, 50 * UNIT, fake), MonomonsError::WrongTreasury);
    assert_eq!(w.usdc_of(&p.pubkey()), 10 * UNIT, "usdc unchanged");
    assert_eq!(w.mono(&p.pubkey()), GRANT, "mono unchanged");
    assert_eq!(w.token_balance(&fake), 0, "attacker got nothing");
}

// ---------- IX-05 pull ----------

#[test]
fn req_18_pull_burns_price_adds_pending_and_records_pull() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd).unwrap();
    assert_eq!(w.mono(&p.pubkey()), GRANT - PULL_PRICE, "MONO spent");
    assert_eq!(w.mono_supply(), GRANT - PULL_PRICE, "MONO burned, not moved");
    assert_eq!(w.banner(1).pending, 1, "pending");
    let pull: Pull = w.fetch(&pull_pda(&rnd));
    assert_eq!(pull.player, p.pubkey(), "pull player");
    assert_eq!(pull.banner, banner_pda(1), "pull banner");
    assert_eq!(pull.randomness, rnd, "pull randomness");
    assert!(!pull.revealed, "not revealed yet");
}

#[test]
fn req_19_pull_without_enough_mono_fails() {
    let mut w = World::new();
    w.create_banner(2, GRANT + UNIT, TEST_TIERS).unwrap();
    let p = w.player(0);
    let rnd = w.new_randomness();
    assert_error(w.pull(&p, 2, &rnd), MonomonsError::NotEnoughMono);
    assert_eq!(w.mono(&p.pubkey()), GRANT, "mono unchanged");
    assert_eq!(w.banner(2).pending, 0, "pending unchanged");
    assert!(!w.exists(&pull_pda(&rnd)), "no pull recorded");
}

#[test]
fn req_20_last_character_pending_refuses_another_players_pull() {
    let mut w = World::new();
    w.create_banner(1, PULL_PRICE, NO_ODDS).unwrap();
    let a = w.player(0);
    let b = w.player(0);
    let rnd_a = w.new_randomness();
    w.pull(&a, 1, &rnd_a).unwrap();
    let rnd_b = w.new_randomness();
    assert_error(w.pull(&b, 1, &rnd_b), MonomonsError::SoldOut);
    assert_eq!(w.mono(&b.pubkey()), GRANT, "B's MONO unchanged");
    assert_eq!(w.banner(1).pending, 1, "pending unchanged");
    assert!(!w.exists(&pull_pda(&rnd_b)), "no pull for B");
}

#[test]
fn req_21_pull_with_already_revealed_randomness_fails() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.reveal_randomness(&rnd, value_for_roll(100));
    w.warp(5);
    assert_error(w.pull(&p, 1, &rnd), MonomonsError::RandomnessAlreadyRevealed);
    assert_eq!(w.mono(&p.pubkey()), GRANT, "mono unchanged");
    assert_eq!(w.banner(1).pending, 0, "pending unchanged");
}

#[test]
fn req_22_one_randomness_account_gives_exactly_one_pull() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd).unwrap();
    assert!(w.pull(&p, 1, &rnd).is_err(), "second pull on the same randomness must fail");
    assert_eq!(w.banner(1).pending, 1, "only one pull pending");
    assert_eq!(w.mono(&p.pubkey()), GRANT - PULL_PRICE, "charged once");
}

// ---------- IX-06 reveal ----------

#[test]
fn req_23_reveal_lands_rare_at_85pct() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let ch = w.mint_character(&p, 1, 8_500);
    let c = w.character(&ch);
    assert_eq!(c.tier, 1, "Rare");
    assert_eq!(c.owner, p.pubkey(), "owner");
    let b = w.banner(1);
    assert_eq!((b.tiers[1].minted, b.pending), (1, 0), "rare minted, pending cleared");
    assert_eq!(b.tiers[0].minted + b.tiers[2].minted + b.tiers[3].minted, 0, "other tiers untouched");
}

#[test]
fn req_24_sold_out_legendary_roll_gives_epic() {
    let mut w = World::new();
    w.create_banner(1, PULL_PRICE, [(7_000, 5), (2_000, 5), (800, 5), (200, 1)]).unwrap();
    let p = w.player(0);
    let first = w.mint_character(&p, 1, 9_900);
    assert_eq!(w.character(&first).tier, 3, "first legendary roll is Legendary");
    let second = w.mint_character(&p, 1, 9_900);
    assert_eq!(w.character(&second).tier, 2, "sold-out Legendary falls to Epic");
    let b = w.banner(1);
    assert_eq!((b.tiers[3].minted, b.tiers[2].minted), (1, 1), "Legendary not over-minted");
}

#[test]
fn req_25_other_wallet_reveals_and_puller_owns_character() {
    let mut w = World::with_banner();
    let a = w.player(0);
    let b = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&a, 1, &rnd).unwrap();
    w.reveal_randomness(&rnd, value_for_roll(100));
    w.reveal(&b, &a.pubkey(), 1, &rnd).unwrap();
    let ch = character_pda(&pull_pda(&rnd));
    assert_eq!(w.character(&ch).owner, a.pubkey(), "A owns the character");
    assert_eq!(w.mono(&b.pubkey()), GRANT, "B paid nothing");
}

#[test]
fn req_26_reveal_in_the_pull_slot_is_refused() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd).unwrap();
    assert_error(w.reveal(&p, &p.pubkey(), 1, &rnd), MonomonsError::RandomnessNotReady);
    assert_eq!(w.banner(1).pending, 1, "still pending");
    assert!(!w.exists(&character_pda(&pull_pda(&rnd))), "no character");
}

#[test]
fn req_27_revealed_pull_cannot_be_revealed_again() {
    let mut w = World::with_banner();
    let p = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&p, 1, &rnd).unwrap();
    w.reveal_randomness(&rnd, value_for_roll(100));
    w.reveal(&p, &p.pubkey(), 1, &rnd).unwrap();
    assert_error(w.reveal(&p, &p.pubkey(), 1, &rnd), MonomonsError::AlreadyRevealed);
    let b = w.banner(1);
    assert_eq!((b.tiers[0].minted, b.pending), (1, 0), "supply accounting unchanged");
}

// ---------- IX-07 list, IX-08 cancel, IX-09 buy ----------

#[test]
fn req_28_list_creates_listing_and_marks_character_listed() {
    let (mut w, seller, _, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    let l: Listing = w.fetch(&listing_pda(&ch));
    assert_eq!((l.seller, l.price), (seller.pubkey(), 40 * UNIT), "listing");
    assert!(w.character(&ch).listed, "character listed");
}

#[test]
fn req_29_list_by_non_owner_fails() {
    let (mut w, _, buyer, ch) = market();
    assert_error(w.list(&buyer, &ch, 40 * UNIT), MonomonsError::NotOwner);
    assert!(!w.exists(&listing_pda(&ch)), "no listing");
    assert!(!w.character(&ch).listed, "still unlisted");
}

#[test]
fn req_30_listing_a_listed_character_fails() {
    let (mut w, seller, _, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    assert_error(w.list(&seller, &ch, 50 * UNIT), MonomonsError::AlreadyListed);
    assert_eq!(w.fetch::<Listing>(&listing_pda(&ch)).price, 40 * UNIT, "price unchanged");
}

#[test]
fn req_31_listing_at_zero_price_fails() {
    let (mut w, seller, _, ch) = market();
    assert_error(w.list(&seller, &ch, 0), MonomonsError::ZeroPrice);
    assert!(!w.exists(&listing_pda(&ch)), "no listing");
    assert!(!w.character(&ch).listed, "still unlisted");
}

#[test]
fn req_32_cancel_closes_listing_refunds_rent_and_unlists() {
    let (mut w, seller, _, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    let rent = lamports(&w, &listing_pda(&ch));
    let before = lamports(&w, &seller.pubkey());
    w.cancel(&seller, &ch).unwrap();
    assert!(!w.exists(&listing_pda(&ch)), "listing closed");
    assert!(!w.character(&ch).listed, "character unlisted");
    let after = lamports(&w, &seller.pubkey());
    assert!(rent > 0, "listing held rent");
    assert!(after + 10_000 >= before + rent && after > before, "rent {rent} refunded: {before} -> {after}");
}

#[test]
fn req_33_cancel_by_non_seller_fails() {
    let (mut w, seller, buyer, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    assert_error(w.cancel(&buyer, &ch), MonomonsError::NotSeller);
    assert!(w.exists(&listing_pda(&ch)), "listing still open");
    assert!(w.character(&ch).listed, "character still listed");
}

#[test]
fn req_34_on_a_40_usdc_sale_seller_gains_38() {
    let (mut w, seller, buyer, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    let before = w.usdc_of(&seller.pubkey());
    w.buy(&buyer, &ch, &seller.pubkey(), 40 * UNIT).unwrap();
    assert_eq!(w.usdc_of(&seller.pubkey()), before + 38 * UNIT, "seller gains 38 USDC");
}

#[test]
fn req_35_on_a_40_usdc_sale_treasury_gains_2() {
    let (mut w, seller, buyer, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    let before = w.treasury_usdc();
    w.buy(&buyer, &ch, &seller.pubkey(), 40 * UNIT).unwrap();
    assert_eq!(w.treasury_usdc(), before + 2 * UNIT, "treasury gains 2 USDC");
    assert_eq!(w.usdc_of(&buyer.pubkey()), 60 * UNIT, "buyer paid 40 USDC");
}

#[test]
fn req_36_buy_transfers_ownership_unlists_and_closes_listing() {
    let (mut w, seller, buyer, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    w.buy(&buyer, &ch, &seller.pubkey(), 40 * UNIT).unwrap();
    let c = w.character(&ch);
    assert_eq!(c.owner, buyer.pubkey(), "buyer owns it");
    assert!(!c.listed, "unlisted");
    assert!(!w.exists(&listing_pda(&ch)), "listing closed");
}

#[test]

fn req_37_buying_your_own_listing_fails() {
    let (mut w, seller, _, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    assert_error(w.buy(&seller, &ch, &seller.pubkey(), 40 * UNIT), MonomonsError::BuyingOwnListing);
    assert_eq!(w.character(&ch).owner, seller.pubkey(), "owner unchanged");
    assert!(w.exists(&listing_pda(&ch)), "listing still open");
}

#[test]
fn req_38_price_changed_listing_refuses_buy_expecting_old_price() {
    let (mut w, seller, buyer, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    w.cancel(&seller, &ch).unwrap();
    w.list(&seller, &ch, 60 * UNIT).unwrap();
    let (buyer_before, seller_before, treasury_before) =
        (w.usdc_of(&buyer.pubkey()), w.usdc_of(&seller.pubkey()), w.treasury_usdc());
    assert_error(w.buy(&buyer, &ch, &seller.pubkey(), 40 * UNIT), MonomonsError::PriceChanged);
    assert_eq!(w.usdc_of(&buyer.pubkey()), buyer_before, "buyer USDC unchanged");
    assert_eq!(w.usdc_of(&seller.pubkey()), seller_before, "seller USDC unchanged");
    assert_eq!(w.treasury_usdc(), treasury_before, "treasury unchanged");
    assert_eq!(w.character(&ch).owner, seller.pubkey(), "owner unchanged");
}

#[test]
fn req_39_buying_an_unlisted_character_fails() {
    let (mut w, seller, buyer, ch) = market();
    assert_error(w.buy(&buyer, &ch, &seller.pubkey(), 40 * UNIT), MonomonsError::NotListed);
    assert_eq!(w.usdc_of(&buyer.pubkey()), 100 * UNIT, "buyer USDC unchanged");
    assert_eq!(w.character(&ch).owner, seller.pubkey(), "owner unchanged");
}

#[test]
fn req_40_buy_with_fake_treasury_fails() {
    let (mut w, seller, buyer, ch) = market();
    w.list(&seller, &ch, 40 * UNIT).unwrap();
    let attacker = w.funded_wallet(0);
    let fake = ata(&attacker.pubkey(), &w.usdc);
    assert_error(
        w.buy_with_treasury(&buyer, &ch, &seller.pubkey(), 40 * UNIT, fake),
        MonomonsError::WrongTreasury,
    );
    assert_eq!(w.usdc_of(&buyer.pubkey()), 100 * UNIT, "buyer USDC unchanged");
    assert_eq!(w.token_balance(&fake), 0, "attacker got nothing");
    assert_eq!(w.character(&ch).owner, seller.pubkey(), "owner unchanged");
    assert!(w.exists(&listing_pda(&ch)), "listing still open");
}

// ---------- extras ----------

#[test]
fn extra_reveal_with_wrong_puller_fails() {
    let mut w = World::with_banner();
    let a = w.player(0);
    let b = w.player(0);
    let rnd = w.new_randomness();
    w.pull(&a, 1, &rnd).unwrap();
    w.reveal_randomness(&rnd, value_for_roll(100));
    assert_error(w.reveal(&b, &b.pubkey(), 1, &rnd), MonomonsError::WrongPuller);
    assert_eq!(w.banner(1).pending, 1, "still pending");
    assert!(!w.exists(&character_pda(&pull_pda(&rnd))), "no character minted");
    assert!(!w.fetch::<Pull>(&pull_pda(&rnd)).revealed, "pull not revealed");
}

#[test]
fn extra_sold_out_tier_with_no_lower_stock_falls_to_nearest_higher() {
    let mut w = World::new();
    w.create_banner(1, PULL_PRICE, [(7_000, 1), (2_000, 5), (800, 5), (200, 5)]).unwrap();
    let p = w.player(0);
    let first = w.mint_character(&p, 1, 100);
    assert_eq!(w.character(&first).tier, 0, "first Common roll is Common");
    let second = w.mint_character(&p, 1, 100);
    assert_eq!(w.character(&second).tier, 1, "sold-out Common falls to Rare");
    let b = w.banner(1);
    assert_eq!((b.tiers[0].minted, b.tiers[1].minted), (1, 1), "Common not over-minted");
}

#[test]
fn extra_list_of_character_in_battle_fails() {
    let mut w = World::with_banner();
    let a = w.player(0);
    let ch = w.mint_character(&a, 1, 100);
    w.create_challenge(&a, &ch, UNIT, None).unwrap();
    assert!(w.character(&ch).in_battle, "character locked");
    assert_error(w.list(&a, &ch, 40 * UNIT), MonomonsError::AlreadyInBattle);
    assert!(!w.exists(&listing_pda(&ch)), "no listing");
    assert!(!w.character(&ch).listed, "still unlisted");
}
