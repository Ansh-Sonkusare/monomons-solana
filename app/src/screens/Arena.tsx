import { useState } from "react";
import { PublicKey } from "@solana/web3.js";
import { useApp, NeedWallet } from "../App";
import { MOVES, acceptChallenge, cancelChallenge, claimTimeout, createChallenge, pveRound, resolvePve, startPve, takeTurn } from "../actions";
import { TIERS, mono, short, type Battle, type Character, type Enemy, type Finished, type Stats } from "../chain";
import { Bar, CharCard, CharSprite, Panel, Sprite, StatGrid, TIER_COLOR } from "../ui";

const ENEMY_NAMES = ["Slime", "Fox Spirit", "Stone Golem", "Wyrm"];
const enemyName = (e: Enemy) => ENEMY_NAMES[Number(e.enemyId.toString())] ?? `Enemy ${e.enemyId.toString()}`;
type Result = Finished & { mySide: number; mode: string };

export default function ArenaScreen() {
  const { w, snap } = useApp();
  const [picked, setPicked] = useState<string | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  if (!w || !snap) return <Panel title="Arena"><NeedWallet /></Panel>;

  const me = w.publicKey;
  const mine = (b: Battle) => b.challenger.equals(me) || b.opponent.equals(me);
  const live = snap.battles.filter((b) => mine(b) && (b.status === "active" || b.status === "awaitingRandomness"));
  const myOpen = snap.battles.filter((b) => b.status === "open" && b.challenger.equals(me));
  const free = snap.mine.filter((c) => !c.listed && !c.inBattle);
  const fighter = free.find((c) => c.pk.toBase58() === picked) ?? free[0] ?? null;

  return (
    <>
      {result && (
        <div className="notice" style={{ borderColor: result.winner === result.mySide ? "var(--up)" : "var(--down)" }}>
          {result.winner === result.mySide
            ? <><b className="up">Victory.</b> You won <span className="num">{result.payout.toFixed(2)}</span> MONO in {result.turns} turns.</>
            : <><b className="down">Defeat.</b> The battle ended after {result.turns} turns.</>}{" "}
          <button className="btn2" style={{ minHeight: 24 }} onClick={() => setResult(null)}>Dismiss</button>
        </div>
      )}
      {live.map((b) => <BattleView key={b.pk.toBase58()} b={b} onFinish={(f) => setResult({ ...f, mySide: b.challenger.equals(me) ? 0 : 1, mode: b.mode })} />)}
      <div className="cols">
        <Panel title="Choose a fighter" right={<span className="dim">{free.length} ready</span>}>
          {free.length ? (
            <div className="grid">{free.map((c) => <CharCard key={c.pk.toBase58()} c={c} selected={c === fighter} onSelect={() => setPicked(c.pk.toBase58())} />)}</div>
          ) : <div className="empty">No free monomons. Pull one, or cancel a listing.</div>}
        </Panel>
        <PvpPanel fighter={fighter} myOpen={myOpen} />
      </div>
      <PvePanel fighter={fighter} />
    </>
  );
}

function PvpPanel({ fighter, myOpen }: { fighter: Character | null; myOpen: Battle[] }) {
  const { w, snap, busy, run } = useApp();
  const [wager, setWager] = useState(10);
  const [target, setTarget] = useState("");
  const me = w!.publicKey;
  const open = snap!.battles.filter((b) => b.status === "open" && !b.challenger.equals(me) && (!b.target || b.target.equals(me)));
  let targetKey: PublicKey | null = null;
  let targetOk = true;
  if (target.trim()) { try { targetKey = new PublicKey(target.trim()); } catch { targetOk = false; } }

  return (
    <Panel title="PvP challenges" right={<span className="dim">{snap!.config ? snap!.config.battleFeeBps / 100 : 0}% fee</span>}>
      <div className="label">Wager</div>
      <div className="field"><input className="num" type="number" min={1} value={wager} onChange={(e) => setWager(Number(e.target.value))} aria-label="Wager in MONO" /><span>MONO</span></div>
      <div className="field"><input placeholder="Opponent address (optional)" value={target} onChange={(e) => setTarget(e.target.value)} aria-label="Opponent address" /></div>
      <button className="btn" disabled={busy || !fighter || wager <= 0 || !targetOk || wager > snap!.mono}
        onClick={() => run("Create challenge", () => createChallenge(w!, fighter!, wager, targetKey))}>
        {!targetOk ? "Invalid address" : fighter ? `Challenge with ${TIERS[fighter.tier]} ${short(fighter.pk)}` : "Pick a fighter"}
      </button>
      {myOpen.map((b) => (
        <div className="row" key={b.pk.toBase58()} style={{ justifyContent: "space-between" }}>
          <span className="dim">Your challenge · <span className="num">{mono(b.wager)}</span> MONO{b.target ? ` · for ${short(b.target)}` : ""}</span>
          <button className="btn2 danger" disabled={busy} onClick={() => run("Cancel challenge", () => cancelChallenge(w!, b))}>Cancel</button>
        </div>
      ))}
      <div className="label" style={{ marginTop: 8 }}>Open challenges</div>
      {open.length ? (
        <table><tbody>
          {open.map((b) => {
            const c = snap!.characters.get(b.challengerChar.toBase58());
            return (
              <tr key={b.pk.toBase58()}>
                <td>{c && <span className={`tier t${c.tier}`}>{TIERS[c.tier]}</span>} <span className="num dim">{short(b.challenger)}</span></td>
                <td className="r num">{mono(b.wager)} MONO</td>
                <td className="r"><button className="btn2" disabled={busy || !fighter || mono(b.wager) > snap!.mono} onClick={() => run("Accept challenge", () => acceptChallenge(w!, b, fighter!))}>Accept</button></td>
              </tr>
            );
          })}
        </tbody></table>
      ) : <div className="empty">No open challenges.</div>}
    </Panel>
  );
}

function PvePanel({ fighter }: { fighter: Character | null }) {
  const { w, snap, busy, run } = useApp();
  const [wagers, setWagers] = useState<Record<number, number>>({});
  return (
    <Panel title="PvE enemies" right={<span className="dim">Each enemy only fights characters up to its tier</span>}>
      <table>
        <thead><tr><th>Enemy</th><th>Stats</th><th>Max tier</th><th className="r">Reward</th><th className="r">Wager</th><th /></tr></thead>
        <tbody>
          {snap!.enemies.map((e) => {
            const [lo, hi] = [mono(e.minWager), mono(e.maxWager)];
            const wager = wagers[e.maxTier] ?? lo;
            const tooStrong = !!fighter && fighter.tier > e.maxTier;
            return (
              <tr key={e.pk.toBase58()}>
                <td><div className="row"><Sprite name="golem" size={32} color={TIER_COLOR[e.maxTier]} />{enemyName(e)}</div></td>
                <td style={{ minWidth: 180 }}><StatGrid stats={e.stats} /></td>
                <td><span className={`tier t${e.maxTier}`}>{TIERS[e.maxTier]}</span></td>
                <td className="r num">+{(e.rewardBps / 100).toFixed(1)}%</td>
                <td className="r" style={{ width: 130 }}>
                  <div className="field" style={{ minHeight: 32 }}>
                    <input className="num" type="number" min={lo} max={hi} value={wager} onChange={(ev) => setWagers({ ...wagers, [e.maxTier]: Number(ev.target.value) })} aria-label={`Wager against ${enemyName(e)}`} />
                  </div>
                  <div className="label">{lo} to {hi}</div>
                </td>
                <td className="r">
                  <button className="btn2" disabled={busy || !fighter || tooStrong || wager < lo || wager > hi || wager > snap!.mono}
                    title={tooStrong ? `${enemyName(e)} only fights ${TIERS[e.maxTier]} or lower` : undefined}
                    onClick={() => run(`Fight ${enemyName(e)}`, () => startPve(w!, fighter!, e, wager))}>
                    {tooStrong ? "Tier too high" : "Fight"}
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {!snap!.enemies.length && <div className="empty">No enemies on this cluster.</div>}
    </Panel>
  );
}

function Fighter({ name, tier, stats, hp, guarding, turn, sprite }: { name: string; tier: number; stats?: Stats; hp: number; guarding: boolean; turn: boolean; sprite?: "golem" }) {
  return (
    <div className={`fighter${turn ? " turn" : ""}`}>
      {sprite ? <Sprite name={sprite} size={96} color={TIER_COLOR[tier]} /> : <CharSprite tier={tier} size={96} />}
      <div><b>{name}</b> {guarding && <span className="tag">Guarding</span>}</div>
      <div style={{ width: "100%", maxWidth: 240 }}>
        <div className="row" style={{ justifyContent: "space-between", fontSize: 12 }}><span className="dim">HP</span><span className="num">{hp} / {stats?.hp ?? "?"}</span></div>
        <Bar value={hp} max={stats?.hp ?? hp} color={hp / (stats?.hp ?? hp) > 0.3 ? "var(--up)" : "var(--down)"} />
      </div>
      {stats && <div style={{ width: "100%", maxWidth: 240 }}><StatGrid stats={stats} /></div>}
    </div>
  );
}

function BattleView({ b, onFinish }: { b: Battle; onFinish: (f: Finished) => void }) {
  const { w, snap, busy, run } = useApp();
  const mySide = b.challenger.equals(w!.publicKey) ? 0 : 1;
  const myChar = snap!.characters.get((mySide === 0 ? b.challengerChar : b.opponentChar).toBase58());
  const pve = b.mode === "pve";
  const enemy = pve ? snap!.enemies.find((e) => e.pk.equals(b.enemy)) : undefined;
  const foe = pve ? undefined : snap!.characters.get((mySide === 0 ? b.opponentChar : b.challengerChar).toBase58());
  const slotsLeft = Number(b.deadlineSlot.toString()) - snap!.slot;
  const myTurn = pve || b.toMove === mySide;
  const awaiting = b.status === "awaitingRandomness";
  const finish = (f: Finished | null | undefined) => { if (f) onFinish(f); };

  const act = (move: number) => run(MOVES[move], async (stage) => finish(pve ? await pveRound(w!, b, move, stage) : await takeTurn(w!, b, move)));

  return (
    <Panel title={pve ? `PvE vs ${enemy ? enemyName(enemy) : "enemy"}` : "PvP duel"}
      right={<span className="dim num">turn {b.turn} · {mono(b.wager)} MONO · {slotsLeft > 0 ? `${Math.round(slotsLeft * 0.4)}s left` : "timed out"}</span>}>
      <div className="fighters">
        {myChar && <Fighter name={`You · ${TIERS[myChar.tier]}`} tier={myChar.tier} stats={myChar.stats} hp={b.hp[mySide]} guarding={b.guarding[mySide]} turn={!pve && b.toMove === mySide} />}
        <div className="vs">VS</div>
        {pve
          ? <Fighter name={enemy ? enemyName(enemy) : "Enemy"} tier={enemy?.maxTier ?? 0} stats={enemy?.stats} hp={b.hp[1]} guarding={b.guarding[1]} turn={false} sprite="golem" />
          : <Fighter name={foe ? `${short(mySide === 0 ? b.opponent : b.challenger)} · ${TIERS[foe.tier]}` : "Opponent"} tier={foe?.tier ?? 0} stats={foe?.stats} hp={b.hp[1 - mySide]} guarding={b.guarding[1 - mySide]} turn={b.toMove !== mySide} />}
      </div>
      {awaiting ? (
        <button className="btn" disabled={busy} onClick={() => run("Resolve round", async (stage) => finish(await resolvePve(w!, b, b.pendingRandomness, stage)))}>Resolve round</button>
      ) : myTurn && slotsLeft > 0 ? (
        <div className="row">
          {MOVES.map((name, i) => (
            <button key={name} className={i === 0 ? "btn" : "btn2"} style={{ flex: 1, minHeight: 44 }} disabled={busy || (i === 1 && b.specialUsed[mySide])} onClick={() => act(i)}>
              {name}{i === 1 && b.specialUsed[mySide] ? " (used)" : ""}
            </button>
          ))}
        </div>
      ) : (
        <div className="row" style={{ justifyContent: "space-between" }}>
          <span className="dim">{slotsLeft > 0 ? "Waiting for your opponent's move." : myTurn ? "You ran out of time. Claiming the timeout settles your loss." : "Your opponent ran out of time. Claim the pot."}</span>
          {slotsLeft <= 0 && <button className="btn2" disabled={busy} onClick={() => run("Claim timeout", async () => finish(await claimTimeout(w!, b)))}>Claim timeout</button>}
        </div>
      )}
      <div className="label">Attack deals ATK minus half the target's DEF. Special doubles ATK, once per battle. Guard halves the next hit.{pve ? " The enemy's move comes from the oracle." : ""}</div>
    </Panel>
  );
}
