# monomons social pack

Brand: @monomons on X, site monomons.fun. Voice: casual (lowercase, plain, no emojis). Every post is under 280 chars (a link counts as 23).
Art: `marketing/art/` (promo), `app/public/heroes/` (hero cards), `docs/screenshots/` (real app).
Devnet app: https://monomons-rho.vercel.app (swap in monomons.fun if the owner points it at the app).

## 1. launch thread (post on devnet day)

1/ [key-art.png]
been building a gacha game fully onchain on solana for the last few weeks

it's called monomons. summon heroes, build a 3v3 team, climb ranked. everything you own is an actual token in your wallet

live on devnet rn

2/ [summon.png]
summons use solana slot hashes for randomness. no server rolls the dice, no admin can rig a pull

90 pity, soft pity from 74, 50/50 on the featured hero. same rules as the games you already know except you can check them

3/ [versus.png]
battles are 3v3 with switching and a 6 element chart

both players commit their move as a hash first, then reveal. so nobody can see your move and counter it, and if you don't reveal you lose on the clock

4/ [ranked.png]
ranked uses heroes you actually own. bring 6, pick 3, ban 1, cost cap of 7

elo is integer math onchain, every match rated once, ratings sum to zero. i ran 100 ai bots through a season to check it holds tbh

5/ [docs/screenshots/04-marketplace.png]
marketplace is MONO only with a 5% fee that goes back to the season prize pool

new players get 3 loaner heroes so you can play day one without paying anything

6/
210+ program tests, deployed to devnet, test suite passes there too

built for @solanaturbine capstone. try it: https://monomons-rho.vercel.app

## 2. single posts (one a day in launch week)

**teaser (2-3 days before)** [app/public/brand/title.png]
something gothic is coming to solana devnet this week

**summon fairness** [docs/screenshots/01-banner.png]
every gacha says the rates are fair. mine are in the program and the randomness is a slot hash nobody controls. you can literally read the odds onchain

**hero spotlight: seravine** [app/public/heroes/seravine.png]
seravine ashcourt. 5 star pyromancer, fire

she was water for like a day before i changed my mind xd

**hero spotlight: kael** [app/public/heroes/kael.png]
kael duskmere. 4 star spellthief, void element

steals the tempo of whatever you were planning. ranked players are gonna hate him

**hero spotlight: brannoc** [app/public/heroes/brannoc.png]
brannoc grimtally. 4 star berserker, blood

first 4 star i pulled on devnet. hits like a truck

**loaners** [app/public/heroes/ (mossback, emberpup, glimmermoth)]
every new player gets 3 starter heroes that can't be sold. you can fight, climb and win with them before spending a cent. mossback went from 36% to 49% winrate after i buffed him

**anti-cheat** [docs/screenshots/07-pvp-duel.png]
how do you stop cheating in an onchain pvp game when every move is public

you don't send the move. you send a hash of it, then reveal after both locked in. miss the reveal and the clock forfeits you

**dev log, bots** [docs/evidence or league chart]
ran 100 ai bots through a full ranked season locally

smart bots ended at 1083 elo, greedy 1018, random 911. ratings sum to zero. ranking actually rewards skill which is the whole point

**dev log, review** 
had two separate ai reviewers try to break the economy. one found you could farm free summons with throwaway wallets and sell them

fixed: anything summoned with free currency is soulbound now

**usernames** [wallet screenshot]
claim your name in monomons. signed by your wallet, one name per wallet, nobody including me can take it from you

**onboarding** [docs/screenshots/onboarding/01-welcome.jpg]
added a first steps checklist that ticks off from onchain state. lose your first pve fight and it stays unticked lol

**cta (end of week)** [key-art.png]
monomons is live on devnet. connect a wallet, grab test usdc from the button, summon your first hero

https://monomons-rho.vercel.app

## 3. short replies / quote-tweet lines

- yes it's real devnet, no it's not a token launch
- odds are onchain, go read them
- free to play with loaners, no wallet balance needed except devnet sol
- ranked is owned heroes only. pull or trade for your team

## 4. demo clip (20-30s, for X video and the talk)

1. welcome screen, play instantly (2s)
2. summon x10, card reveal (6s)
3. 3v3 match, lock in, super effective callout (8s)
4. ranked result 1000 → 1020 (4s)
5. logo + "live on devnet" (3s)
Caption: "30 seconds of monomons on devnet. every click here is a solana tx"
