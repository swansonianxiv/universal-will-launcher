export interface ThemeDefinition {
  id: string;
  name: string;
  description: string;
  swatches: [string, string, string];
}

export const THEMES: ThemeDefinition[] = [
  {
    id: "slate-cobalt",
    name: "Graphite Cobalt",
    description: "Neutral dark grey surfaces with a cobalt blue accent",
    swatches: ["#141518", "#1a1b1f", "#2563eb"],
  },
  {
    id: "graphite-sky",
    name: "Graphite Sky",
    description: "Neutral charcoal surfaces with a clear sky blue accent",
    swatches: ["#141517", "#1a1c1f", "#0284c7"],
  },
  {
    id: "abyss-navy",
    name: "Ink Navy",
    description: "Deep ink-tinted surfaces with a cobalt blue accent",
    swatches: ["#0f1219", "#151923", "#2563eb"],
  },
  {
    id: "materia",
    name: "Materia",
    description: "Classic 1997 RPG royal-blue beveled windows with retro menu cues",
    swatches: ["#041068", "#0c26a0", "#50e8c8"],
  },
];

let materiaAudioCtx: AudioContext | null = null;
let materiaAudioBound = false;
let lastHoveredControl: Element | null = null;

function playMateriaSfx(kind: "move" | "confirm") {
  try {
    const AudioCtor =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtor) return;
    if (kind === "move") {
      // Avoid creating/resuming AudioContext on passive hover before a user click.
      if (!materiaAudioCtx || materiaAudioCtx.state !== "running") return;
    } else {
      if (!materiaAudioCtx) materiaAudioCtx = new AudioCtor();
      if (materiaAudioCtx.state === "suspended") {
        materiaAudioCtx.resume().catch(() => {});
      }
    }

    const ctx = materiaAudioCtx;
    const now = ctx.currentTime;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "triangle";

    if (kind === "move") {
      osc.frequency.setValueAtTime(880, now);
      osc.frequency.setValueAtTime(1046.5, now + 0.014);
      gain.gain.setValueAtTime(0.032, now);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.042);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now);
      osc.stop(now + 0.045);
    } else {
      osc.frequency.setValueAtTime(1046.5, now);
      osc.frequency.setValueAtTime(1396.9, now + 0.032);
      gain.gain.setValueAtTime(0.05, now);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.095);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now);
      osc.stop(now + 0.1);
    }
  } catch {
    // Ignore audio device/autoplay errors so UI interaction is never blocked.
  }
}

const MATERIA_CONTROL_SELECTOR = 'button:not(:disabled), [role="option"]';

function onMateriaMouseOver(e: MouseEvent) {
  const target = (e.target as Element | null)?.closest(MATERIA_CONTROL_SELECTOR) ?? null;
  if (target && target !== lastHoveredControl) {
    lastHoveredControl = target;
    playMateriaSfx("move");
  } else if (!target) {
    lastHoveredControl = null;
  }
}

function onMateriaClick(e: MouseEvent) {
  if ((e.target as Element | null)?.closest(MATERIA_CONTROL_SELECTOR)) {
    playMateriaSfx("confirm");
  }
}

function syncMateriaAudio(active: boolean) {
  if (active && !materiaAudioBound) {
    document.addEventListener("mouseover", onMateriaMouseOver, { passive: true });
    document.addEventListener("click", onMateriaClick, { passive: true });
    materiaAudioBound = true;
  } else if (!active && materiaAudioBound) {
    document.removeEventListener("mouseover", onMateriaMouseOver);
    document.removeEventListener("click", onMateriaClick);
    lastHoveredControl = null;
    materiaAudioBound = false;
    if (materiaAudioCtx) {
      materiaAudioCtx.close().catch(() => {});
      materiaAudioCtx = null;
    }
  }
}

export function applyTheme(themeId: string, muteSfx = false) {
  const valid = THEMES.some((t) => t.id === themeId) ? themeId : "slate-cobalt";
  document.documentElement.setAttribute("data-theme", valid);
  syncMateriaAudio(valid === "materia" && !muteSfx);
}

export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, idx);
  return `${val >= 10 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

export function formatCompactNumber(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

export function formatPriorityPrefix(index: number): string {
  const tildes = Math.floor(index / 26);
  const letter = String.fromCharCode(97 + (index % 26));
  return `${"~".repeat(tildes)}${letter}`;
}

export function formatSlotIndex(index: number): string {
  return String(index + 1).padStart(2, "0");
}

export function formatRelativeUnix(ts: number): string {
  if (!ts) return "";
  const diffSec = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (diffSec < 60) return "just now";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  if (diffSec < 2592000) return `${Math.floor(diffSec / 86400)}d ago`;
  if (diffSec < 31536000) return `${Math.floor(diffSec / 2592000)}mo ago`;
  return `${Math.floor(diffSec / 31536000)}y ago`;
}
