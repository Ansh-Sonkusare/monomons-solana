use anchor_lang::prelude::*;

#[error_code]
pub enum MonomonsError {
    AlreadyInitialized,
    FeeTooHigh,
    NotAdmin,
    BadOdds,
    AlreadyRegistered,
    NotEnoughUsdc,
    WrongTreasury,
    /// `buy_mono` rounds the USDC cost down; an amount that rounds to 0 USDC is refused.
    ZeroCost,
    SoldOut,
    NotEnoughMono,
    RandomnessAlreadyRevealed,
    WrongPuller,
    RandomnessNotReady,
    AlreadyRevealed,
    NotOwner,
    AlreadyListed,
    ZeroPrice,
    NotSeller,
    PriceChanged,
    BuyingOwnListing,
    NotListed,
    CharacterListed,
    AlreadyInBattle,
    ZeroWager,
    NotChallenger,
    NotOpen,
    NotTarget,
    OwnChallenge,
    NotYourTurn,
    TurnExpired,
    SpecialUsed,
    BadMove,
    NotActive,
    WagerOutOfRange,
    WrongRandomness,
    NotAwaitingRandomness,
    NotExpired,
    /// The account passed for a battle side does not match the battle.
    WrongBattleAccount,
    /// The character's tier is above the enemy's `max_tier`.
    TierTooHigh,
    /// `max_tier` must be a tier index, 0 to 3.
    BadTier,
}
