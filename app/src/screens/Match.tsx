import { useEffect, useRef, useState } from "react";
import { PublicKey } from "@solana/web3.js";
import { useApp, NeedWallet } from "../App";
import { cancelMatch, chooseReplacement, claimMatchTimeout, closeMatch, createMatch, joinMatch, lockIn, settleRanked, sideOf, stored, type Action, type Pick, type Rated } from "../arena3";
import { short } from "../chain";
import { HeroArt } from "../HeroCard";
import { abilityText, cap, heroMeta } from "../heroes";
import { ElementSigil } from "../ui";
import { FREE_SLOTS, REVEAL_SLOTS, matchup, who, type Arena, type Element, type Side, type Snap, type Snapshot } from "../v4";
import { EMBERS, Sigil } from "./stage";
import { StakePicker } from "./Arena";
import { BringPicker, PickPanel, emptyDraft, useBring, type PickDraft } from "./bring";
import "./arena.css";
import "./match.css";

const MOVES = ["Basic", "Skill", "Burst", "Guard"] as const;
const ICON = ["⚔", "✦", "☄", "⛨"];
const name = (s: Snap) => heroMeta(s.heroId).name;
const secs = (slots: number) => (slots > 0 ? `${Math.round(slots * 0.4)}s` : "0s");

export type Outcome = { match: Arena; mySide: number; rated: Rated | null };
let lastOutcome: Outcome | null = null;

/** How an element matchup reads: ×1.5 is super effective, ×0.75 resisted. */
export const effect = (atk: Element, def: Element) => {
  const m = matchup(atk, def);
  return m > 1 ? { text: "Super effective", cls: "se", x: m } : m < 1 ? { text: "Resisted", cls: "rs", x: m } : null;
};

export default function MatchScreen() {
  const { w, snap, busy, run } = useApp();
  const bring = useBring(snap ?? ({ mine: [], heroes: new Map() } as unknown as Snapshot));
  const [opp, setOpp] = useState("");
  const [stake, setStake] = useState(0);
  const [outcome, setOutcome] = useState<Outcome | null>(lastOutcome);
  if (!w || !snap) return <div className="gx-empty gx"><NeedWallet /></div>;
  const me = w.publicKey;
  let oppKey: PublicKey | null = null;
  try { oppKey = opp.trim() ? new PublicKey(opp.trim()) : null; } catch { /* shown as invalid */ }
  const mine = snap.matches.filter((a) => sideOf(a, me) >= 0);
  const live = mine.filter((a) => a.phase !== "open");
  const waiting = mine.filter((a) => a.phase === "open" && a.players[0].equals(me));
  const invites = mine.filter((a) => a.phase === "open" && a.players[1].equals(me));
  const done = (o: Outcome) => { lastOutcome = o; setOutcome(o); };

  return (
    <div className="gx ar">
      {outcome && <OutcomeBanner o={outcome} onDismiss={() => { lastOutcome = null; setOutcome(null); }} snap={snap} />}
      {live.map((a) => <MatchView key={a.pk.toBase58()} a={a} onDone={done} />)}
      {!live.length && (
        <div className="ar-cols">
          <section className="gx-panel">
            <div className="gx-head"><h2>3v3 match</h2><span className="rule" /><span className="meta">unrated · free or staked at a table</span></div>
            {snap.registered ? <BringPicker s={snap} bring={bring} /> : <div className="gx-empty">Register in Wallet to get your three loaner heroes.</div>}
            <div className="mk-field"><input placeholder="Opponent address" value={opp} onChange={(e) => setOpp(e.target.value)} aria-label="Opponent address" /></div>
            <StakePicker value={stake} onChange={setStake} label="Stake in MONO" free />
            <button className="gx-btn" disabled={busy || !bring.ok || !oppKey || oppKey.equals(me) || stake > snap.mono} onClick={() => run("Create match", () => createMatch(w, oppKey!, bring.chosen, stake))}>
              {opp.trim() && !oppKey ? "Invalid address" : "Create match"}
            </button>
            {waiting.map((a) => (
              <div className="ar-line" key={a.pk.toBase58()} data-open-match>
                <span>Waiting for <span className="num">{who(snap, a.players[1])}</span> to join · {a.stake ? `${a.stake} MONO a side` : "friendly"}</span>
                <button className="gx-btn danger sm" disabled={busy} onClick={() => run("Cancel match", () => cancelMatch(w, a))}>Cancel</button>
              </div>
            ))}
          </section>
          <section className="gx-panel">
            <div className="gx-head"><h2>Invitations</h2><span className="rule" /><span className="meta">{invites.length}</span></div>
            {invites.length ? invites.map((a) => (
              <div className="ar-line" key={a.pk.toBase58()} data-invite>
                <span>Challenge from <span className="num">{who(snap, a.players[0])}</span> · they bring {a.bring[0].length} · <span data-stake={a.stake}>{a.stake ? `${a.stake} MONO a side` : "friendly, free"}</span></span>
                <button className="gx-btn ghost sm" disabled={busy || !bring.ok || a.stake > snap.mono} onClick={() => run("Join match", () => joinMatch(w, a, bring.chosen))}>Join with my bring</button>
              </div>
            )) : <div className="gx-empty">No one has challenged you. Share your address: <span className="num">{short(me)}</span></div>}
            <div className="hint">A match is best of one: each round both sides lock in blind, then both are revealed. A side that goes quiet can be timed out by anyone.</div>
          </section>
        </div>
      )}
    </div>
  );
}

function OutcomeBanner({ o, onDismiss, snap }: { o: Outcome; onDismiss: () => void; snap: Snapshot }) {
  const won = o.match.winner === o.mySide, draw = o.match.winner === null;
  const d = o.rated?.delta[o.mySide];
  return (
    <div className={`ar-result ${won ? "win" : draw ? "" : "lose"}`} role="status" data-outcome={won ? "win" : draw ? "draw" : "loss"}>
      <span>
        <b>{won ? "Victory." : draw ? "Draw." : "Defeat."}</b>{" "}
        {o.match.ranked && o.rated ? <>Rating {o.rated.before[o.mySide]} to <b className="num">{o.rated.after[o.mySide]}</b> ({(d ?? 0) >= 0 ? "+" : ""}{d}){o.rated.repeat ? ", a repeat opponent so no rating moved" : ""}.</>
          : o.match.ranked ? <>Ratings are updated. {snap.profile ? <>You are at <b className="num">{snap.profile.rating}</b>.</> : null}</>
          : o.match.stake ? <>{won ? `You took the ${o.match.stake * 2} MONO pot less the rake.` : draw ? "Both stakes were refunded." : `Your ${o.match.stake} MONO stake went to the winner.`} Your heroes are free again.</>
          : "The match is over and your heroes are free again."}
      </span>
      <button className="gx-btn ghost sm" onClick={onDismiss}>Dismiss</button>
    </div>
  );
}

// ---------- one live match ----------
function MatchView({ a, onDone }: { a: Arena; onDone: (o: Outcome) => void }) {
  const { w, snap, busy, run } = useApp();
  const s = snap as Snapshot;
  const mySide = sideOf(a, w!.publicKey) as 0 | 1;
  const [draft, setDraft] = useState<PickDraft>(emptyDraft);
  const locked = a.committed[mySide];

  const settle = () => run(a.ranked ? "Settle ratings" : "Close match", async () => {
    const rated = a.ranked ? await settleRanked(w!, a) : (await closeMatch(w!, a), null);
    onDone({ match: a, mySide, rated });
  });

  if (a.phase === "pickCommit" || a.phase === "pickReveal") {
    const lockPick = (p: Pick) => run("Lock in", () => lockIn(w!, a, { type: "pick", pick: p }));
    return (
      <>
        <PlaqueBar a={a} s={s} mySide={mySide} />
        <PickPanel s={s} mine={a.bring[mySide]} theirs={a.bring[1 - mySide]} draft={draft} setDraft={setDraft} locked={locked || !!stored(a)} onLock={lockPick} busy={busy} />
      </>
    );
  }
  if (a.phase === "finished" && a.snaps[0][0].heroId === 0) return <Forfeited a={a} mySide={mySide} settle={settle} busy={busy} />;
  return <Stage a={a} s={s} mySide={mySide} settle={settle} />;
}

function PlaqueBar({ a, s, mySide }: { a: Arena; s: Snapshot; mySide: number }) {
  const { w, busy, run } = useApp();
  const left = a.phaseStart + (a.phase === "pickReveal" ? REVEAL_SLOTS : FREE_SLOTS + a.bank[mySide]) - s.slot;
  return (
    <div className="ar-result" data-match-phase={a.phase}>
      <span>{a.ranked ? "Ranked match" : "Direct match"} vs <span className="num">{who(s, a.players[1 - mySide])}</span> · {a.phase === "pickReveal" ? "Both locked in. Revealing teams…" : "Team selection"} · <span className="num">{secs(left)}</span> left</span>
      {lateSides(a, s.slot).some(Boolean) && <button className="gx-btn danger sm" disabled={busy} onClick={() => run("Claim timeout", () => claimMatchTimeout(w!, a))}>Claim timeout</button>}
    </div>
  );
}

/** A match that ended before the teams were revealed (a timeout in team selection): nothing to stage, only to close. */
function Forfeited({ a, mySide, settle, busy }: { a: Arena; mySide: number; settle: () => void; busy: boolean }) {
  return (
    <div className="ar-result win" data-match-phase="finished">
      <span><b>{a.winner === null ? "Draw." : a.winner === mySide ? "Victory by timeout." : "Defeat by timeout."}</b> The match ended during team selection.</span>
      <button className="gx-btn" disabled={busy} onClick={settle}>{a.ranked ? "Settle ratings" : "Close match"}</button>
    </div>
  );
}

type LogLine = { id: number; text: string; kind: "dmg" | "sp" | "gd" | "sys" | "se" | "rs" };

/** What changed between two rounds, as log lines. The program emits no per-move event, so moves are inferred from the state diff. */
function roundLog(p: Arena, n: Arena, mySide: number): Omit<LogLine, "id">[] {
  const out: Omit<LogLine, "id">[] = [];
  const who = (side: number, i: number) => `${side === mySide ? "Your" : "Their"} ${name(n.snaps[side][i])}`;
  for (const side of [0, 1]) {
    const foe = 1 - side;
    if (n.field.active[side] !== p.field.active[side]) out.push({ text: `${who(side, n.field.active[side])} is sent in.`, kind: "sys" });
    const atkEl = p.snaps[foe][p.field.active[foe]].element;
    for (let i = 0; i < 3; i++) {
      const [a, b] = [p.field.team[side][i], n.field.team[side][i]];
      const lost = a.hp - b.hp;
      if (lost > 0) {
        out.push({ text: `${who(side, i)} loses ${lost} HP.`, kind: "dmg" });
        const eff = effect(atkEl, n.snaps[side][i].element);
        if (eff) out.push({ text: eff.cls === "se" ? "It's super effective!" : "It's resisted.", kind: eff.cls as "se" | "rs" });
        if (b.hp === 0) out.push({ text: `${who(side, i)} faints!`, kind: "dmg" });
      } else if (lost < 0) out.push({ text: `${who(side, i)} recovers ${-lost} HP.`, kind: "gd" });
    }
  }
  return out.length ? out : [{ text: "Nothing connected.", kind: "sys" }];
}

/** Which sides missed their window, as `claim_match_timeout` judges it (two slots of slack for the clock read). */
const lateSides = (a: Arena, slot: number): boolean[] => [0, 1].map((i) => {
  if (a.phase === "pickCommit" || a.phase === "turnCommit") return !a.committed[i] && slot > a.phaseStart + FREE_SLOTS + a.bank[i] + 2;
  if (a.phase === "replace") return a.field.team[i][a.field.active[i]].hp === 0 && slot > a.phaseStart + FREE_SLOTS + a.bank[i] + 2;
  if (a.phase === "pickReveal") return !a.picked[i] && slot > a.phaseStart + REVEAL_SLOTS + 2;
  if (a.phase === "turnReveal") return !a.revealed[i] && slot > a.phaseStart + REVEAL_SLOTS + 2;
  return false;
});

const pct = (v: number, m: number) => `${Math.max(0, Math.min(100, (v / Math.max(m, 1)) * 100))}%`;

function Stage({ a, s, mySide, settle }: { a: Arena; s: Snapshot; mySide: 0 | 1; settle: () => void }) {
  const { w, busy, run } = useApp();
  const foeSide = (1 - mySide) as 0 | 1;
  const myTeam = a.snaps[mySide], foeTeam = a.snaps[foeSide];
  const myAct = a.field.active[mySide], foeAct = a.field.active[foeSide];
  const me: Side = a.field.team[mySide][myAct], foe: Side = a.field.team[foeSide][foeAct];
  const mySnap = myTeam[myAct], foeSnap = foeTeam[foeAct];
  const finished = a.phase === "finished";
  const meDown = me.hp === 0, foeDown = foe.hp === 0;
  const [sentRound, setSentRound] = useState(-1);
  const committed = a.committed[mySide] || sentRound === a.round;
  const [choice, setChoice] = useState<Action | null>(null);
  const [log, setLog] = useState<LogLine[]>([{ id: 0, text: "The match begins.", kind: "sys" }]);
  const prev = useRef<Arena>(a);
  const nextId = useRef(1);
  useEffect(() => {
    if (a.round <= prev.current.round) return;
    const add = roundLog(prev.current, a, mySide);
    prev.current = a;
    setChoice(null);
    setLog((l) => [...l, ...add.map((x) => ({ ...x, id: nextId.current++ }))].slice(-9));
  }, [a, mySide]);

  const legalMove = (m: number): string | null => {
    if (m === 1 && me.skillCd > 0) return `cd ${me.skillCd}`;
    if (m === 2 && me.energy < mySnap.kit.burst.cost) return `${me.energy}/${mySnap.kit.burst.cost}`;
    return null;
  };
  const canSwitch = (i: number) => i !== myAct && a.field.team[mySide][i].hp > 0;
  const needSwitch = meDown;
  const inCommit = (a.phase === "turnCommit") && !committed && !finished;
  const inReplace = a.phase === "replace" && meDown && sentRound !== a.round;
  const lock = () => run("Lock in", () => lockIn(w!, a, { type: "turn", action: choice! })).then((ok) => { if (ok !== undefined) setSentRound(a.round); });
  const pick = (i: number) => canSwitch(i) && (inCommit || inReplace) && setChoice({ kind: "switch", slot: i });

  const clockLeft = a.phaseStart + (a.phase === "turnReveal" ? REVEAL_SLOTS : FREE_SLOTS + a.bank[mySide]) - s.slot;
  const canClaim = !finished && lateSides(a, s.slot).some(Boolean);

  const myEl = effect(mySnap.element, foeSnap.element), foeEl = effect(foeSnap.element, mySnap.element);
  useEffect(() => {
    if (!inCommit) return;
    const on = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).closest("input, textarea")) return;
      const m = Number(e.key) - 1;
      if (m >= 0 && m < 4 && !needSwitch && !legalMove(m)) setChoice({ kind: "use", move: m as 0 | 1 | 2 | 3 });
      if (e.key === "Enter" && choice) lock();
    };
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [inCommit, choice, a.round, needSwitch]);

  const status = finished ? "Finished"
    : a.phase === "replace" ? (meDown ? "Send in a replacement" : "Their hero fainted. Waiting for their replacement.")
    : a.phase === "turnReveal" ? (a.revealed[mySide] ? "Revealed. Waiting for them." : "Both locked in. Revealing…")
    : committed ? "Locked in. Waiting for your opponent." : needSwitch ? "Your hero fainted. Choose a replacement." : "Choose an action, then Lock in";
  const bench = (side: 0 | 1, mine: boolean) => (
    <div className={`bench ${mine ? "me" : "foe"}`} aria-label={mine ? "Your team" : "Their team"}>
      {a.snaps[side].map((sn, i) => {
        const st = a.field.team[side][i];
        const chosen = mine && choice?.kind === "switch" && choice.slot === i;
        return (
          <button key={i} className={`bench-tile${i === a.field.active[side] ? " active" : ""}${st.hp === 0 ? " down" : ""}${chosen ? " chosen" : ""}`} data-team-slot={i} data-fainted={st.hp === 0} data-hero={sn.heroId}
            disabled={!mine || !canSwitch(i) || !(inCommit || inReplace)} aria-label={`${name(sn)} ${st.hp} of ${sn.stats.hp} HP${st.hp === 0 ? " fainted" : ""}`} onClick={() => pick(i)}>
            <HeroArt id={sn.heroId} size={44} stars={s.heroes.get(sn.heroId)?.stars ?? 3} />
            <ElementSigil element={sn.element} size={14} />
            <i className="bt-hp"><b style={{ width: pct(st.hp, sn.stats.hp) }} /></i>
          </button>
        );
      })}
    </div>
  );

  return (
    <section className="stage m3" data-battle="match" data-phase={a.phase}>
      <div className="m3-bg" />
      <div className="embers" aria-hidden="true">{EMBERS.map((e, i) => <i key={i} style={{ left: `${e.left}%`, animationDelay: `${e.delay}s`, animationDuration: `${e.dur}s` }} />)}</div>

      <div className="nameplate">
        <div className="portrait"><HeroArt id={mySnap.heroId} size={58} stars={s.heroes.get(mySnap.heroId)?.stars ?? 3} /></div>
        <div className="np-body">
          <div className="np-name"><ElementSigil element={mySnap.element} size={16} /> You · {name(mySnap)}</div>
          <div className="hpbar"><div style={{ width: pct(me.hp, mySnap.stats.hp) }} />{me.shield > 0 && <i className="shield" style={{ width: pct(me.shield, mySnap.stats.hp) }} />}</div>
          <div className="np-num num">HP {me.hp} / {mySnap.stats.hp}{me.shield > 0 ? ` · shield ${me.shield}` : ""}</div>
          <div className="energy"><div style={{ width: `${me.energy}%` }} /></div>
          <Chips s={me} />
        </div>
      </div>
      <div className="boss">
        <div className="boss-name"><ElementSigil element={foeSnap.element} size={20} /> {name(foeSnap)} <span className="boss-tag num">{who(s, a.players[foeSide])}</span></div>
        <div className="bossbar"><div style={{ width: pct(foe.hp, foeSnap.stats.hp) }} />{foe.shield > 0 && <i className="shield" style={{ width: pct(foe.shield, foeSnap.stats.hp) }} />}<span className="num">{foe.hp} / {foeSnap.stats.hp}</span></div>
        <div className="energy foe"><div style={{ width: `${foe.energy}%` }} /></div>
        <Chips s={foe} />
      </div>
      <div className="plaque">
        <div className="plaque-title">{a.ranked ? "Ranked 3v3" : "3v3 match"}</div>
        <div className="plaque-sub num">round {a.round} · turn {a.field.turn} · {finished ? "over" : `${secs(clockLeft)} on your clock`}</div>
      </div>

      <div className="arena">
        <div className={`duelist me${!committed && !finished ? " active" : ""}${meDown ? " down" : ""}`}><Sigil color="#8fe8c0" /><HeroArt id={mySnap.heroId} size={230} stars={s.heroes.get(mySnap.heroId)?.stars ?? 3} /></div>
        <div className={`duelist foe${a.committed[foeSide] ? "" : " active"}${foeDown ? " down" : ""}`}><Sigil color="#ff6a52" /><HeroArt id={foeSnap.heroId} size={230} stars={s.heroes.get(foeSnap.heroId)?.stars ?? 3} /></div>
      </div>

      {bench(mySide, true)}{bench(foeSide, false)}
      <div className="matchup" aria-label="Element matchup">
        <span className={`mu ${myEl?.cls ?? "ne"}`} data-matchup="mine"><ElementSigil element={mySnap.element} size={16} />{cap(mySnap.element)} hits {cap(foeSnap.element)}: {myEl ? `${myEl.text} ×${myEl.x}` : "Neutral"}</span>
        <span className={`mu ${foeEl ? (foeEl.cls === "se" ? "rs" : "se") : "ne"}`} data-matchup="theirs"><ElementSigil element={foeSnap.element} size={16} />{cap(foeSnap.element)} hits you: {foeEl ? `${foeEl.text} ×${foeEl.x}` : "Neutral"}</span>
      </div>
      <div className="combatlog" aria-live="polite" aria-label="Combat log">{log.map((l) => <div key={l.id} className={l.kind}>{l.text}</div>)}</div>
      <div className="turnflag" data-status>{status}</div>

      <div className="dock">
        <div className="orb hp" title={`HP ${me.hp} / ${mySnap.stats.hp}`}><div className="orb-fill" style={{ height: pct(me.hp, mySnap.stats.hp) }} /><span className="num">{me.hp}</span></div>
        <div className="center">
          {finished ? (
            <div className="wait">
              <b>{a.winner === null ? "Draw." : a.winner === mySide ? "Victory." : "Defeat."}</b>
              <button className="gx-btn" disabled={busy} onClick={settle}>{a.ranked ? "Settle ratings" : "Close match"}</button>
            </div>
          ) : inReplace ? (
            <div className="wait"><span>Choose a hero from your bench.</span>
              <button className="gx-btn crimson" disabled={busy || choice?.kind !== "switch"} onClick={() => run("Send in", () => chooseReplacement(w!, a, (choice as Extract<Action, { kind: "switch" }>).slot)).then((ok) => { if (ok !== undefined) setSentRound(a.round); })}>Send in</button></div>
          ) : inCommit ? (
            <>
              <div className="slots">
                {MOVES.map((m, i) => {
                  const lk = legalMove(i);
                  const on = choice?.kind === "use" && choice.move === i;
                  const kitMove = i < 3 ? mySnap.kit[(["basic", "skill", "burst"] as const)[i]] : null;
                  return (
                    <button key={m} className={`slot${on ? " on" : ""}${lk ? " locked" : ""}`} data-move={m} aria-pressed={on} aria-label={lk ? `${m} (${lk})` : m} title={kitMove ? abilityText(kitMove) : "Halves the next hit, +15 energy"}
                      disabled={busy || needSwitch || !!lk} onClick={() => setChoice({ kind: "use", move: i as 0 | 1 | 2 | 3 })}>
                      <span className="ico" aria-hidden="true">{ICON[i]}</span><span className="sname" aria-hidden="true">{m}</span><span className="key" aria-hidden="true">{i + 1}</span>
                      {lk && <span className="sub" aria-hidden="true">{lk}</span>}
                    </button>
                  );
                })}
                <button className="gx-btn crimson lockin" disabled={busy || !choice} onClick={lock}>Lock in</button>
              </div>
              <div className="hint">{choice ? choice.kind === "use" ? `${MOVES[choice.move]} selected.` : `Switch to ${name(myTeam[choice.slot])} selected.` : "Pick a move, or click a bench hero to switch."} Your choice is hidden from your opponent until both lock in.</div>
            </>
          ) : (
            <div className="wait"><span>{status}</span></div>
          )}
          {canClaim && <button className="gx-btn danger sm" disabled={busy} onClick={() => run("Claim timeout", () => claimMatchTimeout(w!, a))}>Claim timeout</button>}
        </div>
        <div className="orb sp" title={`Energy ${me.energy}`}><div className="orb-fill" style={{ height: `${me.energy}%` }} /><span className="num">{me.energy}</span></div>
      </div>
    </section>
  );
}

function Chips({ s }: { s: Side }) {
  const chips = [s.guarding && "Guarding", s.stun > 0 && "Stunned", s.dotTurns > 0 && `Burning ${s.dotDmg}/turn`, s.atk.turns > 0 && s.atk.bps ? `ATK ${s.atk.bps > 0 ? "+" : ""}${s.atk.bps / 100}%` : null, s.def.turns > 0 && s.def.bps ? `DEF ${s.def.bps > 0 ? "+" : ""}${s.def.bps / 100}%` : null].filter(Boolean) as string[];
  return <div className="chips">{chips.map((c) => <span key={c} className={`chip${c.startsWith("Guard") ? " guard" : ""}`}>{c}</span>)}</div>;
}
