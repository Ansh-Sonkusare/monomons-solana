#![allow(dead_code)]
//! Shared LiteSVM world for the Monomons integration tests.
//!
//! Switchboard is faked by writing accounts with the Switchboard On-Demand owner and the
//! `RandomnessAccountData` layout, so the program runs exactly the code it runs on devnet.

use anchor_lang::{
    error::ERROR_CODE_OFFSET, prelude::Pubkey, solana_program::instruction::Instruction,
    system_program, AccountDeserialize, InstructionData, ToAccountMetas,
};
use anchor_spl::{associated_token, token};
use litesvm::{types::TransactionResult, LiteSVM};
use litesvm_token::{
    get_spl_account,
    spl_token::state::{Account as TokenAccount, Mint},
    CreateAssociatedTokenAccount, CreateMint, MintTo,
};
use monomons::{accounts, errors::MonomonsError, instruction, randomness, state::*};
use solana_account::Account;
use solana_keypair::Keypair;
use solana_signer::Signer;
use solana_transaction::Transaction;

pub const UNIT: u64 = 1_000_000;
/// 1 MONO = 0.10 USDC.
pub const MONO_PRICE: u64 = 100_000;
pub const GRANT: u64 = 100 * UNIT;
pub const RESALE_FEE_BPS: u16 = 500;
pub const BATTLE_FEE_BPS: u16 = 500;
pub const TIMEOUT: u64 = 150;
pub const PULL_PRICE: u64 = 10 * UNIT;
/// Common 70% / 700, Rare 20% / 200, Epic 8% / 80, Legendary 2% / 20.
pub const TEST_TIERS: [(u16, u32); 4] = [(7_000, 700), (2_000, 200), (800, 80), (200, 20)];
pub const START_SLOT: u64 = 1_000;

pub fn pda(seeds: &[&[u8]]) -> Pubkey {
    Pubkey::find_program_address(seeds, &monomons::ID).0
}
pub fn config_pda() -> Pubkey {
    pda(&[b"config"])
}
pub fn mono_mint() -> Pubkey {
    pda(&[b"mono_mint"])
}
pub fn arena_vault() -> Pubkey {
    pda(&[b"arena_vault"])
}
pub fn banner_pda(id: u64) -> Pubkey {
    pda(&[b"banner", &id.to_le_bytes()])
}
pub fn player_pda(wallet: &Pubkey) -> Pubkey {
    pda(&[b"player", wallet.as_ref()])
}
pub fn pull_pda(randomness: &Pubkey) -> Pubkey {
    pda(&[b"pull", randomness.as_ref()])
}
pub fn character_pda(pull: &Pubkey) -> Pubkey {
    pda(&[b"character", pull.as_ref()])
}
pub fn listing_pda(character: &Pubkey) -> Pubkey {
    pda(&[b"listing", character.as_ref()])
}
pub fn enemy_pda(id: u64) -> Pubkey {
    pda(&[b"enemy", &id.to_le_bytes()])
}
pub fn battle_pda(challenger_char: &Pubkey) -> Pubkey {
    pda(&[b"battle", challenger_char.as_ref()])
}
pub fn escrow_pda(battle: &Pubkey) -> Pubkey {
    pda(&[b"battle_escrow", battle.as_ref()])
}
pub fn ata(owner: &Pubkey, mint: &Pubkey) -> Pubkey {
    associated_token::get_associated_token_address(owner, mint)
}

/// A 32-byte VRF value whose tier roll (`value[0..8] % 10_000`) is `roll_bps`.
pub fn value_for_roll(roll_bps: u16) -> [u8; 32] {
    let mut v = [7u8; 32];
    v[..8].copy_from_slice(&(roll_bps as u64).to_le_bytes());
    v
}

pub fn assert_error(res: TransactionResult, err: MonomonsError) {
    let code = ERROR_CODE_OFFSET + err as u32;
    match res {
        Ok(_) => panic!("expected {err:?} ({code}), but the transaction succeeded"),
        Err(e) => assert!(
            format!("{:?}", e.err).contains(&format!("Custom({code})")),
            "expected {err:?} ({code}), got {:?}\n{}",
            e.err,
            e.meta.logs.join("\n")
        ),
    }
}

pub struct World {
    pub svm: LiteSVM,
    pub admin: Keypair,
    pub usdc: Pubkey,
    /// The admin's USDC account.
    pub treasury: Pubkey,
}

impl World {
    /// Program loaded, USDC mint and treasury created, nothing initialized.
    pub fn bare() -> Self {
        let mut svm = LiteSVM::new();
        svm.add_program(monomons::ID, include_bytes!("../../../../target/deploy/monomons.so"))
            .unwrap();
        svm.warp_to_slot(START_SLOT);
        let admin = Keypair::new();
        svm.airdrop(&admin.pubkey(), 100_000_000_000).unwrap();
        let usdc = CreateMint::new(&mut svm, &admin).decimals(6).send().unwrap();
        let treasury = CreateAssociatedTokenAccount::new(&mut svm, &admin, &usdc)
            .send()
            .unwrap();
        World { svm, admin, usdc, treasury }
    }

    /// Initialized with the test constants.
    pub fn new() -> Self {
        let mut w = Self::bare();
        w.initialize(MONO_PRICE, GRANT, RESALE_FEE_BPS).unwrap();
        w
    }

    /// Initialized, with banner 1 at the test tiers and price.
    pub fn with_banner() -> Self {
        let mut w = Self::new();
        w.create_banner(1, PULL_PRICE, TEST_TIERS).unwrap();
        w
    }

    pub fn send(&mut self, payer: &Keypair, accounts: impl ToAccountMetas, data: impl InstructionData) -> TransactionResult {
        self.send_signed(payer, &[], accounts, data)
    }

    pub fn send_signed(
        &mut self,
        payer: &Keypair,
        extra_signers: &[&Keypair],
        accounts: impl ToAccountMetas,
        data: impl InstructionData,
    ) -> TransactionResult {
        let ix = Instruction {
            program_id: monomons::ID,
            accounts: accounts.to_account_metas(None),
            data: data.data(),
        };
        self.svm.expire_blockhash();
        let mut signers = vec![payer];
        signers.extend_from_slice(extra_signers);
        let tx = Transaction::new_signed_with_payer(&[ix], Some(&payer.pubkey()), &signers, self.svm.latest_blockhash());
        self.svm.send_transaction(tx)
    }

    // ---------- reads ----------

    pub fn slot(&self) -> u64 {
        self.svm.get_sysvar::<anchor_lang::prelude::Clock>().slot
    }
    pub fn warp(&mut self, slots: u64) {
        let s = self.slot() + slots;
        self.svm.warp_to_slot(s);
    }
    pub fn exists(&self, key: &Pubkey) -> bool {
        self.svm.get_account(key).is_some_and(|a| a.lamports > 0)
    }
    pub fn fetch<T: AccountDeserialize>(&self, key: &Pubkey) -> T {
        let acc = self.svm.get_account(key).unwrap_or_else(|| panic!("no account {key}"));
        T::try_deserialize(&mut acc.data.as_slice()).unwrap()
    }
    pub fn config(&self) -> Config {
        self.fetch(&config_pda())
    }
    pub fn banner(&self, id: u64) -> Banner {
        self.fetch(&banner_pda(id))
    }
    pub fn character(&self, key: &Pubkey) -> Character {
        self.fetch(key)
    }
    pub fn battle(&self, key: &Pubkey) -> Battle {
        self.fetch(key)
    }
    pub fn token_balance(&self, account: &Pubkey) -> u64 {
        match self.svm.get_account(account) {
            Some(a) if a.lamports > 0 => get_spl_account::<TokenAccount>(&self.svm, account).unwrap().amount,
            _ => 0,
        }
    }
    pub fn mono(&self, wallet: &Pubkey) -> u64 {
        self.token_balance(&ata(wallet, &mono_mint()))
    }
    pub fn usdc_of(&self, wallet: &Pubkey) -> u64 {
        self.token_balance(&ata(wallet, &self.usdc))
    }
    pub fn treasury_usdc(&self) -> u64 {
        self.token_balance(&self.treasury)
    }
    pub fn mono_supply(&self) -> u64 {
        get_spl_account::<Mint>(&self.svm, &mono_mint()).unwrap().supply
    }
    pub fn vault_mono(&self) -> u64 {
        self.token_balance(&arena_vault())
    }

    // ---------- wallets ----------

    pub fn wallet(&mut self) -> Keypair {
        let k = Keypair::new();
        self.svm.airdrop(&k.pubkey(), 10_000_000_000).unwrap();
        k
    }

    /// A wallet holding `usdc` base units of USDC (its USDC ATA always exists).
    pub fn funded_wallet(&mut self, usdc: u64) -> Keypair {
        let k = self.wallet();
        let account = CreateAssociatedTokenAccount::new(&mut self.svm, &k, &self.usdc).send().unwrap();
        if usdc > 0 {
            MintTo::new(&mut self.svm, &self.admin, &self.usdc, &account, usdc).send().unwrap();
        }
        k
    }

    /// A registered wallet holding the starter grant and `usdc` USDC.
    pub fn player(&mut self, usdc: u64) -> Keypair {
        let k = self.funded_wallet(usdc);
        self.register(&k).unwrap();
        k
    }

    // ---------- randomness ----------

    /// A fresh Switchboard randomness account: committed in the previous slot, not yet revealed.
    pub fn new_randomness(&mut self) -> Pubkey {
        let key = Pubkey::new_unique();
        let seed_slot = self.slot() - 1;
        self.write_randomness(&key, seed_slot, 0, [0; 32]);
        key
    }

    /// The oracle reveals `value` for `key` in the next slot, and the clock moves there.
    pub fn reveal_randomness(&mut self, key: &Pubkey, value: [u8; 32]) {
        self.warp(1);
        let seed_slot = self.read_seed_slot(key);
        let slot = self.slot();
        self.write_randomness(key, seed_slot, slot, value);
    }

    pub fn write_randomness(&mut self, key: &Pubkey, seed_slot: u64, reveal_slot: u64, value: [u8; 32]) {
        let mut data = vec![0u8; randomness::LEN];
        data[..8].copy_from_slice(&randomness::DISCRIMINATOR);
        data[104..112].copy_from_slice(&seed_slot.to_le_bytes());
        data[144..152].copy_from_slice(&reveal_slot.to_le_bytes());
        data[152..184].copy_from_slice(&value);
        self.svm
            .set_account(
                *key,
                Account {
                    lamports: 10_000_000,
                    data,
                    owner: randomness::SWITCHBOARD_DEVNET,
                    executable: false,
                    rent_epoch: 0,
                },
            )
            .unwrap();
    }

    fn read_seed_slot(&self, key: &Pubkey) -> u64 {
        let d = self.svm.get_account(key).unwrap().data;
        u64::from_le_bytes(d[104..112].try_into().unwrap())
    }

    // ---------- IX-01 .. IX-04 ----------

    pub fn initialize(&mut self, mono_price: u64, starter_grant: u64, resale_fee_bps: u16) -> TransactionResult {
        self.initialize_full(mono_price, starter_grant, resale_fee_bps, BATTLE_FEE_BPS, TIMEOUT)
    }

    pub fn initialize_full(&mut self, mono_price: u64, starter_grant: u64, resale_fee_bps: u16, battle_fee_bps: u16, turn_timeout_slots: u64) -> TransactionResult {
        let admin = self.admin.insecure_clone();
        let accounts = accounts::Initialize {
            admin: admin.pubkey(),
            config: config_pda(),
            mono_mint: mono_mint(),
            arena_vault: arena_vault(),
            usdc_mint: self.usdc,
            treasury: self.treasury,
            token_program: token::ID,
            system_program: system_program::ID,
        };
        self.send(&admin, accounts, instruction::Initialize { mono_price, starter_grant, resale_fee_bps, battle_fee_bps, turn_timeout_slots })
    }

    pub fn create_banner(&mut self, banner_id: u64, price: u64, tiers: [(u16, u32); 4]) -> TransactionResult {
        let admin = self.admin.insecure_clone();
        self.create_banner_as(&admin, banner_id, price, tiers)
    }

    pub fn create_banner_as(&mut self, signer: &Keypair, banner_id: u64, price: u64, tiers: [(u16, u32); 4]) -> TransactionResult {
        let accounts = accounts::CreateBanner {
            admin: signer.pubkey(),
            config: config_pda(),
            banner: banner_pda(banner_id),
            system_program: system_program::ID,
        };
        let tiers = tiers.map(|(odds_bps, supply)| TierConfig { odds_bps, supply });
        self.send(signer, accounts, instruction::CreateBanner { banner_id, price, tiers })
    }

    pub fn register(&mut self, player: &Keypair) -> TransactionResult {
        let accounts = accounts::Register {
            player: player.pubkey(),
            config: config_pda(),
            player_record: player_pda(&player.pubkey()),
            mono_mint: mono_mint(),
            player_mono: ata(&player.pubkey(), &mono_mint()),
            token_program: token::ID,
            associated_token_program: associated_token::ID,
            system_program: system_program::ID,
        };
        self.send(player, accounts, instruction::Register {})
    }

    pub fn buy_mono(&mut self, player: &Keypair, amount: u64) -> TransactionResult {
        let treasury = self.treasury;
        self.buy_mono_with_treasury(player, amount, treasury)
    }

    pub fn buy_mono_with_treasury(&mut self, player: &Keypair, amount: u64, treasury: Pubkey) -> TransactionResult {
        let accounts = accounts::BuyMono {
            player: player.pubkey(),
            config: config_pda(),
            player_usdc: ata(&player.pubkey(), &self.usdc),
            treasury,
            mono_mint: mono_mint(),
            player_mono: ata(&player.pubkey(), &mono_mint()),
            token_program: token::ID,
        };
        self.send(player, accounts, instruction::BuyMono { amount })
    }

    // ---------- IX-05, IX-06 ----------

    pub fn pull(&mut self, player: &Keypair, banner_id: u64, randomness: &Pubkey) -> TransactionResult {
        let accounts = accounts::PullCtx {
            player: player.pubkey(),
            banner: banner_pda(banner_id),
            pull: pull_pda(randomness),
            randomness_account: *randomness,
            mono_mint: mono_mint(),
            player_mono: ata(&player.pubkey(), &mono_mint()),
            token_program: token::ID,
            system_program: system_program::ID,
        };
        self.send(player, accounts, instruction::Pull {})
    }

    pub fn reveal(&mut self, revealer: &Keypair, puller: &Pubkey, banner_id: u64, randomness: &Pubkey) -> TransactionResult {
        let pull = pull_pda(randomness);
        let accounts = accounts::Reveal {
            revealer: revealer.pubkey(),
            puller: *puller,
            banner: banner_pda(banner_id),
            pull,
            randomness_account: *randomness,
            character: character_pda(&pull),
            system_program: system_program::ID,
        };
        self.send(revealer, accounts, instruction::Reveal {})
    }

    /// Pull, oracle reveal with a value landing on `roll_bps`, reveal. Returns the character.
    pub fn mint_character(&mut self, player: &Keypair, banner_id: u64, roll_bps: u16) -> Pubkey {
        self.mint_character_with(player, banner_id, value_for_roll(roll_bps))
    }

    pub fn mint_character_with(&mut self, player: &Keypair, banner_id: u64, value: [u8; 32]) -> Pubkey {
        let rnd = self.new_randomness();
        self.pull(player, banner_id, &rnd).unwrap();
        self.reveal_randomness(&rnd, value);
        let revealer = player.insecure_clone();
        self.reveal(&revealer, &player.pubkey(), banner_id, &rnd).unwrap();
        character_pda(&pull_pda(&rnd))
    }

    // ---------- IX-07 .. IX-09 ----------

    pub fn list(&mut self, owner: &Keypair, character: &Pubkey, price: u64) -> TransactionResult {
        let accounts = accounts::List {
            owner: owner.pubkey(),
            character: *character,
            listing: listing_pda(character),
            system_program: system_program::ID,
        };
        self.send(owner, accounts, instruction::List { price })
    }

    pub fn cancel(&mut self, seller: &Keypair, character: &Pubkey) -> TransactionResult {
        let accounts = accounts::Cancel {
            seller: seller.pubkey(),
            character: *character,
            listing: listing_pda(character),
        };
        self.send(seller, accounts, instruction::Cancel {})
    }

    /// `seller` is whoever the buyer names as the seller (normally the listing's seller).
    pub fn buy(&mut self, buyer: &Keypair, character: &Pubkey, seller: &Pubkey, expected_price: u64) -> TransactionResult {
        let treasury = self.treasury;
        self.buy_with_treasury(buyer, character, seller, expected_price, treasury)
    }

    pub fn buy_with_treasury(&mut self, buyer: &Keypair, character: &Pubkey, seller: &Pubkey, expected_price: u64, treasury: Pubkey) -> TransactionResult {
        let accounts = accounts::Buy {
            buyer: buyer.pubkey(),
            config: config_pda(),
            character: *character,
            listing: listing_pda(character),
            seller: *seller,
            buyer_usdc: ata(&buyer.pubkey(), &self.usdc),
            seller_usdc: ata(seller, &self.usdc),
            treasury,
            token_program: token::ID,
        };
        self.send(buyer, accounts, instruction::Buy { expected_price })
    }

    // ---------- battles ----------

    /// An enemy any tier may fight.
    pub fn create_enemy(&mut self, enemy_id: u64, stats: Stats, reward_bps: u16, min_wager: u64, max_wager: u64) -> TransactionResult {
        let admin = self.admin.insecure_clone();
        self.create_enemy_full(&admin, enemy_id, stats, reward_bps, min_wager, max_wager, 3)
    }

    pub fn create_enemy_as(&mut self, signer: &Keypair, enemy_id: u64, stats: Stats, reward_bps: u16, min_wager: u64, max_wager: u64) -> TransactionResult {
        self.create_enemy_full(signer, enemy_id, stats, reward_bps, min_wager, max_wager, 3)
    }

    pub fn create_enemy_full(&mut self, signer: &Keypair, enemy_id: u64, stats: Stats, reward_bps: u16, min_wager: u64, max_wager: u64, max_tier: u8) -> TransactionResult {
        let accounts = accounts::CreateEnemy {
            admin: signer.pubkey(),
            config: config_pda(),
            enemy: enemy_pda(enemy_id),
            system_program: system_program::ID,
        };
        self.send(signer, accounts, instruction::CreateEnemy { enemy_id, stats, reward_bps, min_wager, max_wager, max_tier })
    }

    pub fn create_challenge(&mut self, challenger: &Keypair, character: &Pubkey, wager: u64, target: Option<Pubkey>) -> TransactionResult {
        let battle = battle_pda(character);
        let accounts = accounts::CreateChallenge {
            challenger: challenger.pubkey(),
            config: config_pda(),
            character: *character,
            battle,
            escrow: escrow_pda(&battle),
            mono_mint: mono_mint(),
            challenger_mono: ata(&challenger.pubkey(), &mono_mint()),
            token_program: token::ID,
            system_program: system_program::ID,
        };
        self.send(challenger, accounts, instruction::CreateChallenge { wager, target })
    }

    pub fn cancel_challenge(&mut self, signer: &Keypair, challenger_char: &Pubkey) -> TransactionResult {
        let battle = battle_pda(challenger_char);
        let accounts = accounts::CancelChallenge {
            challenger: signer.pubkey(),
            config: config_pda(),
            battle,
            escrow: escrow_pda(&battle),
            arena_vault: arena_vault(),
            character: *challenger_char,
            challenger_mono: ata(&signer.pubkey(), &mono_mint()),
            token_program: token::ID,
        };
        self.send(signer, accounts, instruction::CancelChallenge {})
    }

    pub fn accept_challenge(&mut self, accepter: &Keypair, challenger_char: &Pubkey, character: &Pubkey) -> TransactionResult {
        let battle = battle_pda(challenger_char);
        let accounts = accounts::AcceptChallenge {
            accepter: accepter.pubkey(),
            config: config_pda(),
            battle,
            escrow: escrow_pda(&battle),
            challenger_char: *challenger_char,
            character: *character,
            accepter_mono: ata(&accepter.pubkey(), &mono_mint()),
            token_program: token::ID,
        };
        self.send(accepter, accounts, instruction::AcceptChallenge {})
    }

    pub fn take_turn(&mut self, player: &Keypair, challenger_char: &Pubkey, mv: u8) -> TransactionResult {
        let battle_key = battle_pda(challenger_char);
        let b = self.battle(&battle_key);
        let accounts = accounts::TakeTurn {
            player: player.pubkey(),
            config: config_pda(),
            battle: battle_key,
            escrow: escrow_pda(&battle_key),
            arena_vault: arena_vault(),
            challenger_char: b.challenger_char,
            opponent_char: (b.opponent_char != Pubkey::default()).then_some(b.opponent_char),
            challenger_mono: ata(&b.challenger, &mono_mint()),
            opponent_mono: (b.opponent != Pubkey::default()).then(|| ata(&b.opponent, &mono_mint())),
            challenger: b.challenger,
            token_program: token::ID,
        };
        self.send(player, accounts, instruction::TakeTurn { mv })
    }

    pub fn start_pve(&mut self, player: &Keypair, character: &Pubkey, enemy_id: u64, wager: u64) -> TransactionResult {
        let battle = battle_pda(character);
        let accounts = accounts::StartPve {
            player: player.pubkey(),
            config: config_pda(),
            character: *character,
            enemy: enemy_pda(enemy_id),
            battle,
            escrow: escrow_pda(&battle),
            mono_mint: mono_mint(),
            player_mono: ata(&player.pubkey(), &mono_mint()),
            token_program: token::ID,
            system_program: system_program::ID,
        };
        self.send(player, accounts, instruction::StartPve { wager })
    }

    pub fn commit_pve_turn(&mut self, player: &Keypair, character: &Pubkey, mv: u8, randomness: &Pubkey) -> TransactionResult {
        let accounts = accounts::CommitPveTurn {
            player: player.pubkey(),
            config: config_pda(),
            battle: battle_pda(character),
            randomness_account: *randomness,
        };
        self.send(player, accounts, instruction::CommitPveTurn { mv })
    }

    pub fn resolve_pve_turn(&mut self, resolver: &Keypair, character: &Pubkey, randomness: &Pubkey) -> TransactionResult {
        let battle_key = battle_pda(character);
        let b = self.battle(&battle_key);
        let accounts = accounts::ResolvePveTurn {
            resolver: resolver.pubkey(),
            config: config_pda(),
            battle: battle_key,
            randomness_account: *randomness,
            escrow: escrow_pda(&battle_key),
            arena_vault: arena_vault(),
            character: b.challenger_char,
            enemy: b.enemy,
            player_mono: ata(&b.challenger, &mono_mint()),
            challenger: b.challenger,
            token_program: token::ID,
        };
        self.send(resolver, accounts, instruction::ResolvePveTurn {})
    }

    /// One full PvE round: commit `mv`, the oracle reveals `value`, then `resolver` resolves.
    pub fn pve_round(&mut self, player: &Keypair, character: &Pubkey, mv: u8, value: [u8; 32]) -> TransactionResult {
        let rnd = self.new_randomness();
        self.commit_pve_turn(player, character, mv, &rnd)?;
        self.reveal_randomness(&rnd, value);
        let resolver = player.insecure_clone();
        self.resolve_pve_turn(&resolver, character, &rnd)
    }

    pub fn claim_timeout(&mut self, claimer: &Keypair, challenger_char: &Pubkey) -> TransactionResult {
        let battle_key = battle_pda(challenger_char);
        let b = self.battle(&battle_key);
        let pvp = b.mode == Mode::Pvp;
        let accounts = accounts::ClaimTimeout {
            claimer: claimer.pubkey(),
            config: config_pda(),
            battle: battle_key,
            escrow: escrow_pda(&battle_key),
            arena_vault: arena_vault(),
            challenger_char: b.challenger_char,
            challenger_mono: ata(&b.challenger, &mono_mint()),
            opponent_char: pvp.then_some(b.opponent_char),
            opponent_mono: pvp.then(|| ata(&b.opponent, &mono_mint())),
            challenger: b.challenger,
            token_program: token::ID,
        };
        self.send(claimer, accounts, instruction::ClaimTimeout {})
    }
}
