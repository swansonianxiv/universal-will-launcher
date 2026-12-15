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
    id: "abyss-navy",
    name: "Ink Navy",
    description: "Deep ink-tinted surfaces with a cobalt blue accent",
    swatches: ["#0f1219", "#151923", "#2563eb"],
  },
  {
    id: "oled",
    name: "OLED Black",
    description: "True pitch-black canvas with crisp low-glare surfaces",
    swatches: ["#000000", "#0a0a0c", "#3b82f6"],
  },
  {
    id: "tokyonight",
    name: "Tokyo Night",
    description: "Deep indigo night surfaces with luminous electric blue",
    swatches: ["#1a1b26", "#24283b", "#7aa2f7"],
  },
  {
    id: "catppuccin",
    name: "Catppuccin Mocha",
    description: "Soothing pastel mocha surfaces with a soft mauve accent",
    swatches: ["#181825", "#1e1e2e", "#cba6f7"],
  },
  {
    id: "materia",
    name: "Materia",
    description: "Classic 1997 RPG royal-blue beveled windows with retro menu cues",
    swatches: ["#041068", "#0c26a0", "#50e8c8"],
  },
  {
    id: "vibeslop",
    name: "Vibeslop",
    description: "Unchecked AI-generated neon gradients, gratuitous glows, clashing borders, and pulsing sparkles",
    swatches: ["#a855f7", "#00f5ff", "#ff00cc"],
  },
];

export function resolveThemeId(themeId: string): string {
  return THEMES.some((t) => t.id === themeId) ? themeId : "slate-cobalt";
}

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
  const valid = resolveThemeId(themeId);
  document.documentElement.setAttribute("data-theme", valid);
  syncMateriaAudio(valid === "materia" && !muteSfx);
}
