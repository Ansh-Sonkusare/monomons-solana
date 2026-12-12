import { useState } from "react";
import { CODEX } from "./content";
import { CommitFlow, ElementWheel, TierStrip } from "./Diagrams";
import { Modal } from "./Modal";

export function Codex({ startId, onClose }: { startId?: string; onClose: () => void }) {
  const [i, setI] = useState(() => Math.max(0, CODEX.findIndex((p) => p.id === startId)));
  const page = CODEX[i];
  const go = (n: number) => setI(Math.min(CODEX.length - 1, Math.max(0, n)));
  return (
    <Modal label="Codex, the Monomons guide" onClose={onClose} className="ob-codex"
      onKey={(e) => { if (e.key === "ArrowRight" || e.key === "PageDown") { e.preventDefault(); go(i + 1); } else if (e.key === "ArrowLeft" || e.key === "PageUp") { e.preventDefault(); go(i - 1); } }}>
      <div className="gx-head"><h2 aria-hidden="true">Codex</h2><span className="rule" /><span className="meta">Page {i + 1} of {CODEX.length}</span>
        <button className="gx-btn ghost sm" onClick={onClose} aria-label="Close the Codex">Close</button></div>
      <div className="ob-codex-body">
        <nav aria-label="Codex pages" className="ob-codex-nav">
          {CODEX.map((p, n) => <button key={p.id} aria-current={n === i ? "page" : undefined} data-autofocus={n === i ? "" : undefined} onClick={() => setI(n)}>{p.title}</button>)}
        </nav>
        <article className="ob-page" aria-labelledby="ob-page-title" aria-live="polite">
          <p className="ob-kicker">{page.kicker}</p>
          <h3 id="ob-page-title">{page.title}</h3>
          {page.art && <img className="ob-art" src={`/tutorial/${page.art}`} alt={page.alt} width={1024} height={576} />}
          {page.diagram === "elements" && <ElementWheel />}
          {page.diagram === "lockin" && <CommitFlow />}
          <p className="ob-lead">{page.lead}</p>
          <ul className="ob-points">{page.points.map((t) => <li key={t}>{t}</li>)}</ul>
          {page.diagram === "tiers" && <TierStrip />}
          <dl className="ob-facts">{page.facts.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
        </article>
      </div>
      <div className="ob-foot">
        <button className="gx-btn ghost" disabled={i === 0} onClick={() => go(i - 1)}>Back</button>
        <span className="dim">Arrow keys turn the page. Esc closes.</span>
        {i < CODEX.length - 1 ? <button className="gx-btn" onClick={() => go(i + 1)}>Next</button> : <button className="gx-btn" onClick={onClose}>Done</button>}
      </div>
    </Modal>
  );
}
