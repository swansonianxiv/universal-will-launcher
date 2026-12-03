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
];

export function applyTheme(themeId: string) {
  const valid = THEMES.some((t) => t.id === themeId) ? themeId : "slate-cobalt";
  document.documentElement.setAttribute("data-theme", valid);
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
