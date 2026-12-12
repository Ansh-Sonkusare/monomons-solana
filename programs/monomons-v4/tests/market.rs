//! LiteSVM tests for the MONO marketplace: 5% fee in MONO to the season vault, USDC untouched.
mod common;

use anchor_lang::prelude::Pubkey;
use common::*;
use monomons_v4::errors::MonomonsError as E;
use monomons_v4::types::Currency;
use solana_keypair::Keypair;
use solana_signer::Signer;

const HERO: u16 = 301;

fn world() -> (World, Keypair, Keypair, Pubkey) {
    let mut w = World::with_banner();
    let seller = w.player(0);
    let buyer = w.player(0);
    let c = w.grant_character(&seller.pubkey(), HERO);
    (w, seller, buyer, c)
}

#[test]
fn a_sale_pays_the_seller_in_mono_less_the_fee_and_moves_the_character() {
    let (mut w, seller, buyer, c) = world();
    let price = 40 * UNIT;
    w.list(&seller, &c, price).unwrap();
    assert!(w.character(&c).listed);
    let supply = w.mono_supply();
    let (s0, b0, t0, usdc_t) = (w.mono(&seller.pubkey()), w.mono(&buyer.pubkey()), w.season_mono(), w.treasury_usdc());
    w.buy(&buyer, &c, &seller.pubkey(), price).unwrap();
    assert_eq!(w.mono(&seller.pubkey()), s0 + 38 * UNIT);
    assert_eq!(w.season_mono(), t0 + 2 * UNIT, "the 5% fee lands in the season vault");
    assert_eq!(w.mono(&w.admin.pubkey()), 0, "the admin takes no MONO");
    assert_eq!(w.mono(&buyer.pubkey()), b0 - price);
    assert_eq!(w.mono_supply(), supply, "trades neither mint nor burn");
    assert_eq!(w.treasury_usdc(), usdc_t, "no USDC moves in a sale");
    let ch = w.character(&c);
    assert_eq!((ch.owner, ch.listed), (buyer.pubkey(), false));
    assert!(!w.exists(&listing_pda(&c)));
}

#[test]
fn the_fee_rounds_down() {
    let (mut w, seller, buyer, c) = world();
    w.list(&seller, &c, 19).unwrap(); // 19 * 5% = 0.95 -> 0
    let t0 = w.season_mono();
    let s0 = w.mono(&seller.pubkey());
    w.buy(&buyer, &c, &seller.pubkey(), 19).unwrap();
    assert_eq!((w.season_mono() - t0, w.mono(&seller.pubkey()) - s0), (0, 19));
}

#[test]
fn list_and_cancel_refusals() {
    let (mut w, seller, buyer, c) = world();
    assert_error(w.list(&seller, &c, 0), E::ZeroPrice);
    assert_error(w.list(&buyer, &c, 5), E::NotOwner);
    w.list(&seller, &c, 5).unwrap();
    assert_error(w.list(&seller, &c, 5), E::AlreadyListed);
    assert_error(w.cancel(&buyer, &c), E::NotSeller);
    w.cancel(&seller, &c).unwrap();
    assert!(!w.character(&c).listed && !w.exists(&listing_pda(&c)));
    w.edit_character(&c, |x| x.in_battle = true);
    assert_error(w.list(&seller, &c, 5), E::AlreadyInBattle);
    w.edit_character(&c, |x| {
        x.in_battle = false;
        x.loaner = true;
    });
    assert_error(w.list(&seller, &c, 5), E::LoanerLocked);
}

#[test]
fn buy_refusals() {
    let (mut w, seller, buyer, c) = world();
    assert_error(w.buy(&buyer, &c, &seller.pubkey(), 10 * UNIT), E::NotListed);
    w.list(&seller, &c, 10 * UNIT).unwrap();
    assert_error(w.buy(&buyer, &c, &seller.pubkey(), 9 * UNIT), E::PriceChanged);
    assert_error(w.buy(&seller, &c, &seller.pubkey(), 10 * UNIT), E::BuyingOwnListing);
    let other = w.player(0);
    assert_error(w.buy(&buyer, &c, &other.pubkey(), 10 * UNIT), E::NotSeller);
    let wrong_fee = ata(&buyer.pubkey(), &mono_mint());
    assert!(w.buy_with_vault(&buyer, &c, &seller.pubkey(), 10 * UNIT, wrong_fee).is_err(), "the fee only goes to the season vault");
    let (b0, s0) = (w.mono(&buyer.pubkey()), w.mono(&seller.pubkey()));
    let buyers_own = ata(&buyer.pubkey(), &mono_mint());
    assert!(
        w.buy_paying(&buyer, &c, &seller.pubkey(), 10 * UNIT, season_vault(), buyers_own).is_err(),
        "the seller's share only goes to a token account the listing's seller owns"
    );
    assert_eq!((w.mono(&buyer.pubkey()), w.mono(&seller.pubkey())), (b0, s0), "a refused buy moves no MONO");
    let poor = w.wallet();
    w.register(&poor).unwrap();
    w.buy(&buyer, &c, &seller.pubkey(), 10 * UNIT).unwrap();
    w.list(&buyer, &c, 500 * UNIT).unwrap();
    assert_error(w.buy(&poor, &c, &buyer.pubkey(), 500 * UNIT), E::NotEnoughMono);
}

#[test]
fn the_admin_can_trade_as_buyer_or_seller() {
    let (mut w, seller, _, c) = world();
    let admin = w.admin.insecure_clone();
    w.register(&admin).unwrap();
    w.list(&seller, &c, 10 * UNIT).unwrap();
    let supply = w.mono_supply();
    w.buy(&admin, &c, &seller.pubkey(), 10 * UNIT).unwrap();
    assert_eq!(w.mono(&seller.pubkey()), GRANT + 95 * UNIT / 10);
    assert_eq!(w.mono_supply(), supply);
    w.list(&admin, &c, 10 * UNIT).unwrap();
    let buyer = w.player(0);
    let supply = w.mono_supply();
    w.buy(&buyer, &c, &admin.pubkey(), 10 * UNIT).unwrap();
    assert_eq!(w.mono_supply(), supply);
}

#[test]
fn fee_above_the_cap_is_refused_at_initialize() {
    let mut w = World::bare();
    assert_error(w.initialize(MONO_PRICE, GRANT, 2_001), E::FeeTooHigh);
    w.initialize(MONO_PRICE, GRANT, 2_000).unwrap();
}

fn shift_month(w: &mut World) {
    let mut clock = w.svm.get_sysvar::<anchor_lang::prelude::Clock>();
    clock.unix_timestamp += monomons_v4::constants::MONTH;
    w.svm.set_sysvar(&clock);
}

/// Random list/cancel/buy, buy_mono, MONO and Stardust pulls, missions, and staked PvP duels. After every
/// step: MONO supply = grants + bought - burned, every MONO sits in a known account, USDC only moves into
/// the treasury through buy_mono, and Stardust granted - burned = Stardust held, matching the ledger.
#[test]
fn fuzz_mono_supply_usdc_and_stardust_invariants() {
    let mut w = World::with_banner();
    let mut banner = test_banner();
    banner.end_ts = T0 + 10_000 * DAY;
    banner.slots.iter_mut().for_each(|s| s.supply *= 10);
    w.create_banner(2, banner).unwrap();
    let players: Vec<Keypair> = (0..4).map(|_| w.player(50_000_000)).collect();
    let chars: Vec<Pubkey> = (0..4).map(|i| w.grant_character(&players[i].pubkey(), HERO)).collect();
    let fighters: Vec<Pubkey> = (0..4).map(|i| w.grant_character(&players[i].pubkey(), 103)).collect();
    let usdc_total = |w: &World| players.iter().map(|p| w.usdc_of(&p.pubkey())).sum::<u64>() + w.treasury_usdc();
    let (usdc0, mut seed) = (usdc_total(&w), 0x9E37_79B9_7F4A_7C15u64);
    let (mut bought, mut burned, mut sd_granted, mut sd_burned) = (0u64, 0u64, 0u64, 0u64);
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut listed: Vec<Option<(usize, u64)>> = vec![None; 4];
    let mut counts = [0u32; 8];
    for step in 0..400u32 {
        let ci = rnd(4) as usize;
        let c = chars[ci];
        let owner = (0..4).find(|&i| w.character(&c).owner == players[i].pubkey()).unwrap();
        let actor = rnd(4) as usize;
        let t0 = w.treasury_usdc();
        let op = rnd(8) as usize;
        let ok = match op {
            0 => {
                let price = 1 + rnd(30 * UNIT);
                let ok = w.list(&players[owner], &c, price).is_ok();
                if ok {
                    listed[ci] = Some((owner, price));
                }
                ok
            }
            1 => {
                let ok = w.cancel(&players[owner], &c).is_ok();
                if ok {
                    listed[ci] = None;
                }
                ok
            }
            2 => {
                let price = listed[ci].map_or(1, |l| l.1);
                let can = listed[ci].is_some() && actor != owner && w.mono(&players[actor].pubkey()) >= price;
                let ok = w.buy(&players[actor], &c, &players[owner].pubkey(), price).is_ok();
                assert_eq!(ok, can, "buy succeeds exactly when listed, not own, and affordable");
                if ok {
                    listed[ci] = None;
                }
                ok
            }
            3 => {
                let amount = (1 + rnd(20)) * UNIT;
                let ok = w.buy_mono(&players[actor], amount).is_ok();
                if ok {
                    bought += amount;
                    assert_eq!(w.treasury_usdc(), t0 + amount * MONO_PRICE / UNIT);
                }
                ok
            }
            4 | 5 => {
                let pay = if op == 4 { Currency::Mono } else { Currency::Stardust };
                let rec = w.player_record(&players[actor].pubkey());
                let can = match pay {
                    Currency::Mono => w.mono(&players[actor].pubkey()) >= PULL_PRICE,
                    Currency::Stardust => rec.stardust >= PULL_PRICE,
                };
                let rand = w.new_randomness();
                let ok = w.pull_paying(&players[actor], 2, &rand, 1, pay).is_ok();
                assert_eq!(ok, can, "a pull succeeds exactly when affordable in its currency");
                if ok {
                    match pay {
                        Currency::Mono => burned += PULL_PRICE,
                        Currency::Stardust => sd_burned += PULL_PRICE,
                    }
                    w.reveal_randomness(&rand, [step as u8; 32]);
                    let p = players[actor].insecure_clone();
                    w.reveal(&p, &p.pubkey(), 2, &rand).unwrap();
                }
                ok
            }
            6 => {
                if rnd(3) == 0 {
                    shift_month(&mut w);
                }
                let ok = w.claim_missions(&players[actor]).is_ok();
                if ok {
                    sd_granted += 200 * UNIT;
                }
                ok
            }
            _ => {
                let foe = (actor + 1 + rnd(3) as usize) % 4;
                let stake = 10 * UNIT;
                let ok = w.mono(&players[actor].pubkey()) >= stake
                    && w.mono(&players[foe].pubkey()) >= stake
                    && w.create_challenge(&players[actor], &fighters[actor], stake, None).is_ok();
                if ok {
                    w.accept_challenge(&players[foe], &fighters[actor], &fighters[foe]).unwrap();
                    w.warp(TIMEOUT + 1);
                    let anyone = players[0].insecure_clone();
                    w.claim_timeout(&anyone, &fighters[actor]).unwrap();
                    burned += 960_000;
                }
                ok
            }
        };
        counts[op] += u32::from(ok);
        if op != 3 {
            assert_eq!(w.treasury_usdc(), t0, "only buy_mono pays the treasury");
        }
        assert_eq!(w.mono_supply(), 4 * GRANT + bought - burned, "supply = grants + bought - burned");
        assert_eq!(usdc_total(&w), usdc0, "USDC only moves between players and the treasury");
        let held: u64 = players.iter().map(|p| w.mono(&p.pubkey())).sum::<u64>() + w.season_mono();
        assert_eq!(held, w.mono_supply(), "every MONO sits in a known account");
        let cfg = w.config();
        let sd_held: u64 = players.iter().map(|p| w.player_record(&p.pubkey()).stardust).sum();
        assert_eq!((cfg.stardust_granted, cfg.stardust_burned), (sd_granted, sd_burned), "the Stardust ledger");
        assert_eq!(sd_granted - sd_burned, sd_held, "Stardust granted - burned = held");
    }
    assert!(counts.iter().all(|&n| n > 0), "every operation succeeded at least once: {counts:?}");
}

/// opus H1: free wallets claimed missions Stardust, pulled the banner with it and sold the copies for
/// MONO, so per-wallet caps capped nothing and the fixed banner stock drained for 0 MONO burned.
/// Stardust-minted copies are soulbound; a MONO pull's copies still sell.
#[test]
fn sybil_stardust_pulls_mint_soulbound_copies_that_cannot_be_listed() {
    let mut w = World::with_banner();
    for i in 0..5u8 {
        let s = w.player(0);
        let grant = w.mono(&s.pubkey());
        w.claim_missions(&s).unwrap();
        let rnd = w.new_randomness();
        w.pull_paying(&s, 1, &rnd, 10, Currency::Stardust).unwrap();
        w.reveal_randomness(&rnd, [i + 1; 32]);
        w.reveal(&s.insecure_clone(), &s.pubkey(), 1, &rnd).unwrap();
        assert_eq!(w.mono(&s.pubkey()), grant, "no MONO spent on the 10-pull");
        for n in 0..10 {
            let c = character_pda(&pull_pda(&rnd), n);
            assert!(w.character(&c).soulbound);
            assert_error(w.list(&s, &c, 10 * UNIT), E::Soulbound);
        }
    }

    let payer = w.player(0);
    let rnd = w.new_randomness();
    w.pull_paying(&payer, 1, &rnd, 1, Currency::Mono).unwrap();
    w.reveal_randomness(&rnd, [9; 32]);
    w.reveal(&payer.insecure_clone(), &payer.pubkey(), 1, &rnd).unwrap();
    let c = character_pda(&pull_pda(&rnd), 0);
    assert!(!w.character(&c).soulbound);
    w.list(&payer, &c, 10 * UNIT).unwrap();
}
