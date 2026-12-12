import { useEffect, useRef, useState } from "react";
import { PublicKey } from "@solana/web3.js";
import { useApp, NeedWallet } from "../App";
import { MOVES, acceptChallenge, cancelChallenge, claimTimeout, createChallenge, pveRound, resolvePve, startPve, takeTurn, type Finished, type MoveName } from "../actions";
import { HeroArt } from "../HeroCard";
import { abilityText, describeEffect, heroMeta, rarityClass } from "../heroes";
import { Backdrop, EMBERS, Sigil } from "./stage";
import { MAX_TURNS, period, who, type Battle, type Character, type Duel, type Enemy, type Hero, type Side, type Snapshot } from "../v4";
import "./arena.css";

const nameOf = (id: number) => heroMeta(id).name;
const STAR_NAME: Record<number, string> = { 3: "3★", 4: "4★", 5: "5★" };
type Result = Finished & { mySide: number; pve: boolean };

export default function ArenaScreen() {
  const { w, snap } = useApp();
  const [picked, setPicked] = useState<string | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [open, setOpen] = useState(false);
  if (!w || !snap) return <div className="gx-empty gx"><NeedWallet /></div>;

  const me = w.publicKey;
  const live = snap.battles.filter((b) => (b.challenger.equals(me) || b.opponent.equals(me)) && (b.status === "active" || b.status === "awaitingRandomness"));
  const myOpen = snap.battles.filter((b) => b.status === "open" && b.challenger.equals(me));
  const free = snap.mine.filter((c) => !c.listed && !c.inBattle).sort((x, y) => (snap.heroes.get(y.heroId)?.stars ?? 0) - (snap.heroes.get(x.heroId)?.stars ?? 0));
  const fighter = free.find((c) => c.pk.toBase58() === picked) ?? free[0] ?? null;

  return (
    <div className="gx ar">
      {result && (
        <div className={`ar-result ${result.winner === result.mySide ? "win" : "lose"}`} role="status">
          {result.winner === result.mySide
            ? <><b>Victory.</b> You won <span className="num">{result.pve ? result.payout.toFixed(0) : result.payout.toFixed(2)}</span> {result.pve ? "Stardust" : "MONO"} in {result.turns} turns.</>
            : <><b>Defeat.</b> The battle ended after {result.turns} turns.</>}
          <button className="gx-btn ghost sm" onClick={() => setResult(null)}>Dismiss</button>
        </div>
      )}
      {live.map((b) => <BattleStage key={b.pk.toBase58()} b={b} onFinish={(f) => setResult({ ...f, mySide: b.challenger.equals(me) ? 0 : 1, pve: b.mode === "pve" })} />)}
      <section className="gx-panel">
        <div className="gx-head"><h2>Fighter</h2><span className="rule" /><span className="meta">{free.length} ready</span></div>
        {free.length ? (
          <details className="mt-bringbox ar-fighterbox" open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
            <summary>
              {fighter && (() => { const h = snap.heroes.get(fighter.heroId); return h && <><HeroArt id={h.id} size={40} stars={h.stars} /><span className="mt-chosen"><b>{heroMeta(h.id).name}</b>&nbsp;<span className="num dim">{STAR_NAME[h.stars]} · #{fighter.serial}</span></span></>; })()}
              <span className={`gx-btn sm ${open ? "" : "ghost"}`}>{open ? "Save" : "Change"}</span>
            </summary>
          <div className="ar-roster">
            {free.map((c) => {
              const hero = snap.heroes.get(c.heroId);
              return hero && (
                <button key={c.pk.toBase58()} className={`ar-pick ${rarityClass(hero.stars)}`} aria-pressed={c === fighter} data-hero={c.heroId} onClick={() => setPicked(c.pk.toBase58())}>
                  <HeroArt id={hero.id} size={72} stars={hero.stars} />
                  <b>{heroMeta(hero.id).name}</b>
                  <span className="num">{STAR_NAME[hero.stars]} · #{c.serial}</span>
                </button>
              );
            })}
          </div>
          </details>
        ) : <div className="gx-empty">No free heroes. Summon one, or cancel a listing.</div>}
      </section>
      <div className="ar-cols">
        <PvpPanel fighter={fighter} myOpen={myOpen} />
        <PvePanel fighter={fighter} />
      </div>
    </div>
  );
}

function PvpPanel({ fighter, myOpen }: { fighter: Character | null; myOpen: Battle[] }) {
  const { w, snap, busy, run } = useApp();
  const tables = snap!.config?.tables ?? [];
  const [wager, setWager] = useState(tables[0]?.stake ?? 0);
  const [target, setTarget] = useState("");
  const me = w!.publicKey;
  const open = snap!.battles.filter((b) => b.status === "open" && !b.challenger.equals(me) && (!b.target || b.target.equals(me)));
  let targetKey: PublicKey | null = null;
  let targetOk = true;
  if (target.trim()) { try { targetKey = new PublicKey(target.trim()); } catch { targetOk = false; } }
  const heroName = fighter ? heroMeta(fighter.heroId).name : null;

  return (
    <section className="gx-panel">
      <div className="gx-head"><h2>Duels</h2><span className="rule" /><span className="meta">winner takes the pot less the table's rake</span></div>
      <label className="ar-label" htmlFor="wager">Table</label>
      <StakePicker id="wager" value={wager} onChange={setWager} label="Wager in MONO" />
      <div className="mk-field"><input placeholder="Opponent address (optional)" value={target} onChange={(e) => setTarget(e.target.value)} aria-label="Opponent address" /></div>
      <button className="gx-btn" disabled={busy || !fighter || wager <= 0 || !targetOk || wager > snap!.mono} onClick={() => run("Create challenge", () => createChallenge(w!, fighter!, wager, targetKey))}>
        {!targetOk ? "Invalid address" : heroName ? `Challenge with ${heroName.split(" ")[0]}` : "Pick a fighter"}
      </button>
      {myOpen.map((b) => (
        <div className="ar-line" key={b.pk.toBase58()}>
          <span>Your challenge · <span className="num">{b.wager}</span> MONO{b.target ? ` · for ${who(snap, b.target)}` : ""}</span>
          <button className="gx-btn danger sm" disabled={busy} onClick={() => run("Cancel challenge", () => cancelChallenge(w!, b))}>Cancel</button>
        </div>
      ))}
      <div className="ar-label">Open challenges</div>
      {open.length ? open.map((b) => {
        const c = snap!.characters.get(b.challengerChar.toBase58());
        return (
          <div className="ar-line" key={b.pk.toBase58()}>
            <span>{c ? heroMeta(c.heroId).name : "Hero"} <span className="num dim">{who(snap, b.challenger)}</span> · <span className="num">{b.wager}</span> MONO</span>
            <button className="gx-btn ghost sm" disabled={busy || !fighter || b.wager > snap!.mono} onClick={() => run("Accept challenge", () => acceptChallenge(w!, snap!, b, fighter!))}>Accept</button>
          </div>
        );
      }) : <div className="gx-empty">No open challenges.</div>}
    </section>
  );
}

/** The config's wager tables, as a select. `free` adds a stake-0 friendly. */
export function StakePicker({ id, value, onChange, label, free }: { id?: string; value: number; onChange: (stake: number) => void; label: string; free?: boolean }) {
  const { snap } = useApp();
  const c = snap?.config;
  const rake = (stake: number, bps: number) => Math.min((stake * 2 * bps) / 10_000, c?.rakeCap ?? Infinity);
  return (
    <div className="mk-field">
      <select id={id} className="num" value={value} onChange={(e) => onChange(Number(e.target.value))} aria-label={label}>
        {free && <option value={0}>Friendly · free</option>}
        {c?.tables.map((t) => <option key={t.stake} value={t.stake} disabled={t.stake > (snap?.mono ?? 0)}>{t.stake} MONO a side · {rake(t.stake, t.rakeBps)} rake</option>)}
      </select>
    </div>
  );
}

function PvePanel({ fighter }: { fighter: Character | null }) {
  const { w, snap, busy, run } = useApp();
  const fighterStars = fighter ? snap!.heroes.get(fighter.heroId)?.stars ?? 3 : 0;
  const cap = snap!.config?.pveCap ?? 0;
  const p = snap!.player;
  const left = Math.max(0, cap - (p && p.pvePeriod === period(Date.now() / 1000) ? p.pveWon : 0));
  return (
    <section className="gx-panel">
      <div className="gx-head"><h2>Enemies</h2><span className="rule" /><span className="meta">free to fight · <span className="num" data-pve-left={left}>{left}</span> of {cap} Stardust left this month</span></div>
      {snap!.enemies.map((e) => {
        const hero = snap!.heroes.get(e.heroId);
        const tooStrong = fighterStars > e.maxStars;
        return (
          <div className="ar-enemy" key={e.pk.toBase58()} data-enemy={e.enemyId}>
            {hero && <HeroArt id={hero.id} size={56} stars={hero.stars} />}
            <div>
              <b>{nameOf(e.heroId)}</b> <span className="dim">up to {STAR_NAME[e.maxStars]}</span>
              {hero && <div className="num dim ar-stats">HP {hero.stats.hp} · ATK {hero.stats.atk} · DEF {hero.stats.def} · SPD {hero.stats.spd}</div>}
              <div className="dim ar-stats" data-reward={e.reward}>Win pays ✧ {Math.min(e.reward, left)} Stardust{e.reward > left ? ` (cap reached, normally ${e.reward})` : ""}</div>
            </div>
            <div className="ar-fight">
              <button className="gx-btn ghost sm" disabled={busy || !fighter || tooStrong} title={tooStrong ? `${nameOf(e.heroId)} only fights ${STAR_NAME[e.maxStars]} or lower` : undefined}
                onClick={() => run(`Fight ${nameOf(e.heroId)}`, () => startPve(w!, fighter!, e))}>{tooStrong ? "Too strong" : "Fight"}</button>
            </div>
          </div>
        );
      })}
      {!snap!.enemies.length && <div className="gx-empty">No enemies on this chain.</div>}
    </section>
  );
}

// ---------- battle ----------
type LogLine = { id: number; text: string; kind: "dmg" | "sp" | "gd" | "sys" };

/** What changed between two snapshots of a duel, as log lines. The program emits no per-move event, so the move is inferred from the diff. */
function diffLog(p: Duel, n: Duel, names: [string, string], moveBy?: MoveName): Omit<LogLine, "id">[] {
  const out: Omit<LogLine, "id">[] = [];
  const turns = n.turns - p.turns;
  if (turns <= 0) return out;
  if (turns > 1) out.push({ text: `${turns} turns passed.`, kind: "sys" });
  const actor = p.toMove;
  const a = n.sides[actor], pa = p.sides[actor];
  const move: MoveName | null = turns !== 1 ? null : moveBy ?? (a.guarding && !pa.guarding ? "Guard" : a.skillCd > pa.skillCd ? "Skill" : a.energy < pa.energy ? "Burst" : "Basic");
  if (move) out.push({ text: `${names[actor]} uses ${move}.`, kind: move === "Guard" ? "gd" : move === "Burst" ? "sp" : "sys" });
  for (const s of [0, 1] as const) {
    const [ps, ns] = [p.sides[s], n.sides[s]];
    const lost = ps.hp - ns.hp, shielded = ps.shield - ns.shield;
    if (lost > 0) out.push({ text: `${names[s]} loses ${lost} HP${shielded > 0 ? ` and ${shielded} shield` : ""}.`, kind: "dmg" });
    else if (lost < 0) out.push({ text: `${names[s]} recovers ${-lost} HP.`, kind: "gd" });
    else if (shielded > 0) out.push({ text: `${names[s]}'s shield absorbs ${shielded}.`, kind: "gd" });
    if (ns.shield > ps.shield) out.push({ text: `${names[s]} gains ${ns.shield - ps.shield} shield.`, kind: "gd" });
    if (ns.dotTurns > ps.dotTurns) out.push({ text: `${names[s]} is burning for ${ns.dotTurns} turn${ns.dotTurns === 1 ? "" : "s"}.`, kind: "dmg" });
    if (ns.stun > ps.stun) out.push({ text: `${names[s]} is stunned.`, kind: "sp" });
  }
  return out;
}

const pct = (v: number, m: number) => `${Math.max(0, Math.min(100, (v / Math.max(m, 1)) * 100))}%`;
const modText = (label: string, m: { bps: number; turns: number }) => (m.turns > 0 && m.bps ? `${label} ${m.bps > 0 ? "+" : ""}${m.bps / 100}% (${m.turns}t)` : null);

function Chips({ s }: { s: Side }) {
  const chips = [
    s.guarding && "Guarding", s.stun > 0 && "Stunned", s.stunImmune && "Stun immune", s.dotTurns > 0 && `Burning ${s.dotDmg}/turn (${s.dotTurns}t)`,
    modText("ATK", s.atk), modText("DEF", s.def),
  ].filter(Boolean) as string[];
  return <div className="chips" aria-label="Status effects">{chips.map((c) => <span key={c} className={`chip${c.startsWith("Guard") ? " guard" : ""}`}>{c}</span>)}</div>;
}

const ICON: Record<MoveName, string> = { Basic: "⚔", Skill: "✦", Burst: "☄", Guard: "⛨" };

function BattleStage({ b, onFinish }: { b: Battle; onFinish: (f: Finished) => void }) {
  const { w, snap, busy, run } = useApp();
  const s = snap as Snapshot;
  const mySide = b.challenger.equals(w!.publicKey) ? 0 : 1;
  const pve = b.mode === "pve";
  const enemy: Enemy | undefined = pve ? s.enemies.find((e) => e.pk.equals(b.enemy)) : undefined;
  const myChar = s.characters.get((mySide === 0 ? b.challengerChar : b.opponentChar).toBase58());
  const foeChar = pve ? undefined : s.characters.get((mySide === 0 ? b.opponentChar : b.challengerChar).toBase58());
  const myHero: Hero | undefined = myChar && s.heroes.get(myChar.heroId);
  const foeHero: Hero | undefined = s.heroes.get(pve ? enemy?.heroId ?? -1 : foeChar?.heroId ?? -1);
  const me = b.duel.sides[mySide], foe = b.duel.sides[1 - mySide];
  const awaiting = b.status === "awaitingRandomness";
  const myTurn = pve || b.duel.toMove === mySide;
  const slotsLeft = b.deadlineSlot - s.slot;
  const myName = myHero ? heroMeta(myHero.id).name : "You";
  const foeName = foeHero ? nameOf(foeHero.id) : "Opponent";
  const names: [string, string] = mySide === 0 ? [myName, foeName] : [foeName, myName];
  const finish = (f: Finished | null | undefined) => { if (f) onFinish(f); };

  const [log, setLog] = useState<LogLine[]>([{ id: 0, text: "The duel begins.", kind: "sys" }]);
  const prev = useRef<Duel>(b.duel);
  const nextId = useRef(1);
  const sentMove = useRef<MoveName | undefined>(undefined);
  const sig = `${b.duel.turns}|${b.duel.sides[0].hp}|${b.duel.sides[1].hp}`;
  useEffect(() => {
    const add = diffLog(prev.current, b.duel, names, sentMove.current);
    prev.current = b.duel;
    sentMove.current = undefined;
    if (add.length) setLog((l) => [...l, ...add.map((a) => ({ ...a, id: nextId.current++ }))].slice(-8));
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sig]);

  const act = (move: MoveName) => { sentMove.current = move; return run(`${move}`, async (stage) => finish(pve ? await pveRound(w!, s, b, move, stage) : await takeTurn(w!, s, b, move))); };
  const lock = (move: MoveName): string | null => {
    if (!myHero) return null;
    if (move === "Skill" && me.skillCd > 0) return `cd ${me.skillCd}`;
    if (move === "Burst" && me.energy < myHero.kit.burst.cost) return `${me.energy}/${myHero.kit.burst.cost}`;
    return null;
  };
  const canAct = !awaiting && myTurn && slotsLeft > 0 && !busy;
  useEffect(() => {
    if (!canAct) return;
    const on = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).closest("input, textarea")) return;
      const move = MOVES[Number(e.key) - 1];
      if (move && !lock(move)) act(move);
    };
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [canAct, b]);

  const myMax = myHero?.stats.hp ?? me.hp, foeMax = foeHero?.stats.hp ?? foe.hp;
  const secs = slotsLeft > 0 ? `${Math.round(slotsLeft * 0.4)}s left` : "timed out";
  const kit = myHero?.kit;
  const slotText = (m: MoveName) => (kit && m !== "Guard" ? abilityText(kit[m.toLowerCase() as "basic" | "skill" | "burst"]) : "Halves the next hit, +15 energy");

  return (
    <section className="stage" data-battle={b.mode}>
      <Backdrop />
      <div className="embers" aria-hidden="true">{EMBERS.map((e, i) => <i key={i} style={{ left: `${e.left}%`, animationDelay: `${e.delay}s`, animationDuration: `${e.dur}s` }} />)}</div>

      <div className="nameplate">
        <div className="portrait">{myHero && <HeroArt id={myHero.id} size={58} stars={myHero.stars} />}</div>
        <div className="np-body">
          <div className="np-name">You · {myName}</div>
          <div className="hpbar"><div style={{ width: pct(me.hp, myMax) }} />{me.shield > 0 && <i className="shield" style={{ width: pct(me.shield, myMax) }} />}</div>
          <div className="np-num num">HP {me.hp} / {myMax}{me.shield > 0 ? ` · shield ${me.shield}` : ""}</div>
          <div className="energy" title={`Energy ${me.energy}`}><div style={{ width: `${me.energy}%` }} /></div>
          <Chips s={me} />
        </div>
      </div>

      <div className="boss">
        <div className="boss-name">{foeName} {!pve && <span className="boss-tag num">{who(snap, mySide === 0 ? b.opponent : b.challenger)}</span>}</div>
        <div className="bossbar"><div style={{ width: pct(foe.hp, foeMax) }} />{foe.shield > 0 && <i className="shield" style={{ width: pct(foe.shield, foeMax) }} />}<span className="num">{foe.hp} / {foeMax}{foe.shield > 0 ? ` · shield ${foe.shield}` : ""}</span></div>
        <div className="energy foe" title={`Energy ${foe.energy}`}><div style={{ width: `${foe.energy}%` }} /></div>
        <Chips s={foe} />
      </div>

      <div className="plaque">
        <div className="plaque-title">{pve ? `PvE vs ${foeName}` : "PvP duel"}</div>
        <div className="plaque-sub num">turn {b.duel.turns} of {MAX_TURNS} · {b.mode === "pve" ? "unstaked" : `${b.wager} MONO`} · {secs}</div>
      </div>

      <div className="arena">
        <div className={`duelist me${myTurn && !awaiting ? " active" : ""}`}><Sigil color="#8fe8c0" />{myHero && <HeroArt id={myHero.id} size={230} stars={myHero.stars} />}</div>
        <div className={`duelist foe${!myTurn ? " active" : ""}`}><Sigil color="#ff6a52" />{foeHero && <HeroArt id={foeHero.id} size={230} stars={foeHero.stars} />}</div>
      </div>

      <div className="combatlog" aria-live="polite" aria-label="Combat log">{log.map((l) => <div key={l.id} className={l.kind}>{l.text}</div>)}</div>
      <div className="turnflag">{awaiting ? "Fate is deciding" : myTurn ? "Your turn" : "Opponent's turn"}</div>

      <div className="dock">
        <div className="orb hp" title={`HP ${me.hp} / ${myMax}`}><div className="orb-fill" style={{ height: pct(me.hp, myMax) }} /><span className="num">{me.hp}</span></div>
        <div className="center">
          {awaiting ? (
            <button className="gx-btn" disabled={busy} onClick={() => run("Resolve round", async (stage) => finish(await resolvePve(w!, s, b, stage)))}>Resolve round</button>
          ) : myTurn && slotsLeft > 0 ? (
            <div className="slots">
              {MOVES.map((m, i) => {
                const locked = lock(m);
                return (
                  <button key={m} className={`slot${m === "Guard" && me.guarding ? " on" : ""}${locked ? " locked" : ""}`} data-move={m} aria-label={locked ? `${m} (${locked})` : m} title={slotText(m)} disabled={busy || !!locked} onClick={() => act(m)}>
                    <span className="ico" aria-hidden="true">{ICON[m]}</span>
                    <span className="sname" aria-hidden="true">{m}</span>
                    <span className="key" aria-hidden="true">{i + 1}</span>
                    {locked && <span className="sub" aria-hidden="true">{locked}</span>}
                  </button>
                );
              })}
            </div>
          ) : (
            <div className="wait">
              <span>{slotsLeft > 0 ? "Waiting for your opponent's move." : myTurn ? "You ran out of time. Claiming the timeout settles your loss." : "Your opponent ran out of time. Claim the pot."}</span>
              {slotsLeft <= 0 && <button className="gx-btn" disabled={busy} onClick={() => run("Claim timeout", async () => finish(await claimTimeout(w!, b)))}>Claim timeout</button>}
            </div>
          )}
          <div className="hint">{myHero && kit ? `Skill: ${describeEffect(kit.skill.effects[0])}, then ${kit.skill.cooldown} turn cooldown. Burst costs ${kit.burst.cost} energy.` : ""}{pve ? " The enemy's move comes from a future slot's hash." : ""}</div>
        </div>
        <div className="orb sp" title={`Energy ${me.energy}`}><div className="orb-fill" style={{ height: `${me.energy}%` }} /><span className="num">{me.energy}</span></div>
      </div>
    </section>
  );
}
