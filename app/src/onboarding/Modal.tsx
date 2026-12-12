import { useEffect, useId, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** A modal dialog. Traps Tab, closes on Esc, makes the app behind it inert, and gives focus back on close. */
export function Modal({ label, onClose, onKey, className = "", children }: {
  label: string; onClose: () => void; onKey?: (e: React.KeyboardEvent) => void; className?: string; children: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const titleId = useId();
  useEffect(() => {
    const opener = document.activeElement;
    const root = document.getElementById("root");
    if (root) root.inert = true;
    (box.current?.querySelector<HTMLElement>("[data-autofocus]") ?? box.current)?.focus();
    return () => {
      if (root) root.inert = false;
      if (opener instanceof HTMLElement) opener.focus();
    };
  }, []);
  const keydown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") { e.stopPropagation(); onClose(); return; }
    if (e.key === "Tab" && box.current) {
      const items = [...box.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
      if (!items.length) { e.preventDefault(); return; }
      const first = items[0], last = items[items.length - 1];
      if (e.shiftKey && (document.activeElement === first || document.activeElement === box.current)) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
      return;
    }
    onKey?.(e);
  };
  return createPortal(
    <div className="ob ob-scrim" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div ref={box} className={`ob-modal gx-panel ${className}`} role="dialog" aria-modal="true" aria-labelledby={titleId} tabIndex={-1} onKeyDown={keydown}>
        <h2 id={titleId} className="ob-sr">{label}</h2>
        {children}
      </div>
    </div>,
    document.body,
  );
}
