import { describe, expect, test } from "bun:test";
import {
  appReducer,
  createLatestRequestGuard,
  INITIAL_APP_STATE,
  selectActiveGame,
  selectActiveGameMods,
} from "./appStore";
import { formatBytes, formatCompactNumber, formatRelativeUnix, formatSlotIndex } from "./format";
import { resolveThemeId, THEMES } from "./themes";
import type { GameHealthStatus, GameLoadoutState, InstalledGame, ModItem } from "../types";

function makeGame(id: string): InstalledGame {
  return {
    id,
    definitionId: id,
    name: id.toUpperCase(),
    shortName: id.toUpperCase(),
    engine: "UE4",
    installDir: `/games/${id}`,
    paksDir: `/games/${id}/Paks`,
    modsDeployDir: `/games/${id}/Paks/~mods`,
    contentDir: `/games/${id}/Content`,
    binariesDir: null,
    executablePath: null,
    steamAppId: null,
    gamebananaId: null,
    source: "steam",
    launchMode: "auto",
    forceModLaunchOptions: true,
    requiredModArgs: [],
    requiredDllOverrides: [],
    customLaunchCommand: null,
    launchArgs: "",
    usesSig: true,
    usesUtoc: false,
    supportsSzModlib: false,
    supportsUe4ss: false,
    hasEac: false,
    protonOverride: null,
    useGamemode: false,
    useMangohud: false,
    extraEnv: "",
    protonLaunchHint: null,
    notes: null,
    lastDeployedAt: null,
  };
}

function makeMod(id: string, gameId: string, priority: number): ModItem {
  return {
    id,
    gameId,
    name: id,
    folderName: id,
    folderPath: `/mods/${gameId}/${id}`,
    enabled: true,
    priority,
    author: null,
    description: null,
    category: null,
    rootCategory: null,
    subCategory: null,
    version: null,
    previewUrl: null,
    homepageUrl: null,
    gamebananaModId: null,
    gamebananaModelType: null,
    gamebananaDateUpdated: null,
    installedAt: "2026-01-01T00:00:00Z",
    updatedAt: null,
    sizeBytes: 100,
    paks: [],
    hasUe4ss: false,
    hasLogicMods: false,
    hasSzModlib: false,
    hasAssetReplacements: false,
    fileCount: 1,
  };
}

function makeHealth(gameId: string, deployUpToDate: boolean): GameHealthStatus {
  return {
    gameId,
    installExists: true,
    paksExists: true,
    defaultSigFound: true,
    defaultSigName: null,
    deployedModCount: 1,
    ue4ssInstalled: false,
    asiLoaderInstalled: false,
    dbfzEacBypassReady: false,
    szModlibInstalled: false,
    protonLaunchHint: null,
    warnings: [],
    deployUpToDate,
    sameFilesystemForHardlink: true,
    hasCaseConflictModsDir: false,
    launchPlan: {
      gameId,
      effectiveMode: "steamApplaunch",
      forcedArgs: [],
      detectedHookDlls: [],
      effectiveDllOverrides: [],
      wineDllOverridesEnv: null,
      commandPreview: "",
      steamLaunchOptionsLine: "",
      detectedProtonName: null,
      detectedProtonPath: null,
      compatDataPath: null,
      steamLocalconfigSynced: true,
      reason: "",
    },
  };
}

describe("appReducer", () => {
  test("applyLoadout replaces only target game mods, profiles, and deploySlots", () => {
    const start = {
      ...INITIAL_APP_STATE,
      games: [makeGame("ggst"), makeGame("dbfz")],
      allMods: [makeMod("g1", "ggst", 0), makeMod("g2", "ggst", 1), makeMod("d1", "dbfz", 0)],
      deploySlots: { g1: "b", g2: "a", d1: "a" },
    };

    const loadout: GameLoadoutState = {
      gameId: "ggst",
      mods: [makeMod("g1", "ggst", 0)],
      profiles: [],
      activeProfileId: "p-new",
      deploySlots: { g1: "a" },
    };

    const next = appReducer(start, { type: "applyLoadout", loadout });
    expect(next.allMods.map((m) => m.id)).toEqual(["d1", "g1"]);
    expect(next.deploySlots).toEqual({ d1: "a", g1: "a" });
    expect(next.settings.activeProfiles.ggst).toBe("p-new");
    expect(selectActiveGame(next)?.id).toBe("ggst");
    expect(selectActiveGameMods(next, selectActiveGame(next)).map((m) => m.id)).toEqual(["g1"]);
  });

  test("upsertDownload updates in place and clearCompletedDownloads keeps active tasks", () => {
    let state = appReducer(INITIAL_APP_STATE, {
      type: "upsertDownload",
      event: {
        taskId: "t1",
        gameId: "ggst",
        modName: "Mod A",
        fileName: "a.zip",
        downloadedBytes: 50,
        totalBytes: 100,
        status: "downloading",
        error: null,
      },
    });
    state = appReducer(state, {
      type: "upsertDownload",
      event: {
        taskId: "t2",
        gameId: "ggst",
        modName: "Mod B",
        fileName: "b.zip",
        downloadedBytes: 100,
        totalBytes: 100,
        status: "completed",
        error: null,
      },
    });
    state = appReducer(state, { type: "clearCompletedDownloads" });
    expect(state.downloads.map((d) => d.taskId)).toEqual(["t1"]);
  });

  test("setDeployUpToDate updates matching game health and ignores other games", () => {
    const start = {
      ...INITIAL_APP_STATE,
      health: makeHealth("ggst", true),
    };

    const ignored = appReducer(start, {
      type: "setDeployUpToDate",
      gameId: "dbfz",
      deployUpToDate: false,
    });
    expect(ignored.health).toBe(start.health);
    expect(ignored.health?.deployUpToDate).toBe(true);

    const updated = appReducer(start, {
      type: "setDeployUpToDate",
      gameId: "ggst",
      deployUpToDate: false,
    });
    expect(updated.health?.deployUpToDate).toBe(false);
    expect(updated.health?.gameId).toBe("ggst");
    expect(updated.health?.deployedModCount).toBe(1);

    const empty = appReducer(INITIAL_APP_STATE, {
      type: "setDeployUpToDate",
      gameId: "ggst",
      deployUpToDate: true,
    });
    expect(empty.health).toBeNull();
  });

  test("createLatestRequestGuard invalidates older tokens", () => {
    const guard = createLatestRequestGuard();
    const first = guard.next();
    const second = guard.next();
    expect(first()).toBe(false);
    expect(second()).toBe(true);
    guard.invalidate();
    expect(second()).toBe(false);
  });
});

describe("format helpers", () => {
  test("formats bytes, counts, slots, and relative times", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatCompactNumber(1500)).toBe("1.5K");
    expect(formatSlotIndex(0)).toBe("01");
    expect(formatRelativeUnix(1000, 1030 * 1000)).toBe("just now");
    expect(formatRelativeUnix(1000, 4700 * 1000)).toBe("1h ago");
  });
});

describe("themes", () => {
  test("includes oled, tokyonight, catppuccin, vibeslop and falls back removed graphite-sky to slate-cobalt", () => {
    const ids = THEMES.map((t) => t.id);
    expect(ids).toContain("oled");
    expect(ids).toContain("tokyonight");
    expect(ids).toContain("catppuccin");
    expect(ids).toContain("vibeslop");
    expect(ids).not.toContain("graphite-sky");
    expect(resolveThemeId("oled")).toBe("oled");
    expect(resolveThemeId("tokyonight")).toBe("tokyonight");
    expect(resolveThemeId("catppuccin")).toBe("catppuccin");
    expect(resolveThemeId("vibeslop")).toBe("vibeslop");
    expect(resolveThemeId("graphite-sky")).toBe("slate-cobalt");
  });
});
