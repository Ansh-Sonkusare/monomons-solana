import { useCallback, useEffect, useRef, useState } from "react";
import { Codex } from "./Codex";
import { PAGE_FOR_SCREEN, TIPS, type ScreenName } from "./content";
import { useGameState } from "./gameState";
import { Modal } from "./Modal";
import { useProgress } from "./progress";
import { stepsFor } from "./steps";
import "./onboarding.css";

export type OnboardingProps = {
  tab: ScreenName;
  goTo: (t: ScreenName) => void;
  /** Opens whatever the app uses to connect a wallet. */
  connect: () => void;
  /** Connects the in-browser burner wallet with no extension. */
  playInstantly: () => void;
};

/** Other code can open the guide: `dispatchEvent(new CustomEvent("monomons:guide", { detail: "codex" }))`. */
export type GuideAction = "welcome" | "codex" | "steps";
const isAction = (x: unknown): x is GuideAction => x === "welcome" || x === "codex" || x === "steps";

type Overlay = { kind: "none" } | { kind: "welcome" } | { kind: "codex"; page?: string };

export default function OnboardingLayer(props: OnboardingProps) {
  const { tab } = props;
  const g = useGameState();
  const { p, update, dismissTip } = useProgress();
  const [overlay, setOverlay] = useState<Overlay>({ kind: "none" });
  const [menu, setMenu] = useState(false);
  const [tipAgain, setTipAgain] = useState<ScreenName | null>(null);
  const steps = stepsFor(g);

  // A first visit shows the welcome, but only to someone who is not already playing. Wallets restore a moment after load.
  useEffect(() => {
    if (p.welcomed) return;
    const t = setTimeout(() => { if (!g.isConnected || !g.isRegistered) setOverlay((o) => (o.kind === "none" ? { kind: "welcome" } : o)); }, 1_200);
    return () => clearTimeout(t);
  }, [p.welcomed, g.isConnected, g.isRegistered]);

  const closeWelcome = useCallback(() => { update({ welcomed: true }); setOverlay({ kind: "none" }); }, [update]);
  const show = useCallback((a: GuideAction) => {
    setMenu(false);
    if (a === "welcome") setOverlay({ kind: "welcome" });
    else if (a === "codex") setOverlay({ kind: "codex", page: PAGE_FOR_SCREEN[tab] });
    else update({ welcomed: true, coachHidden: false, coachOpen: true });
  }, [tab, update]);
  useEffect(() => {
    const on = (e: Event) => { if (e instanceof CustomEvent && isAction(e.detail)) show(e.detail); };
    addEventListener("monomons:guide", on);
    return () => removeEventListener("monomons:guide", on);
  }, [show]);

  const tipOpen = overlay.kind === "none" && (tipAgain === tab || (p.welcomed && !p.tips.includes(tab)));
  const showCoach = p.welcomed && !p.coachHidden;

  return (
    <div className="ob">
      <div className="ob-dock">
      {showCoach && !g.inBattle && (
        <Coach steps={steps} open={p.coachOpen} setOpen={(coachOpen) => update({ coachOpen })} hide={() => update({ coachHidden: true })} codex={() => show("codex")} g={g} {...props} />
      )}
      {tipOpen && !g.inBattle && <TipCard key={tab} tab={tab} onClose={() => { dismissTip(tab); setTipAgain(null); }} onLearn={() => { dismissTip(tab); setTipAgain(null); setOverlay({ kind: "codex", page: TIPS[tab].page }); }} />}
      <Launcher open={menu} setOpen={setMenu} show={show} tipHere={() => { setMenu(false); setTipAgain(tab); }} />
      </div>
      {overlay.kind === "welcome" && <Welcome g={g} onClose={closeWelcome} onCodex={() => { closeWelcome(); setOverlay({ kind: "codex" }); }} connect={() => { closeWelcome(); props.connect(); }} playInstantly={() => { closeWelcome(); props.playInstantly(); }} />}
      {overlay.kind === "codex" && <Codex startId={overlay.page} onClose={() => setOverlay({ kind: "none" })} />}
    </div>
  );
}

function Welcome({ g, onClose, onCodex, connect, playInstantly }: { g: ReturnType<typeof useGameState>; onClose: () => void; onCodex: () => void; connect: () => void; playInstantly: () => void }) {
  return (
    <Modal label="Welcome to Monomons" onClose={onClose} className="ob-welcome">
      <img className="ob-splash" src="/tutorial/splash.png" alt="A gothic cathedral altar with a glowing summoning circle and three small monsters" width={1024} height={576} />
      <div className="ob-welcome-copy">
        <h3 aria-hidden="true">Welcome to Monomons</h3>
        <p className="ob-lead">Summon heroes you truly own, fight provably fair 3v3 battles, and climb a ranked ladder that pays out each season. It all runs on Solana devnet, so nothing here costs real money.</p>
        <ul className="ob-points">
          <li>Six quick steps take you from an empty wallet to your first summon and your first fight.</li>
          <li>You can skip now and come back any time from the ? button.</li>
        </ul>
        <div className="ob-actions">
          {g.isConnected
            ? <button className="gx-btn" data-autofocus onClick={onClose}>Start the tour</button>
            : <>
              <button className="gx-btn" data-autofocus onClick={playInstantly}>Play instantly (burner)</button>
              <button className="gx-btn ghost" onClick={connect}>Connect a wallet</button>
            </>}
          <button className="gx-btn ghost" onClick={onCodex}>Read the Codex</button>
          <button className="ob-link" onClick={onClose}>Skip for now</button>
        </div>
      </div>
    </Modal>
  );
}

function Coach({ steps, open, setOpen, hide, codex, g, goTo, connect, playInstantly }: { steps: ReturnType<typeof stepsFor>; open: boolean; setOpen: (o: boolean) => void; hide: () => void; codex: () => void; g: ReturnType<typeof useGameState> } & OnboardingProps) {
  const next = steps.find((s) => !s.done);
  const done = steps.filter((s) => s.done).length;
  return (
    <aside className="ob-coach gx-panel" aria-label="Your first steps">
      <div className="gx-head">
        <h2>Your first steps</h2><span className="rule" /><span className="meta num" aria-label={`${done} of ${steps.length} done`}>{done}/{steps.length}</span>
        <button className="ob-icon" aria-expanded={open} aria-label={open ? "Collapse first steps" : "Expand first steps"} onClick={() => setOpen(!open)}>{open ? "–" : "+"}</button>
        <button className="ob-icon" aria-label="Hide first steps" onClick={hide}>×</button>
      </div>
      <progress className="ob-progress" value={done} max={steps.length} aria-hidden="true" />
      {open && <>
        {!next && (
          <div className="ob-say">
            <img src="/tutorial/guide.png" width={56} height={56} alt="" />
            <div><b>All first steps done</b><p>You have summoned and fought on chain. The Codex covers ranked play, the market and fairness.</p>
              <div className="ob-actions"><button className="gx-btn sm" onClick={codex}>Open the Codex</button></div></div>
          </div>
        )}
        {next && (
          <div className="ob-say">
            <img src="/tutorial/guide.png" width={56} height={56} alt="" />
            <div><b>{next.title}</b><p>{next.help}</p>
              {next.id === "funds" && g.isConnected && <p className="dim num">SOL {g.sol.toFixed(3)} · USDC {g.usdc.toFixed(2)}</p>}
              <div className="ob-actions">
                {next.id === "wallet" ? <>
                  <button className="gx-btn sm" onClick={playInstantly}>Play instantly</button>
                  <button className="gx-btn ghost sm" onClick={connect}>Connect</button>
                </> : next.go && <button className="gx-btn sm" onClick={() => goTo(next.go!)}>Go to {next.go}</button>}
              </div>
            </div>
          </div>
        )}
        <ol className="ob-steps">
          {steps.map((s) => (
            <li key={s.id} data-done={s.done} aria-current={s === next ? "step" : undefined}>
              <span className="ob-tick" aria-hidden="true">{s.done ? "✓" : ""}</span>{s.title}<span className="ob-sr">{s.done ? ", done" : ", not done"}</span>
            </li>
          ))}
        </ol>
      </>}
    </aside>
  );
}

// Place the tip next to the control it points at, never on top of it: right, then left, then below.
const TIP_W = 300;
function beside(r: DOMRect): React.CSSProperties {
  const gap = 16, vw = window.innerWidth, vh = window.innerHeight;
  const top = Math.max(gap, Math.min(r.top, vh - 220));
  if (r.right + gap + TIP_W <= vw - gap) return { position: "fixed", top, left: r.right + gap, width: TIP_W };
  if (r.left - gap - TIP_W >= gap) return { position: "fixed", top, left: r.left - gap - TIP_W, width: TIP_W };
  return { position: "fixed", top: Math.min(r.bottom + gap, vh - 220), left: Math.max(gap, Math.min(r.left, vw - TIP_W - gap)), width: TIP_W };
}

function TipCard({ tab, onClose, onLearn }: { tab: ScreenName; onClose: () => void; onLearn: () => void }) {
  const tip = TIPS[tab];
  const [rect, setRect] = useState<DOMRect | null>(null);
  const [ready, setReady] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setReady(true), 700);
    return () => clearTimeout(t);
  }, []);
  useEffect(() => {
    if (!ready) return;
    const find = () => {
      for (const sel of tip.target) {
        const el = document.querySelector(sel);
        if (el instanceof HTMLElement && el.offsetParent !== null) { setRect(el.getBoundingClientRect()); return; }
      }
      setRect(null);
    };
    find();
    const t = setInterval(find, 500);
    return () => clearInterval(t);
  }, [ready, tip]);
  if (!ready) return null;
  return (
    <>
      {rect && <div className="ob-ring" aria-hidden="true" style={{ top: rect.top - 4, left: rect.left - 4, width: rect.width + 8, height: rect.height + 8 }} />}
      <div className="ob-tip gx-panel" role="complementary" aria-label={`Tip, ${tip.title}`} style={rect ? beside(rect) : undefined}
        onKeyDown={(e) => { if (e.key === "Escape") onClose(); }}>
        <img src="/tutorial/guide.png" width={48} height={48} alt="" />
        <div><b>{tip.title}</b><p>{tip.text}</p>
          <div className="ob-actions"><button className="gx-btn sm" onClick={onClose}>Got it</button><button className="gx-btn ghost sm" onClick={onLearn}>Learn more</button></div></div>
      </div>
    </>
  );
}

function Launcher({ open, setOpen, show, tipHere }: { open: boolean; setOpen: (o: boolean) => void; show: (a: GuideAction) => void; tipHere: () => void }) {
  const list = useRef<HTMLDivElement>(null);
  const btn = useRef<HTMLButtonElement>(null);
  useEffect(() => { if (open) list.current?.querySelector<HTMLElement>("button")?.focus(); }, [open]);
  const key = (e: React.KeyboardEvent) => {
    const items = [...(list.current?.querySelectorAll<HTMLElement>("button") ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Escape") { setOpen(false); btn.current?.focus(); }
    else if (e.key === "ArrowDown") { e.preventDefault(); items[(at + 1) % items.length]?.focus(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); items[(at - 1 + items.length) % items.length]?.focus(); }
    else if (e.key === "Tab") setOpen(false);
  };
  return (
    <div className="ob-launcher">
      {open && (
        <div ref={list} className="ob-menu gx-panel" role="menu" aria-label="Help" onKeyDown={key}>
          <button role="menuitem" onClick={() => show("welcome")}>How to play</button>
          <button role="menuitem" onClick={() => show("steps")}>Your first steps</button>
          <button role="menuitem" onClick={() => show("codex")}>Codex, the full guide</button>
          <button role="menuitem" onClick={tipHere}>Tip for this screen</button>
        </div>
      )}
      <button ref={btn} className="ob-help" aria-haspopup="menu" aria-expanded={open} aria-label="Help and how to play" onClick={() => setOpen(!open)}>?</button>
    </div>
  );
}
