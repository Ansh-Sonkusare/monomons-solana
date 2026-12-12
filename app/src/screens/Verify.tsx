import { useEffect, useRef, useState, type ReactNode } from "react";
import { PublicKey } from "@solana/web3.js";
import { useApp } from "../App";
import { describeError, explorer, explorerAddress, short } from "../chain";
import { HeroCard } from "../HeroCard";
import { heroMeta } from "../heroes";
import { bannerOf, program, type Character, type Snapshot } from "../v4";
import { fairCheck, fmt, labels, parseInput, readAddress, readTx, sol, type AddrView, type Fair, type Ix, type Labels, type Recent, type TxView } from "../verify";
import "./verify.css";

const param = () => decodeURIComponent(location.hash.slice(1).split("/").slice(1).join("/"));
const when = (t: number | null) => (t ? new Date(t * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "medium" }) : "unknown");
const STARS = ["3★", "4★", "5★"];

/** Runs `fn` once per key once the snapshot has loaded, without rerunning on every snapshot refresh. */
function useLoad<T>(key: string, fn: (snap: Snapshot) => Promise<T>) {
  const { snap } = useApp();
  const snapRef = useRef(snap); snapRef.current = snap;
  const [out, setOut] = useState<{ key: string; data?: T; err?: string } | null>(null);
  useEffect(() => {
    if (!snapRef.current) return;
    let live = true;
    setOut(null);
    fn(snapRef.current).then((data) => live && setOut({ key, data }), (e) => { console.warn(e); live && setOut({ key, err: describeError(e) }); });
    return () => { live = false; };
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, !!snap]);
  return out?.key === key ? out : null;
}

/** An address: its plain name links into Verify, the arrow is Explorer's raw view. */
function Addr({ pk, names }: { pk: PublicKey; names: Labels }) {
  const s = pk.toBase58();
  const label = names.get(s);
  return (
    <span className="vf-addr" title={s}>
      <a href={`#Verify/${s}`} className={label ? "" : "num"}>{label ?? short(s)}</a>
      <a className="vf-raw" href={explorerAddress(pk)} target="_blank" rel="noreferrer" aria-label="Raw view on Solana Explorer" title="Raw view on Solana Explorer">↗</a>
    </span>
  );
}

const Panel = ({ title, meta, children, ...rest }: { title: string; meta?: ReactNode; children: ReactNode; [k: `data-${string}`]: string | boolean | undefined }) => (
  <section className="gx-panel" {...rest}>
    <div className="gx-head"><h2>{title}</h2><span className="rule" />{meta && <span className="meta">{meta}</span>}</div>
    {children}
  </section>
);
const Facts = ({ rows }: { rows: [ReactNode, ReactNode][] }) => (
  <dl className="vf-facts">{rows.map(([k, v], i) => <div key={i}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
);
const Check = ({ ok, children }: { ok: boolean; children: ReactNode }) => <div className={`vf-check ${ok ? "ok" : "bad"}`} data-check={ok}><b>{ok ? "✓" : "✗"}</b><span>{children}</span></div>;

// ---------- transaction ----------
function IxBlock({ ix, names }: { ix: Ix; names: Labels }) {
  return (
    <div className="vf-ix" data-ix={ix.name}>
      <h3>{ix.name.replace(/([A-Z])/g, " $1").toLowerCase()}</h3>
      {ix.say && <p>{ix.say}</p>}
      <details>
        <summary>Accounts and arguments</summary>
        <table className="vf-kv"><tbody>
          {ix.accounts.map((a, i) => <tr key={i}><th>{a.role}</th><td><Addr pk={a.pk} names={names} /></td></tr>)}
          {ix.args.map(([k, v]) => <tr key={k}><th>{k}</th><td className="num">{v}</td></tr>)}
        </tbody></table>
      </details>
    </div>
  );
}

function FairBlock({ sig, x, names }: { sig: string; x: NonNullable<Ix["pullFair"]>; names: Labels }) {
  const got = useLoad(`fair:${sig}:${x.pull.toBase58()}`, () => fairCheck(sig, x));
  if (!got) return <Panel title="Fair randomness check"><div className="gx-empty">Reading the slot hash, the deck and your pity, then redrawing…</div></Panel>;
  if (got.err) return <Panel title="Fair randomness check"><Check ok={false}>Could not run the check: {got.err}</Check></Panel>;
  const f = got.data!;
  const list = (xs: { heroId: number; serial: number }[]) => xs.map((d) => `${heroMeta(d.heroId).name} #${d.serial}`).join(", ") || "nothing";
  return (
    <Panel title="Fair randomness check" meta="recomputed in your browser from chain data" data-fair={f.status}>
      {f.status === "match" && <Check ok>Recomputed from slot {f.target}'s hash: you should have drawn <b>{list(f.draws!)}</b>. The program minted <b>{list(f.actual)}</b>. They match.</Check>}
      {f.status === "differs" && <Check ok={false}>Recomputed from slot {f.target}'s hash, the draw gives {list(f.draws!)} and the program minted {list(f.actual)}.
        {f.heroesOk ? " The heroes match," : " The heroes do not match,"} {f.pityOk ? "and the pity after matches." : `and the pity after does not: recomputed 5★ ${f.pityRecomputed!.sinceFive}, 4★ ${f.pityRecomputed!.sinceFour}; on chain 5★ ${f.pityAfter!.sinceFive}, 4★ ${f.pityAfter!.sinceFour}.`}</Check>}
      {f.status === "aged" && (
        <div className="vf-check warn" data-check="aged"><b>!</b><span>
          Slot {fmt(f.target!, 0)}'s hash has left this RPC's SlotHashes sysvar, which keeps only the last 512 slots (now slots {fmt(f.window![0], 0)} to {fmt(f.window![1], 0)}). The draw can't be recomputed here any more, so this page won't claim it was. The inputs are below; with the slot's bank hash from an archive node the recompute is the same.
        </span></div>
      )}
      {f.status === "unknown" && <div className="vf-check warn" data-check="unknown"><b>!</b><span>{f.reason}</span></div>}
      <ol className="vf-steps">
        <li>When summoned, the pull fixed target slot <b className="num">{f.target === null ? "?" : fmt(f.target, 0)}</b>, 8 slots ahead. Its hash did not exist yet, so nobody (player, leader or app) could pick it.</li>
        <li>Pull key <Addr pk={f.pull} names={names} />. Mixing it in makes every pull's value different even on the same slot.</li>
        {f.slotHash && <li>Slot {f.target}'s hash, read now from the SlotHashes sysvar: <code>{f.slotHash}</code></li>}
        {f.value && <li>value = sha256(slot hash ‖ pull key) = <code>{f.value}</code>{f.count > 1 && <>; each of the {f.count} draws uses sha256(value ‖ i)</>}.</li>}
        {f.pityBefore && <li>Pity just before this reveal (from {f.pitySource}): 5★ {f.pityBefore.sinceFive}, 4★ {f.pityBefore.sinceFour}{f.pityBefore.guaranteed ? ", next 5★ guaranteed featured" : ""}.</li>}
        {f.deck && <li>Deck just before this reveal (the banner now, minus every copy revealed since): {f.deck.filter((d) => d.left > 0).length} heroes, {fmt(f.deck.reduce((s, d) => s + d.left, 0), 0)} cards left.</li>}
        {f.draws?.map((d, i) => (
          <li key={i} data-draw={i}>
            Draw {i + 1}: rarity roll <b className="num">{d.roll}</b> of 10,000 against 5★ {fmt(d.p5 / 100)}% and 4★ {fmt(d.p4 / 100)}% gives {STARS[d.wanted]}{d.got !== d.wanted ? ` (sold out, so ${STARS[d.got]})` : ""}.
            {" "}Card {fmt(Number(d.pickAt) + 1, 0)} of {fmt(Number(d.pickOf), 0)} remaining is <b className={`hs${d.got + 3}`}>{heroMeta(d.heroId).name}</b>, copy #{d.serial}.
          </li>
        ))}
        <li>On chain: <b>{list(f.actual)}</b>{f.pityAfter && <>; pity after 5★ {f.pityAfter.sinceFive}, 4★ {f.pityAfter.sinceFour}</>}.</li>
      </ol>
    </Panel>
  );
}

function TxReport({ sig }: { sig: string }) {
  const { w } = useApp();
  const names = useRef<Labels>(new Map());
  const got = useLoad(`tx:${sig}:${w?.publicKey.toBase58()}`, (snap) => { names.current = labels(snap, w?.publicKey ?? null); return readTx(sig, snap, names.current); });
  if (!got) return <Panel title="Transaction"><div className="gx-empty">Reading the transaction…</div></Panel>;
  if (got.err) return <Panel title="Transaction"><Check ok={false}>{got.err}</Check></Panel>;
  const t: TxView = got.data!;
  const n = names.current;
  return (
    <>
      <Panel title="Transaction" meta={<a href={explorer(sig)} target="_blank" rel="noreferrer">Raw view on Explorer ↗</a>} data-tx={t.ok ? "ok" : "failed"}>
        {t.ok ? <Check ok>Succeeded and confirmed.</Check> : <Check ok={false}>Failed: {t.error}. Nothing in it took effect except the fee.</Check>}
        <Facts rows={[
          ["Signature", <span className="num vf-wrap">{sig}</span>],
          ["Slot", <span className="num">{fmt(t.slot, 0)}</span>],
          ["Time", <span className="num">{when(t.time)}</span>],
          ["Network fee", <span className="num">{sol(t.fee)}, paid by <Addr pk={t.feePayer} names={n} /></span>],
        ]} />
      </Panel>
      <Panel title="What happened" meta={`${t.ixs.length} Monomons instruction${t.ixs.length === 1 ? "" : "s"}`}>
        {t.ixs.map((ix, i) => <IxBlock key={i} ix={ix} names={n} />)}
        {!t.ixs.length && <div className="gx-empty">This transaction has no Monomons instruction.</div>}
        {t.events.map((e, i) => <p key={i} className="vf-event" data-event>{e}</p>)}
        {t.supply.map((e, i) => <p key={i} className="vf-note">{e}</p>)}
        {t.housekeeping && <p className="vf-note" data-housekeeping>Housekeeping: {t.housekeeping}</p>}
      </Panel>
      {t.ixs.filter((ix) => ix.pullFair).map((ix, i) => <FairBlock key={i} sig={sig} x={ix.pullFair!} names={n} />)}
      {(t.tokens.length > 0 || t.sol.length > 0) && (
        <Panel title="Balance changes">
          <table className="vf-kv"><tbody>
            {t.tokens.map((d, i) => <tr key={`t${i}`}><th><Addr pk={d.who} names={n} /></th><td className={`num ${d.up ? "up" : "down"}`}>{d.text}</td></tr>)}
            {t.sol.map((d, i) => <tr key={`s${i}`}><th><Addr pk={d.who} names={n} /></th><td className={`num ${d.up ? "up" : "down"}`}>{d.text}</td></tr>)}
          </tbody></table>
        </Panel>
      )}
      <details className="gx-panel vf-logs"><summary>Program logs ({t.logs.length} lines)</summary><pre>{t.logs.join("\n")}</pre></details>
    </>
  );
}

// ---------- address ----------
function RecentTxs({ rows }: { rows: Recent[] }) {
  if (!rows.length) return null;
  return (
    <Panel title="Recent transactions" meta="last 10 touching this account">
      <table className="vf-kv"><tbody>
        {rows.map((r) => (
          <tr key={r.sig} data-recent>
            <th className="num">{when(r.time)}</th>
            <td><a href={`#Verify/${r.sig}`}>{r.what}{r.ok ? "" : " (failed)"}</a> <span className="dim num">{short(r.sig)}</span> <a className="vf-raw" href={explorer(r.sig)} target="_blank" rel="noreferrer" title="Raw view on Solana Explorer">↗</a></td>
          </tr>
        ))}
      </tbody></table>
    </Panel>
  );
}

function HeroReport({ v, names, snap }: { v: Extract<AddrView, { kind: "program" }>; names: Labels; snap: Snapshot }) {
  const { w } = useApp();
  const c: Character = { ...v.value, pk: v.pk };
  const hero = snap.heroes.get(c.heroId);
  const supply = bannerOf(snap, c)?.slots.find((s) => s.heroId === c.heroId)?.supply;
  const yours = !!w && c.owner.equals(w.publicKey);
  const flags = [c.listed && "listed on the market", c.loaner && "a loaner (starter copy)", c.soulbound && "soulbound (Stardust)", c.inBattle && "in a battle"].filter(Boolean);
  return (
    <Panel title="Hero account" meta={<a href={explorerAddress(v.pk)} target="_blank" rel="noreferrer">Raw view on Explorer ↗</a>} data-hero-account>
      <div className="vf-hero">
        {hero && <HeroCard hero={hero} c={c} supply={supply} frame={yours ? undefined : null} kit={false} />}
        <div className="vf-hero-side">
          <Check ok>Owned by the Monomons program <span className="num">{program.programId.toBase58()}</span>, so only its rules can change it.</Check>
          <Check ok>Its first 8 bytes are the Character discriminator: it is a real hero record, not look-alike data.</Check>
          <Facts rows={[
            ["Hero", <b className={`hs${hero?.stars ?? 3}`}>{heroMeta(c.heroId).name} {hero?.stars}★</b>],
            ["Serial", <span className="num">#{c.serial}{supply ? ` of ${supply}` : ""}</span>],
            ["Constellation", <span className="num">C{c.constellation}</span>],
            ["Owner", <span><Addr pk={c.owner} names={names} />{yours && <b className="vf-you"> that's you</b>}</span>],
            ["Banner", c.loaner ? "none (starter loaner)" : <Addr pk={c.banner} names={names} />],
            ["Flags", flags.length ? flags.join(", ") : "none: free to list, fight or ascend"],
          ]} />
        </div>
      </div>
    </Panel>
  );
}

function AddrReport({ pk }: { pk: PublicKey }) {
  const { w, snap } = useApp();
  const names = useRef<Labels>(new Map());
  const got = useLoad(`addr:${pk.toBase58()}:${w?.publicKey.toBase58()}`, (s) => { names.current = labels(s, w?.publicKey ?? null); return readAddress(pk, s); });
  if (!got || !snap) return <Panel title="Account"><div className="gx-empty">Reading the account…</div></Panel>;
  if (got.err) return <Panel title="Account"><Check ok={false}>{got.err}</Check></Panel>;
  const v = got.data!;
  const n = names.current;
  const raw = <a href={explorerAddress(pk)} target="_blank" rel="noreferrer">Raw view on Explorer ↗</a>;
  return (
    <>
      {v.kind === "program" && v.type === "character" && <HeroReport v={v} names={n} snap={snap} />}
      {v.kind === "program" && v.type !== "character" && (
        <Panel title={v.discOk ? `${v.type[0].toUpperCase()}${v.type.slice(1)} account` : "Unknown account"} meta={raw} data-program-account={v.type}>
          <Check ok>Owned by the Monomons program <span className="num">{program.programId.toBase58()}</span>.</Check>
          {v.discOk ? <Check ok>Its discriminator says it is a {v.type} record.</Check> : <Check ok={false}>Its first 8 bytes match no Monomons account type.</Check>}
          <table className="vf-kv"><tbody>{v.fields.map(([k, x]) => <tr key={k}><th>{k}</th><td className="num vf-wrap">{x}</td></tr>)}</tbody></table>
        </Panel>
      )}
      {v.kind === "foreign" && (
        <Panel title="Not a Monomons account" meta={raw} data-foreign>
          <Check ok={false}>This account is owned by <Addr pk={v.owner} names={n} />, not the Monomons program {short(program.programId)}. Monomons does not recognise anything stored in it.</Check>
        </Panel>
      )}
      {v.kind === "wallet" && (
        <Panel title="Wallet" meta={raw} data-wallet>
          <Facts rows={[
            ["Address", <span className="num vf-wrap">{pk.toBase58()}{w?.publicKey.equals(pk) && <b className="vf-you"> that's you</b>}</span>],
            ["Registered", v.registered ? "yes, it has a player record" : "no"],
            ["Username", v.name ?? "none claimed"],
            ["MONO", <span className="num">{fmt(v.mono)}</span>],
            ["SOL", <span className="num">{sol(v.lamports)}</span>],
            ["Heroes", <span className="num">{v.heroes.length}</span>],
          ]} />
          {v.heroes.length > 0 && (
            <ul className="vf-heroes">
              {[...v.heroes].sort((a, b) => (snap.heroes.get(b.heroId)?.stars ?? 0) - (snap.heroes.get(a.heroId)?.stars ?? 0) || a.heroId - b.heroId).map((c) => (
                <li key={c.pk.toBase58()}><a href={`#Verify/${c.pk.toBase58()}`} className={`hs${snap.heroes.get(c.heroId)?.stars ?? 3}`}>{heroMeta(c.heroId).name} #{c.serial}</a>{c.constellation > 0 && <i> C{c.constellation}</i>}</li>
              ))}
            </ul>
          )}
        </Panel>
      )}
      <RecentTxs rows={v.recent} />
    </>
  );
}

export default function VerifyScreen() {
  const { w } = useApp();
  const [q, setQ] = useState(param);
  const [text, setText] = useState(q);
  useEffect(() => { const on = () => { setQ(param()); setText(param()); }; addEventListener("hashchange", on); return () => removeEventListener("hashchange", on); }, []);
  const parsed = q ? parseInput(q) : null;
  return (
    <div className="gx vf">
      <form className="gx-panel vf-search" onSubmit={(e) => { e.preventDefault(); location.hash = `Verify/${text.trim()}`; }}>
        <div className="gx-head"><h2>Verify</h2><span className="rule" /><span className="meta">read the chain yourself, in plain words</span></div>
        <div className="vf-row">
          <input className="num" value={text} onChange={(e) => setText(e.target.value)} placeholder="Transaction signature, hero account or wallet address" aria-label="Signature or address" spellCheck={false} />
          <button className="gx-btn" type="submit" disabled={!text.trim()}>Verify</button>
        </div>
        {!q && w && <div className="dim">Try <a href={`#Verify/${w.publicKey.toBase58()}`}>your own wallet</a>, or open any summon from Summon history.</div>}
      </form>
      {q && !parsed && <section className="gx-panel"><Check ok={false}>That is neither a transaction signature nor an address.</Check></section>}
      {parsed && "sig" in parsed && <TxReport key={parsed.sig} sig={parsed.sig} />}
      {parsed && "pk" in parsed && <AddrReport key={parsed.pk.toBase58()} pk={parsed.pk} />}
    </div>
  );
}
