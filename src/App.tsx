import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  Loader2,
  XCircle,
} from "lucide-react";
import { api } from "./api";
import { ContactSheet } from "./components/ContactSheet";
import { CustomStyleModal } from "./components/CustomStyleModal";
import {
  OverridesExportModal,
  SettingsModal,
} from "./components/Modals";
import { PreviewPanel } from "./components/PreviewPanel";
import { SceneViewport } from "./components/SceneViewport";
import {
  SidebarTree,
  type SelectedFolderScope,
} from "./components/SidebarTree";
import { TopBar } from "./components/TopBar";
import {
  ALL_THEMES,
  THEME_BY_ID,
  getSceneOverride,
  overrideKeyForScene,
  type ActivityBadge,
  type ActivityBadgeOverride,
  type AppConfig,
  type BatchProgressDto,
  type CameraOverride,
  type CenterViewMode,
  type CustomStyleSpec,
  type FolderNodeDto,
  type IntentBadge,
  type IntentBadgeOverride,
  type LibraryDto,
  type MeshTheme,
  type Mo2ModFilter,
  type OverrideStore,
  type SceneDto,
  type SceneOverride,
  type SelectedSceneInfoDto,
  type StatusFilter,
} from "./types";

function collectFolderIndices(node: FolderNodeDto, out: number[]) {
  for (const idx of node.scene_indices) out.push(idx);
  for (const sub of node.subfolders) collectFolderIndices(sub, out);
}

function formatLibraryStatus(verb: string, lib: LibraryDto): string {
  if (lib.mo2) {
    const filterLabel =
      lib.mo2.filter === "enabled_only"
        ? "Enabled"
        : lib.mo2.filter === "disabled_only"
          ? "Disabled"
          : "All";
    return `${verb} ${lib.packs.length}/${lib.mo2.total_pack_count} pack(s) [MO2 '${lib.mo2.active_profile}' · ${filterLabel}], ${lib.scenes.length} scene(s).`;
  }
  return `${verb} ${lib.packs.length} pack(s), ${lib.scenes.length} scene(s).`;
}

function findFolderNode(
  node: FolderNodeDto,
  relPath: string,
): FolderNodeDto | null {
  if (node.rel_path === relPath) return node;
  for (const sub of node.subfolders) {
    const found = findFolderNode(sub, relPath);
    if (found) return found;
  }
  return null;
}

interface CopiedSceneSettings {
  sourceStem: string;
  timeNorm: number;
  /** Only populated when the source scene actually has a custom camera override (null keeps target on Auto Camera). */
  camera: CameraOverride | null;
  effectiveMaleSosBends: number[];
  effectiveSchlong: boolean;
  effectiveProps: boolean;
  hiddenAnimObjects: string[];
  effectiveFurniture: boolean;
  effectiveMagic: boolean;
  climaxOverride: boolean | null;
  packBadgeOverride: boolean | null;
  effectiveIntent: IntentBadge | null;
  effectiveActivity: ActivityBadge | null;
  effectiveSecondaryActivity: ActivityBadge | null;
}

/** Expand saved per-actor bends (or legacy single `sos_bend`) into clean actorIdx -> bend map. */
function restoreActorSosBends(
  sc: SceneDto,
  ov: SceneOverride | undefined,
): Record<number, number> {
  const out: Record<number, number> = {};
  if (!ov) return out;
  const perActor = ov.actor_sos_bends;
  if (perActor && Object.keys(perActor).length > 0) {
    for (const [k, v] of Object.entries(perActor)) {
      const idx = Number(k);
      if (
        Number.isInteger(idx) &&
        sc.actor_sexes[idx] === "male" &&
        typeof v === "number"
      ) {
        out[idx] = v;
      }
    }
    return out;
  }
  // Legacy single `sos_bend` fallback -> applies to all male actors in the scene
  if (ov.sos_bend != null) {
    sc.actor_sexes.forEach((sex, idx) => {
      if (sex === "male") out[idx] = ov.sos_bend!;
    });
  }
  return out;
}

export function App() {
  const [loading, setLoading] = useState(true);
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [overrides, setOverrides] = useState<OverrideStore>({ scenes: {} });
  const [library, setLibrary] = useState<LibraryDto>({
    packs: [],
    scenes: [],
    mo2: null,
  });
  const [engineOk, setEngineOk] = useState(false);
  const [engineError, setEngineError] = useState<string | null>(null);

  // Explorer & View state
  const [viewMode, setViewMode] = useState<CenterViewMode>("studio");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [scanning, setScanning] = useState(false);

  // Global persistent scope: false = All scenes (default), true = First / Origin scenes only
  const firstScenesOnly = config?.first_scenes_only ?? false;

  // Active scene & folder state
  const [selectedSceneIdx, setSelectedSceneIdx] = useState<number | null>(null);
  const [selectedFolder, setSelectedFolder] =
    useState<SelectedFolderScope | null>(null);
  const [sceneInfo, setSceneInfo] = useState<SelectedSceneInfoDto | null>(null);
  const [gridTheme, setGridTheme] = useState<string>("Ostim");

  // Studio editor controls
  const [timeNorm, setTimeNorm] = useState(0.25);
  const [camera, setCamera] = useState<CameraOverride | null>(null);
  const [actorSosBends, setActorSosBends] = useState<Record<number, number>>({});
  const [showSchlong, setShowSchlong] = useState<boolean | null>(null);
  const [showAnimObjects, setShowAnimObjects] = useState<boolean | null>(null);
  const [hiddenAnimObjects, setHiddenAnimObjects] = useState<string[]>([]);
  const [showFurniture, setShowFurniture] = useState<boolean | null>(null);
  const [showMagicBadge, setShowMagicBadge] = useState<boolean | null>(null);
  const [showClimaxBadge, setShowClimaxBadge] = useState<boolean | null>(null);
  const [showPackBadge, setShowPackBadge] = useState<boolean | null>(null);
  const [intentBadge, setIntentBadge] = useState<IntentBadgeOverride | null>(null);
  const [activityBadge, setActivityBadge] = useState<ActivityBadgeOverride | null>(null);
  const [secondaryActivityBadge, setSecondaryActivityBadge] =
    useState<ActivityBadgeOverride | null>(null);
  const [copiedSettings, setCopiedSettings] = useState<CopiedSceneSettings | null>(null);
  const effectiveCamRef = useRef<CameraOverride>({
    azimuth_deg: 0,
    elevation_deg: 10,
    zoom: 1,
    pan_x: 0,
    pan_y: 0,
  });
  const [isDirty, setIsDirty] = useState(false);
  const [isPlaying, setIsPlaying] = useState(false);
  const [forging, setForging] = useState(false);
  const [lastForgeMs, setLastForgeMs] = useState<number | null>(null);
  const [forgedRevision, setForgedRevision] = useState(0);

  // Batch & Modals & Status
  const [batch, setBatch] = useState<BatchProgressDto>({
    running: false,
    label: "",
    job_kind: "studio3d",
    done: 0,
    total: 0,
    errors: 0,
    finished_msg: null,
  });
  const batchPollInFlightRef = useRef(false);
  const [statusMsg, setStatusMsg] = useState("Ready.");
  const [modal, setModal] = useState<
    "settings" | "overrides" | "customStyles" | null
  >(null);
  const [editingCustomStyleId, setEditingCustomStyleId] = useState<string | null>(
    null,
  );

  // Synchronously select a scene and restore all saved overrides in one React render batch
  // so neither the 3D viewport nor the icon preview ever flashes a default/stale camera or badges.
  const selectSceneWithOverrides = useCallback(
    (
      idx: number | null,
      lib: LibraryDto,
      ovStore: OverrideStore,
      cfg: AppConfig,
    ) => {
      setSelectedSceneIdx(idx);
      setIsPlaying(false);
      setLastForgeMs(null);
      setIsDirty(false);
      if (idx === null) {
        setSceneInfo(null);
        setTimeNorm(cfg.default_time);
        setCamera(null);
        setActorSosBends({});
        setShowSchlong(null);
        setShowAnimObjects(null);
        setHiddenAnimObjects([]);
        setShowFurniture(null);
        setShowMagicBadge(null);
        setShowClimaxBadge(null);
        setShowPackBadge(null);
        setIntentBadge(null);
        setActivityBadge(null);
        setSecondaryActivityBadge(null);
        return;
      }
      const sc = lib.scenes[idx];
      if (!sc) return;
      const ov = getSceneOverride(ovStore, sc);
      setTimeNorm(ov?.time ?? cfg.default_time);
      setCamera(
        ov?.camera
          ? {
              ...ov.camera,
              pan_x: ov.camera.pan_x ?? 0,
              pan_y: ov.camera.pan_y ?? 0,
              auto_frame: Boolean(ov.camera.auto_frame),
            }
          : null,
      );
      setActorSosBends(restoreActorSosBends(sc, ov));
      setShowSchlong(ov?.show_schlong ?? null);
      setShowAnimObjects(ov?.show_anim_objects ?? null);
      setHiddenAnimObjects(ov?.hidden_anim_objects ? [...ov.hidden_anim_objects] : []);
      setShowFurniture(ov?.show_furniture ?? null);
      setShowMagicBadge(ov?.show_magic_badge ?? null);
      setShowClimaxBadge(ov?.show_climax_badge ?? null);
      setShowPackBadge(ov?.show_pack_badge ?? null);
      setIntentBadge(ov?.intent_badge ?? null);
      setActivityBadge(ov?.activity_badge ?? null);
      setSecondaryActivityBadge(ov?.secondary_activity_badge ?? null);
    },
    [],
  );

  const selectSceneByIndex = useCallback(
    (idx: number | null) => {
      if (!config) {
        setSelectedSceneIdx(idx);
        return;
      }
      selectSceneWithOverrides(idx, library, overrides, config);
    },
    [config, library, overrides, selectSceneWithOverrides],
  );

  // Bootstrap from Rust backend
  useEffect(() => {
    api
      .getBootstrap()
      .then((boot) => {
        setConfig(boot.config);
        setOverrides(boot.overrides);
        setEngineOk(boot.engine_ok);
        setEngineError(boot.engine_error);
        setLibrary(boot.library);
        if (boot.config.selected_themes.length > 0) {
          setGridTheme(boot.config.selected_themes[0]);
        }
        const firstIdx = boot.config.first_scenes_only
          ? (boot.library.scenes.find((s) => s.is_first_scene && s.has_all_hkx)
              ?.index ??
            boot.library.scenes.find((s) => s.has_all_hkx)?.index ??
            boot.library.scenes[0]?.index ??
            null)
          : (boot.library.scenes.find((s) => !s.is_hub && s.has_all_hkx)
              ?.index ??
            boot.library.scenes.find((s) => s.has_all_hkx)?.index ??
            boot.library.scenes[0]?.index ??
            null);
        selectSceneWithOverrides(
          firstIdx,
          boot.library,
          boot.overrides,
          boot.config,
        );
        setStatusMsg(formatLibraryStatus("Loaded", boot.library));
      })
      .catch((err) => {
        setStatusMsg(`Bootstrap error: ${err}`);
      })
      .finally(() => setLoading(false));
  }, [selectSceneWithOverrides]);

  // Load selected scene clips & metadata from Rust backend
  useEffect(() => {
    if (selectedSceneIdx === null || !config) {
      setSceneInfo(null);
      return;
    }
    const sc = library.scenes[selectedSceneIdx];
    if (!sc) return;

    let alive = true;
    api
      .selectScene(selectedSceneIdx)
      .then((info) => {
        if (alive) setSceneInfo(info);
      })
      .catch(() => {
        if (alive) setSceneInfo(null);
      });

    return () => {
      alive = false;
    };
  }, [selectedSceneIdx, library]);

  // Visible scenes after First-Scenes, Status, and Search filters
  const visibleScenes = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const selThemes = config?.selected_themes ?? [];
    const selCustom = config?.selected_custom_styles ?? [];
    const totalSelected = selThemes.length + selCustom.length;
    const isForgedAllSelected = (s: SceneDto) =>
      totalSelected > 0 &&
      selThemes.every((t) => s.forged_themes.includes(t)) &&
      selCustom.every((cid) => (s.forged_custom_styles ?? []).includes(cid));
    return library.scenes.filter((s) => {
      if (firstScenesOnly && !s.is_first_scene) return false;
      if (statusFilter === "custom" && !getSceneOverride(overrides, s)) return false;
      if (statusFilter === "forged") {
        if (!isForgedAllSelected(s)) {
          return false;
        }
      }
      if (statusFilter === "missing") {
        if (totalSelected > 0 && isForgedAllSelected(s)) {
          return false;
        }
      }
      if (q) {
        const hay =
          `${s.stem} ${s.display_name} ${s.pack_name} ${s.rel_dir} ${s.actor_summary} ${s.tags.join(" ")} ${s.detected_activity ?? ""} ${s.detected_secondary_activity ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [
    library.scenes,
    firstScenesOnly,
    statusFilter,
    searchQuery,
    config?.selected_themes,
    config?.selected_custom_styles,
    overrides.scenes,
  ]);

  const visibleSceneSet = useMemo(
    () => new Set(visibleScenes.map((s) => s.index)),
    [visibleScenes],
  );

  const activeScene: SceneDto | null =
    selectedSceneIdx !== null
      ? (library.scenes[selectedSceneIdx] ?? null)
      : null;

  // Poll batch job progress when active (guarded against overlapping async polls)
  useEffect(() => {
    if (!batch.running) return;
    let alive = true;
    const id = window.setInterval(async () => {
      if (batchPollInFlightRef.current) return;
      batchPollInFlightRef.current = true;
      try {
        const p = await api.getBatchProgress();
        if (!alive) return;
        setBatch(p);
        if (!p.running) {
          if (p.finished_msg) setStatusMsg(p.finished_msg);
          const refreshed = await api.refreshForgedStatus();
          if (!alive) return;
          setLibrary(refreshed);
          setForgedRevision((r) => r + 1);
          if (selectedSceneIdx !== null) {
            api.selectScene(selectedSceneIdx).then(setSceneInfo).catch(() => {});
          }
        }
      } catch (e) {
        if (alive) setStatusMsg(`Batch poll error: ${e}`);
      } finally {
        batchPollInFlightRef.current = false;
      }
    }, 150);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [batch.running, selectedSceneIdx]);

  // Helper: persist config changes cleanly
  const updateConfig = useCallback(
    async (next: AppConfig, reloadEngine = false) => {
      setConfig(next);
      const res = await api.saveConfig(next, reloadEngine);
      setEngineOk(res.engine_ok);
      setEngineError(res.engine_error);
      if (res.synced_overrides) {
        setOverrides(res.synced_overrides);
      }
      const refreshed = await api.refreshForgedStatus();
      setLibrary(refreshed);
      setForgedRevision((r) => r + 1);
      if (selectedSceneIdx !== null) {
        api.selectScene(selectedSceneIdx).then(setSceneInfo).catch(() => {});
      }
      setStatusMsg(
        reloadEngine
          ? res.engine_ok
            ? "Settings saved & 3D mesh assets reloaded."
            : `Settings saved, but asset load failed: ${res.engine_error}`
          : "Settings saved.",
      );
    },
    [selectedSceneIdx],
  );

  const handleToggleTheme = (theme: MeshTheme) => {
    if (!config) return;
    const exists = config.selected_themes.includes(theme);
    const nextThemes = exists
      ? config.selected_themes.filter((t) => t !== theme)
      : [...config.selected_themes, theme];
    const selCustom = config.selected_custom_styles ?? [];
    if (nextThemes.length === 0 && selCustom.length === 0) return; // Always keep at least 1 style active
    const ordered = ALL_THEMES.map((t) => t.id).filter((id) =>
      nextThemes.includes(id),
    );
    updateConfig({ ...config, selected_themes: ordered }, false);
    if (!gridTheme.startsWith("custom:") && ordered.length > 0 && !ordered.includes(gridTheme as MeshTheme)) {
      setGridTheme(ordered[0]);
    }
  };

  const handleToggleCustomStyle = (styleId: string) => {
    if (!config) return;
    const cur = config.selected_custom_styles ?? [];
    const exists = cur.includes(styleId);
    const nextCustom = exists
      ? cur.filter((id) => id !== styleId)
      : [...cur, styleId];
    if (config.selected_themes.length === 0 && nextCustom.length === 0) return;
    updateConfig({ ...config, selected_custom_styles: nextCustom }, false);
  };

  const handleToggleAllThemes = () => {
    if (!config) return;
    const allBuiltIn = ALL_THEMES.map((t) => t.id);
    const allCustomIds = (config.custom_styles ?? []).map((s) => s.id);
    const allCurrentlySelected =
      config.selected_themes.length === allBuiltIn.length &&
      (config.selected_custom_styles ?? []).length === allCustomIds.length;
    if (allCurrentlySelected) {
      updateConfig(
        {
          ...config,
          selected_themes: ["Ostim"],
          selected_custom_styles: [],
        },
        false,
      );
    } else {
      updateConfig(
        {
          ...config,
          selected_themes: allBuiltIn,
          selected_custom_styles: allCustomIds,
        },
        false,
      );
    }
  };

  const handleSaveCustomStyles = async (
    nextStyles: CustomStyleSpec[],
    nextSelectedIds: string[],
  ) => {
    if (!config) return;
    const ensureAtLeastOne =
      config.selected_themes.length === 0 && nextSelectedIds.length === 0
        ? (["Ostim"] as MeshTheme[])
        : config.selected_themes;
    await updateConfig(
      {
        ...config,
        selected_themes: ensureAtLeastOne,
        custom_styles: nextStyles,
        selected_custom_styles: nextSelectedIds,
      },
      false,
    );
    // Refresh active scene metadata so icon_refs & dds_paths include any newly created custom styles
    if (selectedSceneIdx !== null) {
      api
        .selectScene(selectedSceneIdx)
        .then((info) => setSceneInfo(info))
        .catch(() => {});
    }
  };

  const handleFirstScenesOnlyChange = useCallback(
    async (onlyFirst: boolean) => {
      if (!config || config.first_scenes_only === onlyFirst) return;
      const next: AppConfig = { ...config, first_scenes_only: onlyFirst };
      setConfig(next);
      try {
        await api.saveConfig(next, false);
        setStatusMsg(
          onlyFirst
            ? "Global scope: First / Origin scenes only (folders, batch, JSON updates & icon copying)."
            : "Global scope: All scenes (folders, batch, JSON updates & icon copying).",
        );
      } catch (e) {
        setStatusMsg(`Failed to save scope setting: ${e}`);
      }
    },
    [config],
  );

  const runScanWith = useCallback(
    async (
      opts: {
        scanRoot?: string;
        mo2Filter?: Mo2ModFilter;
        mo2Profile?: string | null;
      },
      verb: string,
      preserveActive: boolean,
    ) => {
      setScanning(true);
      try {
        const prevStem = preserveActive
          ? (activeScene?.stem.toLowerCase() ?? null)
          : null;
        const lib = await api.scanMods(opts);
        setLibrary(lib);
        const nextOverrides = lib.synced_overrides ?? overrides;
        if (lib.synced_overrides) {
          setOverrides(lib.synced_overrides);
        }
        if (lib.engine_ok !== undefined) {
          setEngineOk(lib.engine_ok);
          setEngineError(lib.engine_error ?? null);
        }
        let nextCfg = config;
        if (lib.synced_config) {
          nextCfg = lib.synced_config;
          setConfig(nextCfg);
        } else if (config) {
          nextCfg = {
            ...config,
            scan_root: opts.scanRoot ?? config.scan_root,
            mo2_mod_filter: opts.mo2Filter ?? config.mo2_mod_filter,
            mo2_profile:
              opts.mo2Profile !== undefined
                ? opts.mo2Profile
                : opts.scanRoot && opts.scanRoot !== config.scan_root
                  ? null
                  : config.mo2_profile,
          };
          setConfig(nextCfg);
        }
        setSelectedFolder(null);
        const onlyFirst = nextCfg?.first_scenes_only ?? false;
        const matchedIdx =
          (prevStem
            ? lib.scenes.find((s) => s.stem.toLowerCase() === prevStem)?.index
            : undefined) ??
          (onlyFirst
            ? lib.scenes.find((s) => s.is_first_scene && s.has_all_hkx)?.index
            : lib.scenes.find((s) => !s.is_hub && s.has_all_hkx)?.index) ??
          lib.scenes.find((s) => s.has_all_hkx)?.index ??
          lib.scenes[0]?.index ??
          null;
        if (nextCfg) {
          selectSceneWithOverrides(matchedIdx, lib, nextOverrides, nextCfg);
        } else {
          setSelectedSceneIdx(matchedIdx);
        }
        setForgedRevision((r) => r + 1);
        setStatusMsg(formatLibraryStatus(verb, lib));
      } catch (e) {
        setStatusMsg(`Scan failed: ${e}`);
      } finally {
        setScanning(false);
      }
    },
    [activeScene, config, overrides, selectSceneWithOverrides],
  );

  const handleScanFolder = async () => {
    const dir = await api.pickFolder(config?.scan_root);
    if (!dir) return;
    await runScanWith({ scanRoot: dir }, `Scanned '${dir}':`, false);
  };

  const handleRescan = async () => {
    await runScanWith({}, "Rescanned:", true);
  };

  const handleMo2FilterChange = useCallback(
    async (mo2Filter: Mo2ModFilter) => {
      if (scanning || library.mo2?.filter === mo2Filter) return;
      await runScanWith({ mo2Filter }, "Filtered", true);
    },
    [scanning, library.mo2?.filter, runScanWith],
  );

  const handleMo2ProfileChange = useCallback(
    async (mo2Profile: string) => {
      if (scanning || library.mo2?.active_profile === mo2Profile) return;
      await runScanWith({ mo2Profile }, `Switched MO2 profile '${mo2Profile}':`, true);
    },
    [scanning, library.mo2?.active_profile, runScanWith],
  );

  const buildCurrentOverride = (): SceneOverride => {
    const defT = config?.default_time ?? 0.25;
    return {
      time: Math.abs(timeNorm - defT) > 0.002 ? timeNorm : null,
      camera: camera ? { ...camera } : null,
      sos_bend: null,
      actor_sos_bends: { ...actorSosBends },
      show_schlong: showSchlong,
      show_anim_objects: showAnimObjects,
      hidden_anim_objects: [...hiddenAnimObjects],
      show_furniture: showFurniture,
      show_magic_badge: showMagicBadge,
      show_climax_badge: showClimaxBadge,
      show_pack_badge: showPackBadge,
      intent_badge: intentBadge,
      activity_badge: activityBadge,
      secondary_activity_badge: secondaryActivityBadge,
    };
  };

  const isOverrideEmpty = (ov: SceneOverride) =>
    !ov.time &&
    !ov.camera &&
    ov.sos_bend == null &&
    (!ov.actor_sos_bends || Object.keys(ov.actor_sos_bends).length === 0) &&
    ov.show_schlong == null &&
    ov.show_anim_objects == null &&
    (!ov.hidden_anim_objects || ov.hidden_anim_objects.length === 0) &&
    ov.show_furniture == null &&
    ov.show_magic_badge == null &&
    ov.show_climax_badge == null &&
    ov.show_pack_badge == null &&
    ov.intent_badge == null &&
    ov.activity_badge == null &&
    ov.secondary_activity_badge == null;

  const handleSaveOverride = async () => {
    if (!activeScene) return;
    const ov = buildCurrentOverride();
    const ovKey = overrideKeyForScene(activeScene);
    try {
      await api.saveSceneOverride(ovKey, ov, activeScene.index);
      setOverrides((prev) => {
        const next = { ...prev.scenes };
        delete next[activeScene.key];
        if (isOverrideEmpty(ov)) {
          delete next[ovKey];
        } else {
          next[ovKey] = ov;
        }
        return { scenes: next };
      });
      setStatusMsg(`Saved override for '${activeScene.stem}'.`);
    } catch (e) {
      setStatusMsg(`Failed to save override: ${e}`);
    }
  };

  const handleResetOverride = async () => {
    if (!activeScene || !config) return;
    const empty: SceneOverride = {
      time: null,
      camera: null,
      sos_bend: null,
      actor_sos_bends: {},
      show_schlong: null,
      show_anim_objects: null,
      hidden_anim_objects: [],
      show_furniture: null,
      show_magic_badge: null,
      show_climax_badge: null,
      show_pack_badge: null,
      intent_badge: null,
      activity_badge: null,
      secondary_activity_badge: null,
    };
    const ovKey = overrideKeyForScene(activeScene);
    try {
      await api.saveSceneOverride(ovKey, empty, activeScene.index);
      setOverrides((prev) => {
        const next = { ...prev.scenes };
        delete next[activeScene.key];
        delete next[ovKey];
        return { scenes: next };
      });
      setTimeNorm(config.default_time);
      setCamera(null);
      setActorSosBends({});
      setShowSchlong(null);
      setShowAnimObjects(null);
      setHiddenAnimObjects([]);
      setShowFurniture(null);
      setShowMagicBadge(null);
      setShowClimaxBadge(null);
      setShowPackBadge(null);
      setIntentBadge(null);
      setActivityBadge(null);
      setSecondaryActivityBadge(null);
      setIsDirty(true);
      setStatusMsg(`Reset override for '${activeScene.stem}'.`);
    } catch (e) {
      setStatusMsg(`Failed to reset override: ${e}`);
    }
  };

  const handleCopySettings = useCallback(() => {
    if (!activeScene || !config) return;
    const defaultMagic = config.include_magic_badge && activeScene.has_magic_tag;
    const defaultIntent = config.include_intent_badge
      ? activeScene.detected_intent
      : null;
    const effIntent: IntentBadge | null =
      intentBadge === "off"
        ? null
        : intentBadge !== null
          ? intentBadge
          : defaultIntent;
    const defaultActivity = config.include_activity_badge
      ? activeScene.detected_activity
      : null;
    const effActivity: ActivityBadge | null =
      activityBadge === "off"
        ? null
        : activityBadge !== null
          ? activityBadge
          : defaultActivity;
    const defaultSecondaryActivity = config.include_activity_badge
      ? activeScene.detected_secondary_activity
      : null;
    const effSecondaryActivity: ActivityBadge | null =
      secondaryActivityBadge === "off"
        ? null
        : secondaryActivityBadge !== null
          ? secondaryActivityBadge
          : defaultSecondaryActivity;

    const effectiveMaleSosBends: number[] = [];
    activeScene.actor_sexes.forEach((sex, idx) => {
      if (sex === "male") {
        const def =
          activeScene.actor_default_sos_bends?.[idx] ??
          activeScene.default_sos_bend;
        effectiveMaleSosBends.push(actorSosBends[idx] ?? def);
      }
    });

    const copiedCam: CameraOverride | null = camera
      ? {
          azimuth_deg: camera.azimuth_deg,
          elevation_deg: camera.elevation_deg,
          zoom: camera.zoom,
          pan_x: camera.pan_x ?? 0,
          pan_y: camera.pan_y ?? 0,
          auto_frame: Boolean(camera.auto_frame),
        }
      : null;

    const defaultSchlong =
      config.include_schlong &&
      (!config.schlong_only_on_interaction ||
        activeScene.has_schlong_interaction ||
        Object.keys(actorSosBends).length > 0);
    setCopiedSettings({
      sourceStem: activeScene.stem,
      timeNorm,
      camera: copiedCam,
      effectiveMaleSosBends,
      effectiveSchlong: showSchlong ?? defaultSchlong,
      effectiveProps: showAnimObjects ?? config.include_anim_objects,
      hiddenAnimObjects: [...hiddenAnimObjects],
      effectiveFurniture: showFurniture ?? config.include_furniture,
      effectiveMagic: showMagicBadge ?? defaultMagic,
      climaxOverride: showClimaxBadge,
      packBadgeOverride: showPackBadge,
      effectiveIntent: effIntent,
      effectiveActivity: effActivity,
      effectiveSecondaryActivity: effSecondaryActivity,
    });
    const camSummary = !copiedCam
      ? "Auto Camera"
      : copiedCam.auto_frame
        ? `Orbit Az ${copiedCam.azimuth_deg.toFixed(0)}°, El ${copiedCam.elevation_deg.toFixed(0)}°, Auto Zoom`
        : `Az ${copiedCam.azimuth_deg.toFixed(0)}°, El ${copiedCam.elevation_deg.toFixed(0)}°, ${copiedCam.zoom.toFixed(2)}×`;
    setStatusMsg(
      `Copied settings from '${activeScene.stem}' (${camSummary}, ${(timeNorm * 100).toFixed(0)}%).`,
    );
  }, [
    activeScene,
    config,
    camera,
    timeNorm,
    actorSosBends,
    showSchlong,
    showAnimObjects,
    hiddenAnimObjects,
    showFurniture,
    showMagicBadge,
    showClimaxBadge,
    showPackBadge,
    intentBadge,
    activityBadge,
    secondaryActivityBadge,
  ]);

  const handlePasteSettings = useCallback(() => {
    if (!activeScene || !config || !copiedSettings) return;
    setTimeNorm(copiedSettings.timeNorm);
    setCamera(copiedSettings.camera ? { ...copiedSettings.camera } : null);
    let nextBends: Record<number, number> = {};
    if (copiedSettings.effectiveMaleSosBends.length > 0 && activeScene.has_male) {
      let maleRank = 0;
      activeScene.actor_sexes.forEach((sex, idx) => {
        if (sex === "male") {
          const copiedBend = copiedSettings.effectiveMaleSosBends[maleRank];
          maleRank += 1;
          if (copiedBend !== undefined) {
            const def =
              activeScene.actor_default_sos_bends?.[idx] ??
              activeScene.default_sos_bend;
            if (copiedBend !== def) {
              nextBends[idx] = copiedBend;
            }
          }
        }
      });
      setActorSosBends(nextBends);
    }
    if (activeScene.has_male) {
      const targetDefaultSchlong =
        config.include_schlong &&
        (!config.schlong_only_on_interaction ||
          activeScene.has_schlong_interaction ||
          Object.keys(nextBends).length > 0);
      setShowSchlong(
        copiedSettings.effectiveSchlong === targetDefaultSchlong
          ? null
          : copiedSettings.effectiveSchlong,
      );
    }
    setShowAnimObjects(
      copiedSettings.effectiveProps === config.include_anim_objects
        ? null
        : copiedSettings.effectiveProps,
    );
    const copiedHiddenSet = new Set(
      copiedSettings.hiddenAnimObjects.map((s) => s.toLowerCase()),
    );
    setHiddenAnimObjects(
      activeScene.anim_object_names.filter((edid) =>
        copiedHiddenSet.has(edid.toLowerCase()),
      ),
    );
    setShowFurniture(
      copiedSettings.effectiveFurniture === config.include_furniture
        ? null
        : copiedSettings.effectiveFurniture,
    );
    const targetDefaultMagic =
      config.include_magic_badge && activeScene.has_magic_tag;
    setShowMagicBadge(
      copiedSettings.effectiveMagic === targetDefaultMagic
        ? null
        : copiedSettings.effectiveMagic,
    );
    // Preserve target scene's auto HKX OStimClimax unless source explicitly overrode Climax
    if (copiedSettings.climaxOverride !== null) {
      const targetDefaultClimax =
        config.include_climax_badge && activeScene.has_climax_annotation;
      setShowClimaxBadge(
        copiedSettings.climaxOverride === targetDefaultClimax
          ? null
          : copiedSettings.climaxOverride,
      );
    }
    if (copiedSettings.packBadgeOverride !== null) {
      setShowPackBadge(
        copiedSettings.packBadgeOverride === config.include_pack_badge
          ? null
          : copiedSettings.packBadgeOverride,
      );
    }
    const targetDefaultIntent = config.include_intent_badge
      ? activeScene.detected_intent
      : null;
    if (copiedSettings.effectiveIntent === targetDefaultIntent) {
      setIntentBadge(null);
    } else if (copiedSettings.effectiveIntent === null) {
      setIntentBadge("off");
    } else {
      setIntentBadge(copiedSettings.effectiveIntent);
    }
    const targetDefaultActivity = config.include_activity_badge
      ? activeScene.detected_activity
      : null;
    if (copiedSettings.effectiveActivity === targetDefaultActivity) {
      setActivityBadge(null);
    } else if (copiedSettings.effectiveActivity === null) {
      setActivityBadge("off");
    } else {
      setActivityBadge(copiedSettings.effectiveActivity);
    }
    const targetDefaultSecondary = config.include_activity_badge
      ? activeScene.detected_secondary_activity
      : null;
    if (copiedSettings.effectiveSecondaryActivity === targetDefaultSecondary) {
      setSecondaryActivityBadge(null);
    } else if (copiedSettings.effectiveSecondaryActivity === null) {
      setSecondaryActivityBadge("off");
    } else {
      setSecondaryActivityBadge(copiedSettings.effectiveSecondaryActivity);
    }
    setIsDirty(true);
    setLastForgeMs(null);
    setStatusMsg(
      `Pasted settings from '${copiedSettings.sourceStem}' onto '${activeScene.stem}'.`,
    );
  }, [activeScene, config, copiedSettings]);

  const handleForgeSingle = useCallback(async () => {
    if (!activeScene || !config || forging) return;
    setForging(true);
    setLastForgeMs(null);
    try {
      const res = await api.forgeSingleScene(
        activeScene.index,
        timeNorm,
        camera,
        actorSosBends,
        showSchlong,
        showAnimObjects,
        hiddenAnimObjects,
        showFurniture,
        showMagicBadge,
        showClimaxBadge,
        showPackBadge,
        intentBadge,
        activityBadge,
        secondaryActivityBadge,
      );
      setLastForgeMs(res.elapsed_ms);
      setIsDirty(false);

      // Update local override store & forged status immediately
      const ov = buildCurrentOverride();
      const ovKey = overrideKeyForScene(activeScene);
      setOverrides((prev) => {
        const next = { ...prev.scenes };
        delete next[activeScene.key];
        if (isOverrideEmpty(ov)) {
          delete next[ovKey];
        } else {
          next[ovKey] = ov;
        }
        return { scenes: next };
      });
      setLibrary((prev) => ({
        ...prev,
        scenes: prev.scenes.map((s) =>
          s.index === activeScene.index
            ? {
                ...s,
                forged_themes: res.forged_themes,
                forged_custom_styles:
                  res.forged_custom_styles ?? s.forged_custom_styles,
              }
            : s,
        ),
      }));
      setSceneInfo((prev) =>
        prev
          ? {
              ...prev,
              forged_themes: res.forged_themes,
              forged_custom_styles:
                res.forged_custom_styles ?? prev.forged_custom_styles,
            }
          : prev,
      );
      setForgedRevision((r) => r + 1);
      const totalStyleCount =
        config.selected_themes.length +
        (config.selected_custom_styles ?? []).length;
      setStatusMsg(
        `Forged '${activeScene.stem}' × ${totalStyleCount} style(s) in ${res.elapsed_ms}ms.`,
      );
    } catch (e) {
      setStatusMsg(`Forge error: ${e}`);
    } finally {
      setForging(false);
    }
  }, [
    activeScene,
    config,
    forging,
    timeNorm,
    camera,
    actorSosBends,
    showSchlong,
    showAnimObjects,
    hiddenAnimObjects,
    showFurniture,
    showMagicBadge,
    showClimaxBadge,
    showPackBadge,
    intentBadge,
    activityBadge,
    secondaryActivityBadge,
  ]);

  const startBatch = async (
    label: string,
    sceneIndices: number[],
    missingOnly: boolean,
  ) => {
    try {
      const total = await api.startBatchForge(label, sceneIndices, missingOnly);
      if (total === 0) {
        setStatusMsg(`Nothing to forge for '${label}' (all icons already exist).`);
        return;
      }
      setBatch({
        running: true,
        label,
        job_kind: "studio3d",
        done: 0,
        total,
        errors: 0,
        finished_msg: null,
      });
    } catch (e) {
      setStatusMsg(`Batch error: ${e}`);
    }
  };

  // Compute current folder / pack / grid scopes
  const activeFolderIndices = useMemo(() => {
    if (selectedFolder) {
      const pack = library.packs[selectedFolder.packIdx];
      if (pack) {
        const node = findFolderNode(pack.root_folder, selectedFolder.relPath);
        if (node) {
          const all: number[] = [];
          collectFolderIndices(node, all);
          return all.filter((i) => visibleSceneSet.has(i));
        }
      }
    }
    if (activeScene) {
      return visibleScenes
        .filter(
          (s) =>
            s.pack_index === activeScene.pack_index &&
            s.rel_dir === activeScene.rel_dir,
        )
        .map((s) => s.index);
    }
    return visibleScenes.map((s) => s.index);
  }, [selectedFolder, library.packs, visibleSceneSet, activeScene, visibleScenes]);

  const activeFolderLabel = useMemo(() => {
    if (selectedFolder) return selectedFolder.label;
    if (activeScene) {
      return activeScene.rel_dir
        ? `${activeScene.pack_name} / ${activeScene.rel_dir}`
        : activeScene.pack_name;
    }
    return "All Filtered Scenes";
  }, [selectedFolder, activeScene]);

  const activePackIndices = useMemo(() => {
    const pIdx = selectedFolder?.packIdx ?? activeScene?.pack_index ?? 0;
    return visibleScenes
      .filter((s) => s.pack_index === pIdx)
      .map((s) => s.index);
  }, [selectedFolder, activeScene, visibleScenes]);

  const activePackName =
    library.packs[selectedFolder?.packIdx ?? activeScene?.pack_index ?? 0]
      ?.name ?? "Pack";

  const missingVisibleIndices = useMemo(() => {
    const selThemes = config?.selected_themes ?? [];
    const selCustom = config?.selected_custom_styles ?? [];
    return visibleScenes
      .filter(
        (s) =>
          s.has_all_hkx &&
          (selThemes.some((t) => !s.forged_themes.includes(t)) ||
            selCustom.some((cid) => !(s.forged_custom_styles ?? []).includes(cid))),
      )
      .map((s) => s.index);
  }, [visibleScenes, config?.selected_themes, config?.selected_custom_styles]);

  const forgeableVisibleIndices = useMemo(
    () => visibleScenes.filter((s) => s.has_all_hkx).map((s) => s.index),
    [visibleScenes],
  );

  const gridScenes = useMemo(
    () =>
      activeFolderIndices
        .map((i) => library.scenes[i])
        .filter((s): s is SceneDto => Boolean(s)),
    [activeFolderIndices, library.scenes],
  );

  // Prev / Next scene navigation within visible scenes
  const posInVisible = useMemo(
    () =>
      selectedSceneIdx === null
        ? -1
        : visibleScenes.findIndex((s) => s.index === selectedSceneIdx),
    [visibleScenes, selectedSceneIdx],
  );

  const goPrevScene = useCallback(() => {
    if (posInVisible > 0) {
      selectSceneByIndex(visibleScenes[posInVisible - 1].index);
    }
  }, [posInVisible, visibleScenes, selectSceneByIndex]);

  const goNextScene = useCallback(() => {
    if (posInVisible >= 0 && posInVisible < visibleScenes.length - 1) {
      selectSceneByIndex(visibleScenes[posInVisible + 1].index);
    }
  }, [posInVisible, visibleScenes, selectSceneByIndex]);

  // Global Studio Keyboard Shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (modal) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;

      if (e.code === "Space" && viewMode === "studio") {
        e.preventDefault();
        setIsPlaying((p) => !p);
      } else if (e.key === "[" && viewMode === "studio") {
        setTimeNorm((t) => (t + 0.95) % 1.0);
        setIsDirty(true);
      } else if (e.key === "]" && viewMode === "studio") {
        setTimeNorm((t) => (t + 0.05) % 1.0);
        setIsDirty(true);
      } else if (e.key === "ArrowUp" && viewMode === "studio") {
        e.preventDefault();
        goPrevScene();
      } else if (e.key === "ArrowDown" && viewMode === "studio") {
        e.preventDefault();
        goNextScene();
      } else if (
        (e.key === "f" || e.key === "F") &&
        !e.ctrlKey &&
        !e.metaKey &&
        viewMode === "studio"
      ) {
        e.preventDefault();
        handleForgeSingle();
      } else if (
        (e.key === "c" || e.key === "C") &&
        (e.ctrlKey || e.metaKey) &&
        !e.altKey &&
        viewMode === "studio"
      ) {
        const sel = window.getSelection()?.toString();
        if (!sel) {
          e.preventDefault();
          handleCopySettings();
        }
      } else if (
        (e.key === "v" || e.key === "V") &&
        (e.ctrlKey || e.metaKey) &&
        !e.altKey &&
        viewMode === "studio" &&
        copiedSettings
      ) {
        e.preventDefault();
        handlePasteSettings();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    modal,
    viewMode,
    goPrevScene,
    goNextScene,
    handleForgeSingle,
    handleCopySettings,
    handlePasteSettings,
    copiedSettings,
  ]);

  const handleExportContactSheet = async () => {
    const slug = gridTheme.startsWith("custom:")
      ? gridTheme.slice("custom:".length)
      : (THEME_BY_ID[gridTheme as MeshTheme]?.slug ?? gridTheme);
    const dest = await api.saveFileDialog(
      `contact_sheet_${slug}.png`,
      "png",
    );
    if (!dest) return;
    try {
      const count = await api.exportContactSheet(
        activeFolderIndices,
        gridTheme,
        dest,
      );
      setStatusMsg(`Exported PNG contact sheet (${count} icons) to ${dest}.`);
    } catch (e) {
      setStatusMsg(`Export error: ${e}`);
    }
  };

  // Modal target scopes
  if (loading) {
    return (
      <div className="h-screen w-screen bg-[#0b0d12] flex flex-col items-center justify-center gap-3 text-slate-300">
        <Loader2 className="w-7 h-7 animate-spin text-amber-400" />
        <div className="text-sm font-medium">
          Loading OIconForge 3D Mesh Engine...
        </div>
      </div>
    );
  }

  if (!config) {
    const isBrowser =
      typeof window !== "undefined" && !("__TAURI_INTERNALS__" in window);
    return (
      <div className="h-screen w-screen bg-[#0b0d12] flex flex-col items-center justify-center p-6 text-center text-slate-300">
        <div className="max-w-md rounded-2xl bg-[#131722] border border-white/[0.1] p-6 space-y-3 shadow-2xl">
          <AlertCircle className="w-8 h-8 text-amber-400 mx-auto" />
          <h1 className="text-base font-semibold text-white">
            {isBrowser
              ? "OIconForge Requires the Desktop App"
              : "Failed to Initialize OIconForge"}
          </h1>
          <p className="text-xs text-slate-400 leading-relaxed">
            {isBrowser
              ? "The React UI talks directly to the native Rust 3D HKX/NIF engine over Tauri IPC, so it cannot run inside a regular web browser tab."
              : statusMsg}
          </p>
          <div className="rounded-lg bg-[#0a0c12] border border-white/[0.07] p-3 text-left font-mono text-[11px] text-amber-300 space-y-1">
            <div># Dev mode (opens Tauri desktop window):</div>
            <div className="text-slate-200">npm run tauri dev</div>
            <div className="pt-1.5"># Or launch the compiled release app:</div>
            <div className="text-slate-200">
              src-tauri\target\release\oiconforge.exe
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="h-screen w-screen bg-[#0b0d12] text-slate-100 flex flex-col overflow-hidden">
      {/* Top Studio Bar */}
      <TopBar
        config={config}
        engineOk={engineOk}
        scanning={scanning}
        onScanFolder={handleScanFolder}
        onRescan={handleRescan}
        onToggleTheme={handleToggleTheme}
        onToggleCustomStyle={handleToggleCustomStyle}
        onToggleAllThemes={handleToggleAllThemes}
        onOpenCustomStyles={(editId) => {
          setEditingCustomStyleId(editId ?? null);
          setModal("customStyles");
        }}
        onOpenOverridesModal={() => setModal("overrides")}
        onOpenSettings={() => setModal("settings")}
      />

      {/* Main 3D Pose Icon Studio Workspace */}
      <div className="flex-1 flex min-h-0 overflow-hidden">
        <SidebarTree
          library={library}
          overrides={overrides}
          selectedThemes={config.selected_themes}
          selectedCustomStyles={config.selected_custom_styles ?? []}
          selectedSceneIdx={selectedSceneIdx}
          selectedFolder={selectedFolder}
          viewMode={viewMode}
          firstScenesOnly={firstScenesOnly}
          statusFilter={statusFilter}
          searchQuery={searchQuery}
          visibleSceneSet={visibleSceneSet}
          visibleCount={visibleScenes.length}
          forgeableVisibleCount={forgeableVisibleIndices.length}
          missingVisibleCount={missingVisibleIndices.length}
          engineOk={engineOk}
          scanning={scanning}
          onViewModeChange={setViewMode}
          onFirstScenesOnlyChange={handleFirstScenesOnlyChange}
          onMo2FilterChange={handleMo2FilterChange}
          onMo2ProfileChange={handleMo2ProfileChange}
          onStatusFilterChange={setStatusFilter}
          onSearchChange={setSearchQuery}
          onSelectScene={(idx) => {
            selectSceneByIndex(idx);
            setViewMode("studio");
          }}
          onSelectFolder={(scope, openGrid) => {
            setSelectedFolder(scope);
            if (openGrid) setViewMode("grid");
          }}
          onForgeFolder={(label, indices) => startBatch(label, indices, false)}
          onForgeAllLibrary={() =>
            startBatch("Entire Library", forgeableVisibleIndices, false)
          }
          onForgeAllMissing={() =>
            startBatch("All Missing Scenes", missingVisibleIndices, true)
          }
        />

        {viewMode === "studio" ? (
          <>
            <SceneViewport
              scene={activeScene}
              sceneInfo={sceneInfo}
              engineOk={engineOk}
              engineError={engineError}
              defaultTime={config.default_time}
              timeNorm={timeNorm}
              camera={camera}
              actorSosBends={actorSosBends}
              showSchlong={showSchlong}
              includeSchlongGlobal={config.include_schlong}
              schlongOnlyOnInteractionGlobal={config.schlong_only_on_interaction}
              schlongScaleGlobal={config.schlong_scale}
              skyrimDataDirGlobal={config.skyrim_data_dir}
              modalOpen={modal !== null}
              showAnimObjects={showAnimObjects}
              hiddenAnimObjects={hiddenAnimObjects}
              includeAnimObjectsGlobal={config.include_anim_objects}
              showFurniture={showFurniture}
              includeFurnitureGlobal={config.include_furniture}
              showMagicBadge={showMagicBadge}
              includeMagicBadgeGlobal={config.include_magic_badge}
              showClimaxBadge={showClimaxBadge}
              includeClimaxBadgeGlobal={config.include_climax_badge}
              showPackBadge={showPackBadge}
              includePackBadgeGlobal={config.include_pack_badge}
              intentBadge={intentBadge}
              includeIntentBadgeGlobal={config.include_intent_badge}
              activityBadge={activityBadge}
              secondaryActivityBadge={secondaryActivityBadge}
              includeActivityBadgeGlobal={config.include_activity_badge}
              autoBodyFocusGlobal={config.auto_body_focus}
              hasOverride={
                activeScene ? Boolean(getSceneOverride(overrides, activeScene)) : false
              }
              isPlaying={isPlaying}
              forging={forging}
              lastForgeMs={lastForgeMs}
              selectedThemeCount={
                config.selected_themes.length +
                (config.selected_custom_styles ?? []).length
              }
              canPrev={posInVisible > 0}
              canNext={
                posInVisible >= 0 && posInVisible < visibleScenes.length - 1
              }
              folderSceneCount={activeFolderIndices.length}
              folderLabel={activeFolderLabel}
              packSceneCount={activePackIndices.length}
              librarySceneCount={forgeableVisibleIndices.length}
              missingVisibleCount={missingVisibleIndices.length}
              onTimeChange={(t) => {
                setTimeNorm(t);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onCameraChange={(c) => {
                setCamera(c);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onActorSosBendChange={(actorIdx, b) => {
                setActorSosBends((prev) => {
                  const next = { ...prev };
                  if (b === null) {
                    delete next[actorIdx];
                  } else {
                    next[actorIdx] = b;
                  }
                  return next;
                });
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onShowSchlongChange={(v) => {
                setShowSchlong(v);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onShowAnimObjectsChange={(v) => {
                setShowAnimObjects(v);
                if (v !== false) {
                  setHiddenAnimObjects([]);
                }
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onToggleAnimObject={(edid) => {
                if (!activeScene) return;
                const effProps = showAnimObjects ?? config.include_anim_objects;
                const lower = edid.toLowerCase();
                if (!effProps) {
                  // Master props were off — turn master on and hide every other prop except this one
                  setShowAnimObjects(config.include_anim_objects ? null : true);
                  setHiddenAnimObjects(
                    activeScene.anim_object_names.filter(
                      (n) => n.toLowerCase() !== lower,
                    ),
                  );
                } else {
                  setHiddenAnimObjects((prev) =>
                    prev.some((h) => h.toLowerCase() === lower)
                      ? prev.filter((h) => h.toLowerCase() !== lower)
                      : [...prev, edid],
                  );
                }
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onShowFurnitureChange={(v) => {
                setShowFurniture(v);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onShowMagicBadgeChange={(v) => {
                setShowMagicBadge(v);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onShowClimaxBadgeChange={(v) => {
                setShowClimaxBadge(v);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onShowPackBadgeChange={(v) => {
                setShowPackBadge(v);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onIntentBadgeChange={(v) => {
                setIntentBadge(v);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onActivityBadgeChange={(v) => {
                setActivityBadge(v);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onSecondaryActivityBadgeChange={(v) => {
                setSecondaryActivityBadge(v);
                setIsDirty(true);
                setLastForgeMs(null);
              }}
              onTogglePlay={() => setIsPlaying((p) => !p)}
              copiedSourceLabel={copiedSettings?.sourceStem ?? null}
              onCopySettings={handleCopySettings}
              onPasteSettings={handlePasteSettings}
              onEffectiveCameraChange={(c) => {
                effectiveCamRef.current = c;
              }}
              onSaveOverride={handleSaveOverride}
              onResetOverride={handleResetOverride}
              onForgeScene={handleForgeSingle}
              onPrevScene={goPrevScene}
              onNextScene={goNextScene}
              onForgeFolder={() =>
                startBatch(activeFolderLabel, activeFolderIndices, false)
              }
              onForgePack={() =>
                startBatch(activePackName, activePackIndices, false)
              }
              onForgeAllLibrary={() =>
                startBatch("Entire Library", forgeableVisibleIndices, false)
              }
              onForgeAllMissing={() =>
                startBatch("All Missing Scenes", missingVisibleIndices, true)
              }
              onOpenFolderGrid={() => setViewMode("grid")}
              onOpenSettings={() => setModal("settings")}
            />

            <PreviewPanel
              scene={activeScene}
              sceneInfo={sceneInfo}
              selectedThemes={config.selected_themes}
              customStyles={config.custom_styles ?? []}
              selectedCustomStyles={config.selected_custom_styles ?? []}
              timeNorm={timeNorm}
              camera={camera}
              actorSosBends={actorSosBends}
              showSchlong={showSchlong}
              includeSchlongGlobal={config.include_schlong}
              schlongOnlyOnInteractionGlobal={config.schlong_only_on_interaction}
              schlongScaleGlobal={config.schlong_scale}
              skyrimDataDirGlobal={config.skyrim_data_dir}
              showAnimObjects={showAnimObjects}
              hiddenAnimObjects={hiddenAnimObjects}
              includeAnimObjectsGlobal={config.include_anim_objects}
              showFurniture={showFurniture}
              includeFurnitureGlobal={config.include_furniture}
              showMagicBadge={showMagicBadge}
              includeMagicBadgeGlobal={config.include_magic_badge}
              showClimaxBadge={showClimaxBadge}
              includeClimaxBadgeGlobal={config.include_climax_badge}
              showPackBadge={showPackBadge}
              includePackBadgeGlobal={config.include_pack_badge}
              intentBadge={intentBadge}
              includeIntentBadgeGlobal={config.include_intent_badge}
              activityBadge={activityBadge}
              secondaryActivityBadge={secondaryActivityBadge}
              includeActivityBadgeGlobal={config.include_activity_badge}
              autoBodyFocusGlobal={config.auto_body_focus}
              isDirty={isDirty}
              isPlaying={isPlaying}
              forgedRevision={forgedRevision}
              engineOk={engineOk}
            />
          </>
        ) : (
          <ContactSheet
            scopeLabel={activeFolderLabel}
            scenes={gridScenes}
            overrides={overrides}
            theme={gridTheme}
            selectedThemes={config.selected_themes}
            customStyles={config.custom_styles ?? []}
            selectedCustomStyles={config.selected_custom_styles ?? []}
            forgedRevision={forgedRevision}
            engineOk={engineOk}
            onThemeChange={setGridTheme}
            onOpenScene={(idx) => {
              selectSceneByIndex(idx);
              setViewMode("studio");
            }}
            onForgeAll={() =>
              startBatch(activeFolderLabel, activeFolderIndices, false)
            }
            onForgeMissing={() =>
              startBatch(activeFolderLabel, activeFolderIndices, true)
            }
            onExportPng={handleExportContactSheet}
          />
        )}
      </div>

      {/* Bottom Studio Status & Batch Progress Bar */}
      <footer className="h-[30px] shrink-0 bg-[#0d1017] border-t border-white/[0.07] px-3.5 flex items-center justify-between gap-4 text-[11px] select-none">
        <div className="flex items-center gap-3 min-w-0">
          <button
            onClick={() => setModal("settings")}
            className={`flex items-center gap-1.5 shrink-0 cursor-pointer hover:underline ${
              engineOk ? "text-emerald-400" : "text-red-400"
            }`}
          >
            {engineOk ? (
              <CheckCircle2 className="w-3.5 h-3.5" />
            ) : (
              <AlertCircle className="w-3.5 h-3.5" />
            )}
            <span className="font-medium">
              {engineOk ? "3D Mesh Engine Ready" : "Meshes Not Loaded"}
            </span>
          </button>

          <span className="text-slate-600">|</span>

          <span className="text-slate-400 truncate">{statusMsg}</span>
        </div>

        {/* Right: Active Batch Progress OR Output Mode Badge */}
        <div className="flex items-center gap-3 shrink-0">
          {batch.running ? (
            <div className="flex items-center gap-2.5">
              <Loader2 className="w-3.5 h-3.5 animate-spin text-amber-400" />
              <span className="text-amber-200 font-medium">
                Forging {batch.label}:
              </span>
              <div className="w-32 h-2 rounded-full bg-white/[0.08] overflow-hidden">
                <div
                  className="h-full bg-gradient-to-r from-amber-400 to-yellow-300 transition-all duration-150"
                  style={{
                    width: `${
                      batch.total > 0
                        ? Math.round((batch.done / batch.total) * 100)
                        : 0
                    }%`,
                  }}
                />
              </div>
              <span className="font-mono text-slate-300 tabular-nums">
                {batch.done}/{batch.total}
              </span>
              <button
                onClick={() => api.cancelBatchForge()}
                className="text-red-300 hover:text-red-200 flex items-center gap-1 cursor-pointer"
              >
                <XCircle className="w-3.5 h-3.5" />
                <span>Cancel</span>
              </button>
            </div>
          ) : (
            <div className="flex items-center gap-2 text-slate-400 font-mono text-[10.5px]">
              <span className="px-1.5 py-0.5 rounded bg-white/[0.05] text-slate-300">
                SKSE/Plugins/OIconForge/overrides/&lt;Pack&gt;.json
              </span>
              <span className="hidden md:inline text-slate-500">
                Space: Play · F: Forge · Ctrl+C/V: Copy/Paste · ↑↓: Scene
              </span>
            </div>
          )}
        </div>
      </footer>

      {/* Modals */}
      {modal === "settings" && (
        <SettingsModal
          config={config}
          engineOk={engineOk}
          onClose={() => setModal(null)}
          onSave={updateConfig}
        />
      )}
      {modal === "customStyles" && (
        <CustomStyleModal
          customStyles={config.custom_styles ?? []}
          selectedCustomStyles={config.selected_custom_styles ?? []}
          initialEditId={editingCustomStyleId}
          previewScene={activeScene}
          timeNorm={timeNorm}
          camera={camera}
          actorSosBends={actorSosBends}
          showSchlong={showSchlong}
          showAnimObjects={showAnimObjects}
          hiddenAnimObjects={hiddenAnimObjects}
          showFurniture={showFurniture}
          showMagicBadge={showMagicBadge}
          showClimaxBadge={showClimaxBadge}
          showPackBadge={showPackBadge}
          intentBadge={intentBadge}
          activityBadge={activityBadge}
          secondaryActivityBadge={secondaryActivityBadge}
          engineOk={engineOk}
          onClose={() => setModal(null)}
          onSaveStyles={handleSaveCustomStyles}
        />
      )}
      {modal === "overrides" && (
        <OverridesExportModal
          config={config}
          library={library}
          overrides={overrides}
          onClose={() => setModal(null)}
          onComplete={(msg) => setStatusMsg(msg)}
        />
      )}
    </div>
  );
}
export default App;
