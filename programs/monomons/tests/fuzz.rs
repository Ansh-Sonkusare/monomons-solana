mod common;
use anchor_lang::{error::ERROR_CODE_OFFSET, prelude::Pubkey};
use common::*;
use litesvm::types::TransactionResult;
use monomons::errors::MonomonsError;
use solana_keypair::Keypair;
use solana_signer::Signer;

const STEPS: usize = 500;

/// splitmix64: tiny, deterministic, good enough to drive the fuzzer.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn value(&mut self) -> [u8; 32] {
        let mut v = [0u8; 32];
        for chunk in v.chunks_mut(8) {
            chunk.copy_from_slice(&self.next().to_le_bytes());
        }
        v
    }
}

fn ok(res: TransactionResult, ctx: &str) {
    if let Err(e) = res {
        panic!("{ctx}: expected success, got {:?}\n{}", e.err, e.meta.logs.join("\n"));
    }
}

fn refused(res: TransactionResult, err: MonomonsError, ctx: &str) {
    let code = ERROR_CODE_OFFSET + err as u32;
    match res {
        Ok(_) => panic!("{ctx}: expected {err:?} ({code}), but the transaction succeeded"),
        Err(e) => assert!(
            format!("{:?}", e.err).contains(&format!("Custom({code})")),
            "{ctx}: expected {err:?} ({code}), got {:?}\n{}",
            e.err,
            e.meta.logs.join("\n")
        ),
    }
}

fn refused_any(res: TransactionResult, ctx: &str) {
    assert!(res.is_err(), "{ctx}: expected the transaction to be refused, but it succeeded");
}

fn players_with(w: &mut World, n: usize, usdc: u64) -> Vec<Keypair> {
    (0..n).map(|_| w.player(usdc)).collect()
}

// ---------- REQ-41 ----------

fn check_tier_supply(w: &World, ctx: &str) {
    let b = w.banner(1);
    for (i, t) in b.tiers.iter().enumerate() {
        assert!(t.minted <= t.supply, "{ctx}: tier {i} minted {} > supply {}", t.minted, t.supply);
    }
    assert_eq!(b.tiers.map(|t| t.supply), [5, 3, 1, 1], "{ctx}: supply changed");
}

#[test]
fn req_41_tier_minted_never_exceeds_supply() {
    const SEED: u64 = 0x41;
    let mut rng = Rng(SEED);
    let mut w = World::new();
    w.create_banner(1, PULL_PRICE, [(7_000, 5), (2_000, 3), (800, 1), (200, 1)]).unwrap();
    let players = players_with(&mut w, 10, 1_000 * UNIT);
    for p in &players {
        w.buy_mono(p, 100 * UNIT).unwrap();
    }
    let mut pending: Vec<(usize, Pubkey)> = vec![];
    let mut done: Vec<(usize, Pubkey)> = vec![];
    let mut sold_out_refusals = 0;

    for step in 0..STEPS {
        let roll = rng.below(100);
        let ctx = format!("REQ-41 seed={SEED:#x} step={step} roll={roll}");
        if roll < 55 {
            let i = rng.below(players.len());
            let rnd = w.new_randomness();
            let b = w.banner(1);
            let full = b.minted() + b.pending >= 10;
            let res = w.pull(&players[i], 1, &rnd);
            if full {
                refused(res, MonomonsError::SoldOut, &format!("{ctx} pull by {i} on a full banner"));
                sold_out_refusals += 1;
            } else {
                ok(res, &format!("{ctx} pull by {i}"));
                pending.push((i, rnd));
            }
        } else if roll < 85 {
            if !pending.is_empty() {
                let (i, rnd) = pending.swap_remove(rng.below(pending.len()));
                let value = rng.value();
                w.reveal_randomness(&rnd, value);
                let revealer = rng.below(players.len());
                ok(w.reveal(&players[revealer], &players[i].pubkey(), 1, &rnd), &format!("{ctx} reveal by {revealer}"));
                done.push((i, rnd));
            }
        } else if !done.is_empty() {
            let (i, rnd) = done[rng.below(done.len())];
            let other = (i + 1 + rng.below(players.len() - 1)) % players.len();
            if rng.below(2) == 0 {
                refused(w.reveal(&players[i], &players[i].pubkey(), 1, &rnd), MonomonsError::AlreadyRevealed, &format!("{ctx} second reveal"));
            } else {
                refused(w.reveal(&players[i], &players[other].pubkey(), 1, &rnd), MonomonsError::WrongPuller, &format!("{ctx} wrong puller"));
            }
        }
        check_tier_supply(&w, &ctx);
    }

    for (i, rnd) in pending {
        let value = rng.value();
        w.reveal_randomness(&rnd, value);
        ok(w.reveal(&players[i], &players[i].pubkey(), 1, &rnd), "REQ-41 final reveal");
        check_tier_supply(&w, "REQ-41 final reveal");
    }
    let b = w.banner(1);
    assert_eq!((b.minted(), b.pending), (10, 0), "REQ-41: banner should end sold out");
    assert!(sold_out_refusals > 0, "REQ-41: the run never hit SoldOut");
}

// ---------- REQ-42 ----------

#[test]
fn req_42_minted_plus_pending_never_exceeds_total_supply() {
    const SEED: u64 = 0x42;
    let mut rng = Rng(SEED);
    let mut w = World::new();
    w.create_banner(1, PULL_PRICE, [(7_000, 5), (2_000, 3), (800, 1), (200, 1)]).unwrap();
    let players = players_with(&mut w, 6, 1_000 * UNIT);
    for p in &players {
        w.buy_mono(p, 100 * UNIT).unwrap();
    }
    // Every fourth successful pull is never revealed.
    let mut pending: Vec<(usize, Pubkey)> = vec![];
    let mut never: Vec<(usize, Pubkey)> = vec![];
    let mut succeeded: u32 = 0;
    let mut revealed: u32 = 0;

    for step in 0..STEPS {
        let roll = rng.below(100);
        let ctx = format!("REQ-42 seed={SEED:#x} step={step} roll={roll}");
        if roll < 50 {
            let i = rng.below(players.len());
            let rnd = w.new_randomness();
            let b = w.banner(1);
            let full = b.minted() + b.pending >= b.total_supply;
            let res = w.pull(&players[i], 1, &rnd);
            if full {
                refused(res, MonomonsError::SoldOut, &format!("{ctx} pull on a full banner"));
            } else {
                ok(res, &format!("{ctx} pull by {i}"));
                if succeeded % 4 == 3 {
                    never.push((i, rnd));
                } else {
                    pending.push((i, rnd));
                }
                succeeded += 1;
            }
        } else if !pending.is_empty() {
            let (i, rnd) = pending.swap_remove(rng.below(pending.len()));
            let value = rng.value();
            w.reveal_randomness(&rnd, value);
            let revealer = rng.below(players.len());
            ok(w.reveal(&players[revealer], &players[i].pubkey(), 1, &rnd), &format!("{ctx} reveal by {revealer}"));
            revealed += 1;
        }
        let b = w.banner(1);
        assert!(b.minted() + b.pending <= b.total_supply, "{ctx}: minted {} + pending {} > total {}", b.minted(), b.pending, b.total_supply);
        assert_eq!(b.minted(), revealed, "{ctx}: minted != reveals that succeeded");
        assert_eq!(b.minted() + b.pending, succeeded, "{ctx}: minted + pending != pulls that succeeded");
    }
    assert!(!never.is_empty(), "REQ-42: no pull was left unrevealed");
    assert_eq!(succeeded, 10, "REQ-42: the run never filled the banner");
}

// ---------- REQ-43 ----------

struct Market {
    chars: Vec<Pubkey>,
    owner: Vec<usize>,
    listing: Vec<Option<(usize, u64)>>,
}

impl Market {
    fn add(&mut self, c: Pubkey, owner: usize) {
        self.chars.push(c);
        self.owner.push(owner);
        self.listing.push(None);
    }
    fn check(&self, w: &World, wallets: &[Keypair], ctx: &str) {
        for (k, c) in self.chars.iter().enumerate() {
            let on_chain = w.character(c);
            assert_eq!(on_chain.owner, wallets[self.owner[k]].pubkey(), "{ctx}: owner of character {k} changed without a buy");
            assert_eq!(on_chain.listed, self.listing[k].is_some(), "{ctx}: listed flag of character {k}");
            assert_eq!(w.exists(&listing_pda(c)), self.listing[k].is_some(), "{ctx}: listing account of character {k}");
        }
    }
}

#[test]
fn req_43_owner_changes_only_through_a_successful_buy() {
    const SEED: u64 = 0x43;
    let mut rng = Rng(SEED);
    let mut w = World::with_banner();
    let wallets = players_with(&mut w, 5, 100_000 * UNIT);
    for p in &wallets {
        w.buy_mono(p, 500 * UNIT).unwrap();
    }
    let mut m = Market { chars: vec![], owner: vec![], listing: vec![] };
    for i in 0..5 {
        let c = w.mint_character_with(&wallets[i], 1, rng.value());
        m.add(c, i);
    }
    let mut pending: Vec<(usize, Pubkey)> = vec![];
    let mut buys = 0;

    for step in 0..STEPS {
        let roll = rng.below(100);
        let ctx = format!("REQ-43 seed={SEED:#x} step={step} roll={roll}");
        let k = rng.below(m.chars.len());
        let c = m.chars[k];
        let actor = rng.below(wallets.len());
        if roll < 25 {
            let price = (1 + rng.below(50) as u64) * UNIT;
            let ctx = format!("{ctx} list char {k} by {actor} (owner {}) at {price}", m.owner[k]);
            let res = w.list(&wallets[actor], &c, price);
            if m.owner[k] != actor {
                refused(res, MonomonsError::NotOwner, &ctx);
            } else if m.listing[k].is_some() {
                refused(res, MonomonsError::AlreadyListed, &ctx);
            } else {
                ok(res, &ctx);
                m.listing[k] = Some((actor, price));
            }
        } else if roll < 40 {
            let ctx = format!("{ctx} cancel char {k} by {actor}");
            let res = w.cancel(&wallets[actor], &c);
            match m.listing[k] {
                None => refused_any(res, &ctx),
                Some((seller, _)) if seller != actor => refused(res, MonomonsError::NotSeller, &ctx),
                Some(_) => {
                    ok(res, &ctx);
                    m.listing[k] = None;
                }
            }
        } else if roll < 75 {
            let listed = m.listing[k];
            let named_seller = match listed {
                Some((s, _)) if rng.below(100) < 85 => s,
                _ => rng.below(wallets.len()),
            };
            let expected_price = match listed {
                Some((_, p)) if rng.below(100) < 80 => p,
                Some((_, p)) => p + 1,
                None => UNIT,
            };
            let ctx = format!("{ctx} buy char {k} by {actor} naming seller {named_seller} at {expected_price} (listing {listed:?})");
            let res = w.buy(&wallets[actor], &c, &wallets[named_seller].pubkey(), expected_price);
            match listed {
                _ if named_seller == actor => refused_any(res, &ctx),
                None => refused(res, MonomonsError::NotListed, &ctx),
                Some((seller, _)) if seller != named_seller => refused(res, MonomonsError::NotSeller, &ctx),
                Some((seller, _)) if seller == actor => refused_any(res, &ctx),
                Some((_, price)) if price != expected_price => refused(res, MonomonsError::PriceChanged, &ctx),
                Some(_) => {
                    ok(res, &ctx);
                    m.owner[k] = actor;
                    m.listing[k] = None;
                    buys += 1;
                }
            }
        } else if pending.is_empty() || rng.below(4) == 0 {
            let rnd = w.new_randomness();
            ok(w.pull(&wallets[actor], 1, &rnd), &format!("{ctx} pull by {actor}"));
            pending.push((actor, rnd));
        } else {
            let (puller, rnd) = pending.swap_remove(rng.below(pending.len()));
            let value = rng.value();
            w.reveal_randomness(&rnd, value);
            if rng.below(5) == 0 {
                let wrong = (puller + 1) % wallets.len();
                refused(w.reveal(&wallets[actor], &wallets[wrong].pubkey(), 1, &rnd), MonomonsError::WrongPuller, &format!("{ctx} wrong puller"));
                pending.push((puller, rnd));
            } else {
                ok(w.reveal(&wallets[actor], &wallets[puller].pubkey(), 1, &rnd), &format!("{ctx} reveal by {actor}"));
                m.add(character_pda(&pull_pda(&rnd)), puller);
            }
        }
        m.check(&w, &wallets, &ctx);
    }
    assert!(buys > 0, "REQ-43: the run never completed a buy");
}

// ---------- REQ-44 ----------

#[test]
fn req_44_mono_supply_is_grants_plus_bought_minus_burned() {
    const SEED: u64 = 0x44;
    let mut rng = Rng(SEED);
    let mut w = World::with_banner();
    let wallets: Vec<Keypair> = (0..8).map(|_| w.funded_wallet(30 * UNIT)).collect();
    let mut registered = [false; 8];
    let (mut grants, mut bought, mut burned) = (0u64, 0u64, 0u64);
    let mut pulls = 0;

    for step in 0..STEPS {
        let roll = rng.below(100);
        let i = rng.below(wallets.len());
        let ctx = format!("REQ-44 seed={SEED:#x} step={step} roll={roll} wallet={i}");
        if roll < 25 {
            let res = w.register(&wallets[i]);
            if registered[i] {
                refused(res, MonomonsError::AlreadyRegistered, &format!("{ctx} register twice"));
            } else {
                ok(res, &format!("{ctx} register"));
                registered[i] = true;
                grants += GRANT;
            }
        } else if roll < 60 {
            let amount = match rng.below(4) {
                0 => 0,
                1 => 1 + rng.below(9) as u64,
                _ => (1 + rng.below(60) as u64) * UNIT,
            };
            let cost = amount * MONO_PRICE / UNIT;
            let ctx = format!("{ctx} buy_mono {amount} (cost {cost})");
            let usdc = w.usdc_of(&wallets[i].pubkey());
            let res = w.buy_mono(&wallets[i], amount);
            if !registered[i] {
                refused_any(res, &ctx);
            } else if cost == 0 {
                refused(res, MonomonsError::ZeroCost, &ctx);
            } else if usdc < cost {
                refused(res, MonomonsError::NotEnoughUsdc, &ctx);
            } else {
                ok(res, &ctx);
                bought += amount;
            }
        } else {
            let rnd = w.new_randomness();
            let ctx = format!("{ctx} pull");
            let mono = w.mono(&wallets[i].pubkey());
            let res = w.pull(&wallets[i], 1, &rnd);
            if !registered[i] {
                refused_any(res, &ctx);
            } else if mono < PULL_PRICE {
                refused(res, MonomonsError::NotEnoughMono, &ctx);
            } else {
                ok(res, &ctx);
                burned += PULL_PRICE;
                pulls += 1;
            }
        }
        assert_eq!(w.mono_supply(), grants + bought - burned, "{ctx}: mono supply != grants + bought - burned");
    }
    assert!(pulls > 0 && bought > 0 && grants > 0, "REQ-44: the run skipped an action kind");
}

// ---------- REQ-45 ----------

/// Every wallet's USDC, then the treasury's.
fn usdc_snapshot(w: &World, wallets: &[Keypair]) -> Vec<i128> {
    let mut v: Vec<i128> = wallets.iter().map(|k| w.usdc_of(&k.pubkey()) as i128).collect();
    v.push(w.treasury_usdc() as i128);
    v
}

#[test]
fn req_45_usdc_only_reaches_the_treasury_or_the_seller_and_nets_to_zero() {
    const SEED: u64 = 0x45;
    let mut rng = Rng(SEED);
    let mut w = World::with_banner();
    let wallets = players_with(&mut w, 6, 200 * UNIT);
    let treasury = wallets.len();
    let mut chars: Vec<Pubkey> = vec![];
    let mut owner: Vec<usize> = vec![];
    let mut listing: Vec<Option<(usize, u64)>> = vec![];
    for i in 0..wallets.len() {
        chars.push(w.mint_character_with(&wallets[i], 1, rng.value()));
        owner.push(i);
        listing.push(None);
    }
    let (mut sales, mut purchases) = (0, 0);

    for step in 0..STEPS {
        let roll = rng.below(100);
        let actor = rng.below(wallets.len());
        let k = rng.below(chars.len());
        let c = chars[k];
        let ctx = format!("REQ-45 seed={SEED:#x} step={step} roll={roll} actor={actor} char={k}");
        let before = usdc_snapshot(&w, &wallets);
        // Expected USDC deltas, wallet by wallet then the treasury.
        let mut expected = vec![0i128; wallets.len() + 1];

        if roll < 35 {
            let amount = match rng.below(5) {
                0 => 0,
                1 => 1 + rng.below(9) as u64,
                _ => (1 + rng.below(100) as u64) * UNIT,
            };
            let cost = amount * MONO_PRICE / UNIT;
            let attack = rng.below(8) == 0;
            let ctx = format!("{ctx} buy_mono {amount} (cost {cost}) attack_treasury={attack}");
            let res = if attack {
                let other = ata(&wallets[(actor + 1) % wallets.len()].pubkey(), &w.usdc);
                w.buy_mono_with_treasury(&wallets[actor], amount, other)
            } else {
                w.buy_mono(&wallets[actor], amount)
            };
            if attack {
                refused(res, MonomonsError::WrongTreasury, &ctx);
            } else if cost == 0 {
                refused(res, MonomonsError::ZeroCost, &ctx);
            } else if (before[actor] as u64) < cost {
                refused(res, MonomonsError::NotEnoughUsdc, &ctx);
            } else {
                ok(res, &ctx);
                purchases += 1;
                expected[actor] = -(cost as i128);
                expected[treasury] = cost as i128;
            }
        } else if roll < 55 {
            let price = (1 + rng.below(120) as u64) * UNIT;
            let ctx = format!("{ctx} list at {price}");
            let res = w.list(&wallets[actor], &c, price);
            if owner[k] != actor {
                refused(res, MonomonsError::NotOwner, &ctx);
            } else if listing[k].is_some() {
                refused(res, MonomonsError::AlreadyListed, &ctx);
            } else {
                ok(res, &ctx);
                listing[k] = Some((actor, price));
            }
        } else if roll < 65 {
            let ctx = format!("{ctx} cancel");
            let res = w.cancel(&wallets[actor], &c);
            match listing[k] {
                None => refused_any(res, &ctx),
                Some((seller, _)) if seller != actor => refused(res, MonomonsError::NotSeller, &ctx),
                Some(_) => {
                    ok(res, &ctx);
                    listing[k] = None;
                }
            }
        } else {
            let listed = listing[k];
            let seller = listed.map_or(owner[k], |(s, _)| s);
            let price = listed.map_or(UNIT, |(_, p)| p);
            let attack = rng.below(8) == 0;
            let ctx = format!("{ctx} buy at {price} (listing {listed:?}) attack_treasury={attack}");
            let res = if attack {
                let other = ata(&wallets[(actor + 1) % wallets.len()].pubkey(), &w.usdc);
                w.buy_with_treasury(&wallets[actor], &c, &wallets[seller].pubkey(), price, other)
            } else {
                w.buy(&wallets[actor], &c, &wallets[seller].pubkey(), price)
            };
            // Buyer and seller sharing one USDC account trips Anchor's duplicate-mutable check before any handler error.
            if seller == actor {
                refused_any(res, &ctx);
            } else if attack {
                refused(res, MonomonsError::WrongTreasury, &ctx);
            } else if listed.is_none() {
                refused(res, MonomonsError::NotListed, &ctx);
            } else if (before[actor] as u64) < price {
                refused(res, MonomonsError::NotEnoughUsdc, &ctx);
            } else {
                ok(res, &ctx);
                sales += 1;
                let fee = price * RESALE_FEE_BPS as u64 / 10_000;
                expected[actor] = -(price as i128);
                expected[seller] = (price - fee) as i128;
                expected[treasury] = fee as i128;
                owner[k] = actor;
                listing[k] = None;
            }
        }

        let after = usdc_snapshot(&w, &wallets);
        let delta: Vec<i128> = after.iter().zip(&before).map(|(a, b)| a - b).collect();
        assert_eq!(delta.iter().sum::<i128>(), 0, "{ctx}: USDC deltas {delta:?} do not net to zero");
        assert_eq!(delta, expected, "{ctx}: USDC deltas differ from the model");
        for (i, d) in delta.iter().enumerate() {
            let may_gain = i == treasury || expected[i] > 0;
            assert!(*d <= 0 || may_gain, "{ctx}: wallet {i} gained {d} USDC but is neither the treasury nor the seller");
        }
    }
    assert!(sales > 0 && purchases > 0, "REQ-45: the run never completed both a sale and a MONO purchase");
}
