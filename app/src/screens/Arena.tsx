import { useEffect, useRef, useState, type ReactNode } from "react";
import { PublicKey } from "@solana/web3.js";
import { useApp, NeedWallet } from "../App";
import { MOVES, acceptChallenge, cancelChallenge, claimTimeout, createChallenge, pveRound, resolvePve, startPve, takeTurn } from "../actions";
import { TIERS, mono, short, type Battle, type Character, type Enemy, type Finished } from "../chain";
import { CharCard, CharSprite, EnemySprite, Panel, StatGrid, monsterName } from "../ui";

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
  const free = snap.mine.filter((c) => !c.listed && !c.inBattle).sort((x, y) => x.tier - y.tier);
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
        {!targetOk ? "Invalid address" : fighter ? `Challenge with ${monsterName(fighter)} (${TIERS[fighter.tier]})` : "Pick a fighter"}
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
                <td><div className="row"><EnemySprite id={Number(e.enemyId.toString())} tier={e.maxTier} size={40} />{enemyName(e)}</div></td>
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

const EMBERS = Array.from({ length: 16 }, (_, i) => ({ left: (i * 37) % 100, delay: (i * 1.7) % 9, dur: 7 + (i * 5) % 6 }));
const SLOTS = [{ move: 0, key: "1", icon: "\u2694" }, { move: 2, key: "2", icon: "\u26E8" }, { move: 1, key: "3", icon: "\u2726" }];

function Backdrop() {
  return (
    <svg className="crypt" viewBox="0 0 1440 560" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <defs>
        <radialGradient id="glass" cx="50%" cy="50%" r="50%"><stop offset="0" stopColor="#c9d4f0" /><stop offset=".45" stopColor="#6d6fa8" /><stop offset=".8" stopColor="#4a1f3a" /><stop offset="1" stopColor="#1a0d14" /></radialGradient>
        <linearGradient id="beam" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#b8c8f0" stopOpacity=".2" /><stop offset="1" stopColor="#b8c8f0" stopOpacity="0" /></linearGradient>
        <linearGradient id="pil" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stopColor="#0c0a09" /><stop offset=".5" stopColor="#3a322b" /><stop offset="1" stopColor="#0c0a09" /></linearGradient>
        <linearGradient id="floor" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#1d1816" /><stop offset="1" stopColor="#060504" /></linearGradient>
      </defs>
      <path d="M0 60H1440M0 130H1440M0 200H1440M0 270H1440M0 340H1440" stroke="rgba(0,0,0,.45)" />
      <g stroke="#2c2522" strokeWidth="3" fill="#080606">
        <path d="M40 400V210Q40 110 150 70Q260 110 260 210V400z" />
        <path d="M1180 400V210Q1180 110 1290 70Q1400 110 1400 210V400z" />
        <path d="M330 400V250Q330 190 410 150Q490 190 490 250V400z" />
        <path d="M950 400V250Q950 190 1030 150Q1110 190 1110 250V400z" />
      </g>
      <path d="M560 400V220Q560 60 720 8Q880 60 880 220V400" fill="none" stroke="#2c2522" strokeWidth="10" />
      <circle cx="720" cy="170" r="96" fill="#120e0c" />
      <circle cx="720" cy="170" r="88" fill="url(#glass)" opacity=".85" />
      <g stroke="#120e0c" strokeWidth="5" fill="none">
        <path d="M720 82V258M632 170H808M658 108L782 232M782 108L658 232" />
        <circle cx="720" cy="170" r="88" strokeWidth="7" /><circle cx="720" cy="170" r="34" />
      </g>
      <circle cx="720" cy="170" r="99" fill="none" stroke="#3d342e" strokeWidth="2" />
      <path d="M650 230L790 230L1000 470L440 470z" fill="url(#beam)" />
      <rect x="280" y="30" width="40" height="370" fill="url(#pil)" /><rect x="1120" y="30" width="40" height="370" fill="url(#pil)" />
      <rect x="0" y="0" width="28" height="400" fill="url(#pil)" /><rect x="1412" y="0" width="28" height="400" fill="url(#pil)" />
      <rect x="0" y="400" width="1440" height="160" fill="url(#floor)" />
      <path d="M0 400H1440" stroke="#3d342e" strokeWidth="2" />
    </svg>
  );
}

function Sigil({ color }: { color: string }) {
  return (
    <svg className="sigil" viewBox="0 0 380 110" aria-hidden="true">
      <ellipse cx="190" cy="55" rx="188" ry="54" fill={color} opacity=".18" />
      <g fill="none" stroke={color}>
        <ellipse cx="190" cy="55" rx="160" ry="40" strokeWidth="2" opacity=".8" />
        <ellipse cx="190" cy="55" rx="140" ry="34" strokeDasharray="2 9" opacity=".55" />
        <ellipse cx="190" cy="55" rx="104" ry="25" strokeWidth="1.5" opacity=".7" />
        <path d="M190 15L292 70H88z M190 95L88 40H292z" opacity=".45" />
      </g>
    </svg>
  );
}

type LogLine = { id: number; text: string; kind: "dmg" | "sp" | "gd" | "sys" };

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

  const foeSide = 1 - mySide;
  const foeLabel = pve ? (enemy ? enemyName(enemy) : "Enemy") : foe ? monsterName(foe) : "Opponent";
  const foeTag = pve ? null : short(mySide === 0 ? b.opponent : b.challenger);
  const myMax = myChar?.stats.hp ?? b.hp[mySide];
  const foeMax = (pve ? enemy?.stats : foe?.stats)?.hp ?? b.hp[foeSide];
  const myHp = b.hp[mySide], foeHp = b.hp[foeSide];
  const myGuard = b.guarding[mySide], foeGuard = b.guarding[foeSide];
  const spent = b.specialUsed[mySide];
  const pct = (v: number, m: number) => `${Math.max(0, Math.min(100, (v / Math.max(m, 1)) * 100))}%`;

  const [log, setLog] = useState<LogLine[]>([{ id: 0, text: "The duel begins.", kind: "sys" }]);
  const prev = useRef(b);
  const sig = `${b.hp}|${b.specialUsed}|${b.guarding}|${b.turn}`;
  useEffect(() => {
    const p = prev.current;
    prev.current = b;
    const add: Omit<LogLine, "id">[] = [];
    for (const s of [0, 1]) {
      const who = s === mySide ? "You" : foeLabel;
      if (!p.specialUsed[s] && b.specialUsed[s]) add.push({ text: `${who} unleash${s === mySide ? "" : "es"} a Special`, kind: "sp" });
      if (!p.guarding[s] && b.guarding[s]) add.push({ text: `${who} raise${s === mySide ? "" : "s"} a guard`, kind: "gd" });
      if (p.hp[s] > b.hp[s]) add.push({ text: `${s === mySide ? "You take" : `${foeLabel} takes`} ${p.hp[s] - b.hp[s]} damage`, kind: "dmg" });
    }
    if (add.length) setLog((l) => [...l, ...add.map((a, i) => ({ ...a, id: l.length + i + 1 }))].slice(-6));
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sig]);

  const canAct = !awaiting && myTurn && slotsLeft > 0 && !busy;
  useEffect(() => {
    if (!canAct) return;
    const on = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).closest("input, textarea")) return;
      const s = SLOTS.find((x) => x.key === e.key);
      if (s && !(s.move === 1 && spent)) act(s.move);
    };
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [canAct, spent, b]);

  const secs = slotsLeft > 0 ? `${Math.round(slotsLeft * 0.4)}s left` : "timed out";
  const turnText = awaiting ? "Fate is deciding" : myTurn ? "Your turn" : "Opponent's turn";

  return (
    <section className="stage">
      <Backdrop />
      <div className="embers" aria-hidden="true">{EMBERS.map((e, i) => <i key={i} style={{ left: `${e.left}%`, animationDelay: `${e.delay}s`, animationDuration: `${e.dur}s` }} />)}</div>

      <div className="nameplate">
        <div className="portrait">{myChar && <CharSprite c={myChar} size={52} />}</div>
        <div className="np-body">
          <div className="np-name">You &middot; {myChar ? monsterName(myChar) : "Monomon"} {myGuard && <span className="chip guard">Guarding</span>}</div>
          <div className="hpbar"><div style={{ width: pct(myHp, myMax) }} /></div>
          <div className="np-num num">{myHp} / {myMax}</div>
        </div>
      </div>

      <div className="boss">
        <div className="boss-name">{foeLabel} {foeTag && <span className="boss-tag num">{foeTag}</span>} {foeGuard && <span className="chip guard">Guarding</span>}</div>
        <div className="bossbar"><div style={{ width: pct(foeHp, foeMax) }} /><span className="num">{foeHp} / {foeMax}</span></div>
      </div>

      <div className="plaque">
        <div className="plaque-title">{pve ? `PvE vs ${enemy ? enemyName(enemy) : "enemy"}` : "PvP duel"}</div>
        <div className="plaque-sub num">turn {b.turn} &middot; {mono(b.wager)} MONO &middot; {secs}</div>
      </div>

      <div className="arena">
        <div className={`duelist me${myTurn && !awaiting ? " active" : ""}`}>
          <Sigil color="#8fe8c0" />
          {myChar && <CharSprite c={myChar} size={220} />}
        </div>
        <div className={`duelist foe${!myTurn ? " active" : ""}`}>
          <Sigil color="#ff6a52" />
          {pve
            ? <EnemySprite id={enemy ? Number(enemy.enemyId.toString()) : -1} tier={enemy?.maxTier ?? 0} size={220} />
            : foe && <CharSprite c={foe} size={220} />}
        </div>
      </div>

      <div className="combatlog" aria-live="polite">
        {log.map((l) => <div key={l.id} className={l.kind}>{l.text}</div>)}
      </div>
      <div className="turnflag">{turnText}</div>

      <div className="dock">
        <div className="orb hp" title={`HP ${myHp} / ${myMax}`}>
          <div className="orb-fill" style={{ height: pct(myHp, myMax) }} />
          <span className="num">{myHp}</span>
        </div>
        <div className="center">
          {awaiting ? (
            <button className="btn" disabled={busy} onClick={() => run("Resolve round", async (stage) => finish(await resolvePve(w!, b, b.pendingRandomness, stage)))}>Resolve round</button>
          ) : myTurn && slotsLeft > 0 ? (
            <div className="slots">
              {SLOTS.map(({ move, key, icon }) => {
                const locked = move === 1 && spent;
                const label = locked ? "Special (used)" : MOVES[move];
                return (
                  <button key={move} className={`slot${move === 2 && myGuard ? " on" : ""}${locked ? " locked" : ""}`} aria-label={label} disabled={busy || locked} onClick={() => act(move)}>
                    <span className="ico" aria-hidden="true">{icon}</span>
                    <span className="sname" aria-hidden="true">{MOVES[move]}</span>
                    <span className="key" aria-hidden="true">{key}</span>
                    {locked && <span className="sub" aria-hidden="true">spent</span>}
                    {move === 2 && myGuard && <span className="sub" aria-hidden="true">raised</span>}
                  </button>
                );
              })}
            </div>
          ) : (
            <div className="wait">
              <span>{slotsLeft > 0 ? "Waiting for your opponent's move." : myTurn ? "You ran out of time. Claiming the timeout settles your loss." : "Your opponent ran out of time. Claim the pot."}</span>
              {slotsLeft <= 0 && <button className="btn" disabled={busy} onClick={() => run("Claim timeout", async () => finish(await claimTimeout(w!, b)))}>Claim timeout</button>}
            </div>
          )}
          <div className="hint">Attack: ATK minus half DEF. Guard halves the next hit. Special doubles ATK, once per battle.{pve ? " The enemy's move comes from the oracle." : ""}</div>
        </div>
        <div className={`orb sp${spent ? " spent" : ""}`} title={spent ? "Special spent" : "Special ready"}>
          <div className="orb-fill" style={{ height: spent ? "6%" : "100%" }} />
          <span>{spent ? "Spent" : "Ready"}</span>
        </div>
      </div>
    </section>
  );
}
