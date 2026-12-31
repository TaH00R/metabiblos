import { useEffect, useRef, useState } from "react";
import { api, type PreviewStyle } from "./api.ts";
import type { Theme } from "./types.ts";

const COLORS: [keyof Theme["colors"], string][] = [
  ["background", "Background"],
  ["surface", "Panels"],
  ["text", "Text"],
  ["muted", "Quiet text"],
  ["accent", "Links and accents"],
  ["border", "Lines"],
  ["codeBackground", "Code background"],
  ["codeText", "Code text"],
];
const FONT_NAMES = { serif: "Book serif", humanist: "Humanist sans", slab: "Slab serif", sans: "System sans", mono: "Monospace" };
const VIEWS = [
  ["Phone", 360],
  ["Tablet", 768],
  ["Desktop", 1440],
] as const;

export function contrast(a: string, b: string): number {
  const light = (hex: string) => {
    const [r = 0, g = 0, bl = 0] = [1, 3, 5].map((i) => {
      const v = parseInt(hex.slice(i, i + 2), 16) / 255;
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const [x, y] = [light(a), light(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** Color pairs the server refuses below 4.5:1. */
export function unreadable(theme: Theme): string[] {
  const c = theme.colors;
  const pairs: [string, string, string][] = [
    ["Text on background", c.text, c.background],
    ["Text on panels", c.text, c.surface],
    ["Quiet text on background", c.muted, c.background],
    ["Quiet text on panels", c.muted, c.surface],
    ["Accent on background", c.accent, c.background],
    ["Accent on panels", c.accent, c.surface],
    ["Code text on code background", c.codeText, c.codeBackground],
  ];
  return pairs.filter(([, a, b]) => contrast(a, b) < 4.5).map(([name, a, b]) => `${name}: ${contrast(a, b).toFixed(1)}:1`);
}

interface Props {
  id: string;
  theme: Theme;
  onChange: (theme: Theme) => void;
  save: () => Promise<boolean>;
}

export function Design({ id, theme: saved, onChange, save }: Props) {
  const [presets, setPresets] = useState<Theme[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [style, setStyle] = useState<PreviewStyle | null>(null);
  const latest = useRef(saved);
  latest.current = saved;
  const [width, setWidth] = useState(() => (innerWidth < 832 ? 360 : 1440));
  const [ready, setReady] = useState(false);
  // An unreadable choice stays a draft here until it is fixed, so it is never saved.
  const [draft, setDraft] = useState<Theme | null>(null);
  const theme = draft ?? saved;
  const issues = unreadable(theme);

  useEffect(() => {
    // The preview is rendered from the saved book, so pending text edits go first.
    void save().then(() => setReady(true));
    api.themes().then(setPresets, (e: Error) => setError(e.message));
  }, [save]);

  useEffect(() => {
    if (!ready) return;
    let current = true;
    api.preview(id, latest.current).then(
      (next) => current && setUrl(next),
      (e: Error) => current && setError(e.message),
    );
    return () => {
      current = false;
    };
  }, [id, ready]);

  // Later theme changes restyle the open page, which keeps its place and does not flash.
  useEffect(() => {
    if (!ready) return;
    const abort = new AbortController();
    const timer = setTimeout(() => {
      api.previewStyle(id, saved, abort.signal).then(
        (next) => {
          setStyle(next);
          setError(null);
        },
        (e: Error) => {
          if (!abort.signal.aborted) setError(e.message);
        },
      );
    }, 60);
    return () => {
      clearTimeout(timer);
      abort.abort();
    };
  }, [id, saved, ready]);

  const change = (next: Theme) => {
    if (unreadable(next).length) setDraft(next);
    else {
      setDraft(null);
      onChange(next);
    }
  };
  const preset = presets.find((p) => p.id === theme.id);
  const range = (label: string, key: "fontSize" | "lineHeight" | "contentWidth", min: number, max: number, step: number, unit: string) => (
    <label>
      {label}: {theme[key]}
      {unit}
      <input type="range" min={min} max={max} step={step} value={theme[key]} onChange={(e) => change({ ...theme, [key]: Number(e.target.value) })} />
    </label>
  );
  const select = <K extends "fontBody" | "fontHeading" | "fontCode" | "paragraphs" | "headings" | "navigation">(
    label: string,
    key: K,
    options: Record<Theme[K], string>,
  ) => (
    <label>
      {label}
      <select value={theme[key]} onChange={(e) => change({ ...theme, [key]: e.target.value as Theme[K] })}>
        {(Object.keys(options) as Theme[K][]).map((o) => (
          <option key={o} value={o}>
            {options[o]}
          </option>
        ))}
      </select>
    </label>
  );

  return (
    <div className="design">
      <form className="controls" aria-label="Theme" onSubmit={(e) => e.preventDefault()}>
        <fieldset>
          <legend>Theme</legend>
          <div className="presets">
            {presets.map((p) => (
              <button key={p.id} type="button" aria-pressed={p.id === theme.id} onClick={() => change(p)}>
                <Swatch theme={p} />
                {p.name}
              </button>
            ))}
          </div>
          <button type="button" disabled={!preset || JSON.stringify(preset) === JSON.stringify(theme)} onClick={() => preset && change(preset)}>
            Reset to {preset?.name ?? "preset"}
          </button>
        </fieldset>
        {issues.length > 0 && (
          <div className="notice error" role="alert">
            <strong>These colors are too hard to read, so they are not applied.</strong> Text needs a contrast of 4.5:1.
            <ul>
              {issues.map((i) => (
                <li key={i}>{i}</li>
              ))}
            </ul>
          </div>
        )}
        <fieldset>
          <legend>Type</legend>
          {select("Body font", "fontBody", FONT_NAMES)}
          {select("Heading font", "fontHeading", FONT_NAMES)}
          {range("Text size", "fontSize", 12, 32, 1, " px")}
          {range("Line height", "lineHeight", 1.2, 2.4, 0.05, "")}
          {range("Text width", "contentWidth", 30, 120, 2, " characters")}
          {select("Paragraphs", "paragraphs", { spaced: "Space between", indented: "First-line indent" })}
          {select("Headings", "headings", {
            plain: "Plain",
            centered: "Centered",
            ruled: "Ruled",
            prompt: "Prompt mark",
            caps: "Spaced capitals",
          })}
          {select("Contents on wide screens", "navigation", { sidebar: "Always visible", drawer: "Open on demand" })}
        </fieldset>
        <fieldset className="colors">
          <legend>Colors</legend>
          {COLORS.map(([key, label]) => (
            <label key={key}>
              <input
                type="color"
                value={theme.colors[key]}
                onChange={(e) => change({ ...theme, colors: { ...theme.colors, [key]: e.target.value } })}
              />
              {label}
            </label>
          ))}
        </fieldset>
      </form>
      <main className="preview">
        <div className="row" role="group" aria-label="Preview size">
          {VIEWS.map(([name, w]) => (
            <button key={name} type="button" aria-pressed={width === w} onClick={() => setWidth(w)}>
              {name}
            </button>
          ))}
        </div>
        {error && (
          <div className="notice error" role="alert">
            The preview could not be made. {error}
          </div>
        )}
        {url ? <Frame url={url} width={width} style={style} /> : !error && <p role="status">Preparing preview…</p>}
      </main>
    </div>
  );
}

function Swatch({ theme }: { theme: Theme }) {
  const c = theme.colors;
  return (
    <svg viewBox="0 0 48 28" aria-hidden="true">
      <rect width="48" height="28" fill={c.background} stroke={c.border} />
      <rect x="6" y="6" width="22" height="4" fill={c.accent} />
      <rect x="6" y="13" width="36" height="2.5" fill={c.text} />
      <rect x="6" y="18" width="30" height="2.5" fill={c.muted} />
    </svg>
  );
}

/** Shows the page at a true device width, scaled down when the window is narrower. */
function Frame({ url, width, style }: { url: string; width: number; style: PreviewStyle | null }) {
  const frame = useRef<HTMLIFrameElement>(null);
  // The sandboxed page has no origin to name, and a theme is not a secret.
  const restyle = () => style && frame.current?.contentWindow?.postMessage(style, "*");
  useEffect(() => {
    restyle();
  });
  const box = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState({ width: 0, height: 0 });
  useEffect(() => {
    if (!box.current) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setRoom({ width: entry.contentRect.width, height: entry.contentRect.height });
    });
    observer.observe(box.current);
    return () => observer.disconnect();
  }, []);
  const scale = room.width ? Math.min(1, room.width / width) : 1;
  return (
    <div className="frame" ref={box}>
      <iframe
        ref={frame}
        onLoad={restyle}
        title="Book preview"
        src={url}
        sandbox="allow-scripts"
        style={{ width, height: room.height / scale, transform: `scale(${scale})`, left: Math.max(0, (room.width - width * scale) / 2) }}
      />
    </div>
  );
}

