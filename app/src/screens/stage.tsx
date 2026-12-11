// Backdrop, embers and floor sigils for the battle stage.
export const EMBERS = Array.from({ length: 16 }, (_, i) => ({ left: (i * 37) % 100, delay: (i * 1.7) % 9, dur: 7 + (i * 5) % 6 }));
export function Backdrop() {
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

export function Sigil({ color }: { color: string }) {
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

