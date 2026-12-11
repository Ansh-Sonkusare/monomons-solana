# Devnet keys

These keypairs are committed on purpose, for devnet only. Anyone who reads this repository can use them.

**Never use them on mainnet, and never send real funds to them.** `admin.json` is the program's upgrade authority, so anyone can upgrade or take over the devnet program while this file is public. Before any mainnet deploy, generate new keys, deploy under a new program ID, and delete this folder from the repository history.

| File | Address | Role |
|---|---|---|
| `admin.json` | `3M6b2yjhEFPnqmsWxbTzhACNbPMxDWTUDXa6wNWYHPY2` | Deploy wallet, upgrade authority, config admin. Its USDC account is the treasury. |
| `program.json` | `CSYXJneXt8EAQbhrj5bv14WjHKb3bHF7BLQTgY6NhtSG` | Program ID keypair (same as `target/deploy/monomons-keypair.json`). |
| `player-a.json` | `CiY6wMtUe52AkPsfaZV6K4gYsRJs65KT8LTEaJ7A3Qqh` | Player A for `scripts/devnet/play.ts` (registered). |
| `player-b.json` | `8CQnkcKr4hRBXedTQ4DpmYKD3LSvLfxi31cCak4jKM5m` | Player B for `scripts/devnet/play.ts` (registered). |

To use them on a new machine:

```sh
mkdir -p ~/.config/solana target/deploy scripts/devnet/.keys
cp keys/devnet/admin.json ~/.config/solana/id.json
cp keys/devnet/program.json target/deploy/monomons-keypair.json
cp keys/devnet/player-a.json keys/devnet/player-b.json scripts/devnet/.keys/
```
