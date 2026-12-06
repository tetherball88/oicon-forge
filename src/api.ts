import { invoke } from "@tauri-apps/api/core";
import type {
  ActivityBadgeOverride,
  AppConfig,
  BatchProgressDto,
  BootstrapDto,
  CameraOverride,
  ExportOverridesResult,
  IntentBadgeOverride,
  LibraryDto,
  MeshTheme,
  Mo2ModFilter,
  OverrideStore,
  SceneOverride,
  SelectedSceneInfoDto,
} from "./types";

export interface RoughFramePayload {
  width: number;
  height: number;
  camera: CameraOverride;
  rgba: Uint8ClampedArray;
}

export interface ThemeFramePayload {
  width: number;
  height: number;
  fromDisk: boolean;
  rgba: Uint8ClampedArray;
}

export const api = {
  getBootstrap: () => invoke<BootstrapDto>("get_bootstrap"),

  saveConfig: (config: AppConfig, reloadEngine: boolean) =>
    invoke<{
      engine_ok: boolean;
      engine_error: string | null;
      synced_overrides?: OverrideStore;
    }>("save_config", {
      config,
      reloadEngine,
    }),

  scanMods: (opts?: {
    scanRoot?: string;
    mo2Filter?: Mo2ModFilter;
    mo2Profile?: string | null;
  }) =>
    invoke<LibraryDto>("scan_mods", {
      scanRoot: opts?.scanRoot ?? null,
      mo2Filter: opts?.mo2Filter ?? null,
      mo2Profile: opts?.mo2Profile ?? null,
    }),

  refreshForgedStatus: () => invoke<LibraryDto>("refresh_forged_status"),

  pickFolder: (initialDir?: string) =>
    invoke<string | null>("pick_folder", { initialDir: initialDir ?? null }),

  pickFile: (title: string, ext: string) =>
    invoke<string | null>("pick_file", { title, ext }),

  saveFileDialog: (defaultName: string, ext: string) =>
    invoke<string | null>("save_file_dialog", { defaultName, ext }),

  autodetectSkeletonForMods: (modsRoot: string) =>
    invoke<string>("autodetect_skeleton_for_mods", { modsRoot }),

  selectScene: (sceneIdx: number) =>
    invoke<SelectedSceneInfoDto>("select_scene", { sceneIdx }),

  saveSceneOverride: (
    sceneKey: string,
    ov: SceneOverride,
    sceneIdx?: number,
  ) =>
    invoke<void>("save_scene_override", {
      sceneKey,
      ov,
      sceneIdx: sceneIdx ?? null,
    }),

  renderRoughPreview: async (
    sceneIdx: number,
    timeNorm: number,
    camera: CameraOverride | null,
    actorSosBends: Record<number, number>,
    showSchlong: boolean | null,
    showAnimObjects: boolean | null,
    hiddenAnimObjects: string[],
    showFurniture: boolean | null,
    size = 340,
    lockCamera = false,
  ): Promise<RoughFramePayload> => {
    const buf = await invoke<ArrayBuffer>("render_rough_preview", {
      sceneIdx,
      timeNorm,
      camera,
      actorSosBends: Object.keys(actorSosBends).length > 0 ? actorSosBends : null,
      showSchlong,
      showAnimObjects,
      hiddenAnimObjects: hiddenAnimObjects.length > 0 ? hiddenAnimObjects : null,
      showFurniture,
      size,
      lockCamera,
    });
    const view = new DataView(buf);
    const width = view.getUint32(0, true);
    const height = view.getUint32(4, true);
    const azimuth_deg = view.getFloat32(8, true);
    const elevation_deg = view.getFloat32(12, true);
    const zoom = view.getFloat32(16, true);
    const pan_x = view.getFloat32(20, true);
    const pan_y = view.getFloat32(24, true);
    const rgba = new Uint8ClampedArray(buf, 28);
    return {
      width,
      height,
      camera: { azimuth_deg, elevation_deg, zoom, pan_x, pan_y },
      rgba,
    };
  },

  renderThemePreview: async (
    sceneIdx: number,
    theme: MeshTheme,
    timeNorm: number,
    camera: CameraOverride | null,
    actorSosBends: Record<number, number>,
    showSchlong: boolean | null,
    showAnimObjects: boolean | null,
    hiddenAnimObjects: string[],
    showFurniture: boolean | null,
    showMagicBadge: boolean | null,
    showClimaxBadge: boolean | null,
    showPackBadge: boolean | null,
    intentBadge: IntentBadgeOverride | null,
    activityBadge: ActivityBadgeOverride | null,
    secondaryActivityBadge: ActivityBadgeOverride | null,
    preferDisk: boolean,
  ): Promise<ThemeFramePayload> => {
    const buf = await invoke<ArrayBuffer>("render_theme_preview", {
      sceneIdx,
      theme,
      timeNorm,
      camera,
      actorSosBends: Object.keys(actorSosBends).length > 0 ? actorSosBends : null,
      showSchlong,
      showAnimObjects,
      hiddenAnimObjects: hiddenAnimObjects.length > 0 ? hiddenAnimObjects : null,
      showFurniture,
      showMagicBadge,
      showClimaxBadge,
      showPackBadge,
      intentBadge,
      activityBadge,
      secondaryActivityBadge,
      preferDisk,
    });
    const view = new DataView(buf);
    const width = view.getUint32(0, true);
    const height = view.getUint32(4, true);
    const fromDisk = view.getUint32(8, true) !== 0;
    const rgba = new Uint8ClampedArray(buf, 12);
    return { width, height, fromDisk, rgba };
  },

  readForgedDds: async (
    sceneIdx: number,
    theme: MeshTheme,
  ): Promise<ThemeFramePayload | null> => {
    const buf = await invoke<ArrayBuffer>("read_forged_dds", { sceneIdx, theme });
    const view = new DataView(buf);
    const width = view.getUint32(0, true);
    const height = view.getUint32(4, true);
    const exists = view.getUint32(8, true) !== 0;
    if (!exists || width === 0 || height === 0) return null;
    const rgba = new Uint8ClampedArray(buf, 12);
    return { width, height, fromDisk: true, rgba };
  },

  forgeSingleScene: (
    sceneIdx: number,
    timeNorm: number,
    camera: CameraOverride | null,
    actorSosBends: Record<number, number>,
    showSchlong: boolean | null,
    showAnimObjects: boolean | null,
    hiddenAnimObjects: string[],
    showFurniture: boolean | null,
    showMagicBadge: boolean | null,
    showClimaxBadge: boolean | null,
    showPackBadge: boolean | null,
    intentBadge: IntentBadgeOverride | null,
    activityBadge: ActivityBadgeOverride | null,
    secondaryActivityBadge: ActivityBadgeOverride | null,
  ) =>
    invoke<{ elapsed_ms: number; forged_themes: MeshTheme[] }>(
      "forge_single_scene",
      {
        sceneIdx,
        timeNorm,
        camera,
        actorSosBends:
          Object.keys(actorSosBends).length > 0 ? actorSosBends : null,
        showSchlong,
        showAnimObjects,
        hiddenAnimObjects:
          hiddenAnimObjects.length > 0 ? hiddenAnimObjects : null,
        showFurniture,
        showMagicBadge,
        showClimaxBadge,
        showPackBadge,
        intentBadge,
        activityBadge,
        secondaryActivityBadge,
      },
    ),

  startBatchForge: (label: string, sceneIndices: number[], missingOnly: boolean) =>
    invoke<number>("start_batch_forge", { label, sceneIndices, missingOnly }),

  getBatchProgress: () => invoke<BatchProgressDto>("get_batch_progress"),

  cancelBatchForge: () => invoke<void>("cancel_batch_forge"),

  exportOverridesPerPack: (
    packIndices: number[] | null,
    inPlace: boolean,
    pruneCentral: boolean,
  ) =>
    invoke<ExportOverridesResult>("export_overrides_per_pack_cmd", {
      packIndices,
      inPlace,
      pruneCentral,
    }),

  exportContactSheet: (
    sceneIndices: number[],
    theme: MeshTheme,
    destPath: string,
  ) => invoke<number>("export_contact_sheet", { sceneIndices, theme, destPath }),
};
