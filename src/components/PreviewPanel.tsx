import { useEffect, useRef, useState } from "react";
import {
  Check,
  Copy,
  Disc,
  Eye,
  Maximize2,
  Minimize2,
  Sparkles,
} from "lucide-react";
import { api, type ThemeFramePayload } from "../api";
import {
  THEME_BY_ID,
  type ActivityBadgeOverride,
  type CameraOverride,
  type CustomStyleSpec,
  type IntentBadgeOverride,
  type MeshTheme,
  type SceneDto,
  type SelectedSceneInfoDto,
} from "../types";
import { RgbaCanvas } from "./RgbaCanvas";

interface PreviewPanelProps {
  scene: SceneDto | null;
  sceneInfo: SelectedSceneInfoDto | null;
  selectedThemes: MeshTheme[];
  customStyles: CustomStyleSpec[];
  selectedCustomStyles: string[];
  timeNorm: number;
  camera: CameraOverride | null;
  actorSosBends: Record<number, number>;
  showSchlong: boolean | null;
  includeSchlongGlobal: boolean;
  schlongOnlyOnInteractionGlobal: boolean;
  schlongScaleGlobal: number;
  skyrimDataDirGlobal: string | null;
  showAnimObjects: boolean | null;
  hiddenAnimObjects: string[];
  includeAnimObjectsGlobal: boolean;
  showFurniture: boolean | null;
  includeFurnitureGlobal: boolean;
  showMagicBadge: boolean | null;
  includeMagicBadgeGlobal: boolean;
  showClimaxBadge: boolean | null;
  includeClimaxBadgeGlobal: boolean;
  showPackBadge: boolean | null;
  includePackBadgeGlobal: boolean;
  intentBadge: IntentBadgeOverride | null;
  includeIntentBadgeGlobal: boolean;
  activityBadge: ActivityBadgeOverride | null;
  secondaryActivityBadge: ActivityBadgeOverride | null;
  includeActivityBadgeGlobal: boolean;
  autoBodyFocusGlobal: boolean;
  isDirty: boolean;
  isPlaying: boolean;
  forgedRevision: number;
  engineOk: boolean;
}

export function PreviewPanel({
  scene,
  sceneInfo,
  selectedThemes,
  customStyles,
  selectedCustomStyles,
  timeNorm,
  camera,
  actorSosBends,
  showSchlong,
  includeSchlongGlobal,
  schlongOnlyOnInteractionGlobal,
  schlongScaleGlobal,
  skyrimDataDirGlobal,
  showAnimObjects,
  hiddenAnimObjects,
  includeAnimObjectsGlobal,
  showFurniture,
  includeFurnitureGlobal,
  showMagicBadge,
  includeMagicBadgeGlobal,
  showClimaxBadge,
  includeClimaxBadgeGlobal,
  showPackBadge,
  includePackBadgeGlobal,
  intentBadge,
  includeIntentBadgeGlobal,
  activityBadge,
  secondaryActivityBadge,
  includeActivityBadgeGlobal,
  autoBodyFocusGlobal,
  isDirty,
  isPlaying,
  forgedRevision,
  engineOk,
}: PreviewPanelProps) {
  const [oneToOne, setOneToOne] = useState(true);
  const [forceLive, setForceLive] = useState(true);
  const [frames, setFrames] = useState<Partial<Record<string, ThemeFramePayload>>>({});
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const reqIdRef = useRef(0);
  const activeCustomStyles = customStyles.filter((s) =>
    selectedCustomStyles.includes(s.id),
  );
  const customStylesSig = JSON.stringify(activeCustomStyles);
  const bendsKey = Object.entries(actorSosBends)
    .sort(([a], [b]) => Number(a) - Number(b))
    .map(([k, v]) => `${k}:${v}`)
    .join(",");
  const hiddenPropsKey = [...hiddenAnimObjects]
    .map((s) => s.toLowerCase())
    .sort()
    .join(",");

  // Clear stale frames immediately when switching scenes so previous icons never linger
  useEffect(() => {
    setFrames({});
  }, [scene?.index, scene?.key]);

  // Debounce live styled previews slightly during rapid scrubbing/orbiting so rough 3D stays 60 FPS
  useEffect(() => {
    if (!scene || (selectedThemes.length === 0 && activeCustomStyles.length === 0)) {
      setFrames({});
      return;
    }
    if (isPlaying) return; // Don't steal CPU from 60fps rough playback loop

    const myReq = ++reqIdRef.current;
    const preferDisk = !forceLive && !isDirty;
    const delay = preferDisk ? 0 : 75;

    const timer = window.setTimeout(async () => {
      for (const theme of selectedThemes) {
        if (reqIdRef.current !== myReq) return;
        const alreadyForged =
          sceneInfo?.forged_themes.includes(theme) ??
          scene.forged_themes.includes(theme);
        if (!preferDisk && (!engineOk || !scene.has_all_hkx)) {
          setFrames((prev) => {
            if (!(theme in prev)) return prev;
            const next = { ...prev };
            delete next[theme];
            return next;
          });
          continue;
        }
        if (preferDisk && !alreadyForged && (!engineOk || !scene.has_all_hkx)) {
          setFrames((prev) => {
            if (!(theme in prev)) return prev;
            const next = { ...prev };
            delete next[theme];
            return next;
          });
          continue;
        }

        try {
          const payload = await api.renderThemePreview(
            scene.index,
            theme,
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
            preferDisk,
          );
          if (reqIdRef.current !== myReq) return;
          setFrames((prev) => ({ ...prev, [theme]: payload }));
        } catch {
          if (reqIdRef.current !== myReq) return;
          setFrames((prev) => {
            if (!(theme in prev)) return prev;
            const next = { ...prev };
            delete next[theme];
            return next;
          });
        }
      }

      for (const spec of activeCustomStyles) {
        if (reqIdRef.current !== myReq) return;
        const frameKey = `custom:${spec.id}`;
        const alreadyForged =
          sceneInfo?.forged_custom_styles?.includes(spec.id) ??
          scene.forged_custom_styles?.includes(spec.id) ??
          false;
        if (!preferDisk && (!engineOk || !scene.has_all_hkx)) {
          setFrames((prev) => {
            if (!(frameKey in prev)) return prev;
            const next = { ...prev };
            delete next[frameKey];
            return next;
          });
          continue;
        }
        if (preferDisk && !alreadyForged && (!engineOk || !scene.has_all_hkx)) {
          setFrames((prev) => {
            if (!(frameKey in prev)) return prev;
            const next = { ...prev };
            delete next[frameKey];
            return next;
          });
          continue;
        }

        try {
          const payload = await api.renderCustomStylePreview(
            scene.index,
            spec,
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
            preferDisk,
          );
          if (reqIdRef.current !== myReq) return;
          setFrames((prev) => ({ ...prev, [frameKey]: payload }));
        } catch {
          if (reqIdRef.current !== myReq) return;
          setFrames((prev) => {
            if (!(frameKey in prev)) return prev;
            const next = { ...prev };
            delete next[frameKey];
            return next;
          });
        }
      }
    }, delay);

    return () => window.clearTimeout(timer);
  }, [
    scene?.index,
    scene?.key,
    scene?.has_all_hkx,
    scene?.has_schlong_interaction,
    selectedThemes.join(","),
    customStylesSig,
    timeNorm,
    camera?.azimuth_deg,
    camera?.elevation_deg,
    camera?.zoom,
    camera?.pan_x,
    camera?.pan_y,
    camera?.auto_frame,
    bendsKey,
    showSchlong,
    includeSchlongGlobal,
    schlongOnlyOnInteractionGlobal,
    schlongScaleGlobal,
    showAnimObjects,
    hiddenPropsKey,
    includeAnimObjectsGlobal,
    showFurniture,
    includeFurnitureGlobal,
    skyrimDataDirGlobal,
    showMagicBadge,
    includeMagicBadgeGlobal,
    showClimaxBadge,
    includeClimaxBadgeGlobal,
    showPackBadge,
    includePackBadgeGlobal,
    intentBadge,
    includeIntentBadgeGlobal,
    activityBadge,
    secondaryActivityBadge,
    includeActivityBadgeGlobal,
    autoBodyFocusGlobal,
    forceLive,
    isDirty,
    isPlaying,
    forgedRevision,
    engineOk,
  ]);

  const copyRef = (slug: string, text: string) => {
    navigator.clipboard?.writeText(text)?.catch(() => {});
    setCopiedKey(slug);
    window.setTimeout(() => setCopiedKey(null), 1400);
  };

  return (
    <aside className="w-[318px] shrink-0 bg-[#11141c] border-l border-white/[0.07] flex flex-col min-h-0 select-none">
      {/* Header */}
      <div className="px-3.5 py-3 border-b border-white/[0.06] flex items-center justify-between gap-2">
        <div>
          <h2 className="text-[12.5px] font-semibold text-white tracking-tight">
            Generated Icons
          </h2>
          <p className="text-[10.5px] text-slate-400">
            {selectedThemes.length + activeCustomStyles.length} active style
            {selectedThemes.length + activeCustomStyles.length === 1 ? "" : "s"} · 128×128 DXT5
          </p>
        </div>

        <div className="flex items-center gap-1">
          <button
            onClick={() => setForceLive((v) => !v)}
            title={
              forceLive
                ? "Showing live preview with active camera, overrides & corner badges — click to inspect saved .dds on disk"
                : "Showing saved .dds from disk — click to switch back to Live preview"
            }
            className={`h-7 px-2 rounded-md text-[10.5px] font-medium flex items-center gap-1 border transition cursor-pointer ${
              forceLive || isDirty
                ? "bg-sky-400/15 border-sky-400/35 text-sky-200"
                : "bg-emerald-400/12 border-emerald-400/30 text-emerald-200 hover:text-white"
            }`}
          >
            {forceLive || isDirty ? (
              <Eye className="w-3 h-3" />
            ) : (
              <Disc className="w-3 h-3 text-emerald-400" />
            )}
            <span>{forceLive || isDirty ? "Live" : "Disk"}</span>
          </button>

          <button
            onClick={() => setOneToOne((v) => !v)}
            title={oneToOne ? "Zoom to 192px" : "Show exact 1:1 in-game 128px"}
            className="h-7 px-2 rounded-md text-[10.5px] font-mono bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.07] text-slate-300 flex items-center gap-1 transition cursor-pointer"
          >
            {oneToOne ? (
              <Maximize2 className="w-3 h-3" />
            ) : (
              <Minimize2 className="w-3 h-3" />
            )}
            <span>{oneToOne ? "1:1" : "1.5×"}</span>
          </button>
        </div>
      </div>

      {/* Cards */}
      <div className="flex-1 overflow-y-auto p-3 space-y-3">
        {!scene ? (
          <div className="h-full flex flex-col items-center justify-center text-center px-4 text-slate-500">
            <Sparkles className="w-7 h-7 mb-2 text-slate-600" />
            <div className="text-xs font-medium text-slate-400">
              Select a scene
            </div>
            <p className="text-[11px] mt-1">
              Styled 128×128 icons for all selected themes appear here.
            </p>
          </div>
        ) : selectedThemes.length === 0 && activeCustomStyles.length === 0 ? (
          <div className="p-4 rounded-xl bg-amber-400/10 border border-amber-400/25 text-xs text-amber-200 text-center">
            Select at least one style in the top bar to preview or forge icons.
          </div>
        ) : (
          <>
          {selectedThemes.map((themeId) => {
            const meta = THEME_BY_ID[themeId];
            const frame = frames[themeId];
            const iconRef = sceneInfo?.icon_refs[meta.slug] ?? "";
            const isForgedOnDisk =
              sceneInfo?.forged_themes.includes(themeId) ??
              scene.forged_themes.includes(themeId);
            const px = oneToOne ? 128 : 192;

            return (
              <div
                key={themeId}
                className="rounded-xl bg-[#161a24] border border-white/[0.07] overflow-hidden shadow-sm"
              >
                {/* Card Header */}
                <div className="px-3 py-2 flex items-center justify-between border-b border-white/[0.05]">
                  <div className="flex items-center gap-2 min-w-0">
                    <span
                      className="w-3 h-3 rounded-full shrink-0 ring-1 ring-black/40"
                      style={{
                        background: `linear-gradient(135deg, ${meta.swatchA} 50%, ${meta.swatchB} 50%)`,
                      }}
                    />
                    <span className="text-xs font-semibold text-slate-100 truncate">
                      {meta.label}
                    </span>
                  </div>

                  {frame?.fromDisk ? (
                    <span className="text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-emerald-400/15 text-emerald-300 border border-emerald-400/25">
                      Disk .dds
                    </span>
                  ) : isDirty && isForgedOnDisk ? (
                    <span className="text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-amber-400/15 text-amber-200 border border-amber-400/25">
                      Unsaved Live
                    </span>
                  ) : isForgedOnDisk ? (
                    <span
                      title="Live preview using current camera, overrides & badges (a .dds also exists on disk)"
                      className="text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-emerald-400/12 text-emerald-200 border border-emerald-400/25"
                    >
                      Live · Forged
                    </span>
                  ) : (
                    <span className="text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-sky-400/12 text-sky-300 border border-sky-400/25">
                      Live Preview
                    </span>
                  )}
                </div>

                {/* Simulated OStim Icon Tile */}
                <div className="p-3.5 flex items-center justify-center bg-[radial-gradient(circle_at_center,rgba(255,255,255,0.035)_0%,rgba(10,12,17,0.7)_100%)]">
                  <div
                    className="rounded-xl p-1.5 border border-white/[0.09] shadow-[0_8px_24px_rgba(0,0,0,0.55)] transition-all"
                    style={{ backgroundColor: meta.bg }}
                  >
                    {frame ? (
                      <RgbaCanvas
                        width={frame.width}
                        height={frame.height}
                        rgba={frame.rgba}
                        className="block rounded-lg"
                        style={{
                          width: `${px}px`,
                          height: `${px}px`,
                          imageRendering: oneToOne ? "pixelated" : "auto",
                        }}
                      />
                    ) : (
                      <div
                        style={{ width: `${px}px`, height: `${px}px` }}
                        className="rounded-lg bg-white/[0.03] animate-pulse flex items-center justify-center text-[10px] text-slate-500"
                      >
                        {engineOk ? "Rendering..." : "No meshes"}
                      </div>
                    )}
                  </div>
                </div>

                {/* OStim JSON Icon Ref Path */}
                {iconRef && (
                  <div className="px-2.5 py-1.5 bg-[#0e1118] border-t border-white/[0.05] flex items-center gap-1.5">
                    <code
                      title={sceneInfo?.dds_paths[meta.slug] ?? iconRef}
                      className="text-[10px] font-mono text-slate-400 truncate flex-1"
                    >
                      {iconRef}
                    </code>
                    <button
                      onClick={() => copyRef(meta.slug, iconRef)}
                      title="Copy OStim JSON icon path"
                      className="p-1 rounded hover:bg-white/[0.08] text-slate-400 hover:text-white transition cursor-pointer shrink-0"
                    >
                      {copiedKey === meta.slug ? (
                        <Check className="w-3 h-3 text-emerald-400" />
                      ) : (
                        <Copy className="w-3 h-3" />
                      )}
                    </button>
                  </div>
                )}
              </div>
            );
          })}
          {activeCustomStyles.map((spec) => {
            const frameKey = `custom:${spec.id}`;
            const frame = frames[frameKey];
            const iconRef = sceneInfo?.icon_refs[spec.id] ?? "";
            const isForgedOnDisk =
              sceneInfo?.forged_custom_styles?.includes(spec.id) ??
              scene.forged_custom_styles?.includes(spec.id) ??
              false;
            const px = oneToOne ? 128 : 192;

            return (
              <div
                key={frameKey}
                className="rounded-xl bg-[#161a24] border border-amber-400/20 overflow-hidden shadow-sm"
              >
                <div className="px-3 py-2 flex items-center justify-between border-b border-white/[0.05]">
                  <div className="flex items-center gap-2 min-w-0">
                    <span
                      className="w-3 h-3 rounded-full shrink-0 ring-1 ring-black/40"
                      style={{
                        background: `linear-gradient(135deg, ${spec.male_primary} 50%, ${spec.female_primary} 50%)`,
                      }}
                    />
                    <span className="text-xs font-semibold text-slate-100 truncate">
                      {spec.name}
                    </span>
                    <span className="text-[9.5px] font-mono px-1.5 py-0.5 rounded bg-amber-400/10 text-amber-300 border border-amber-400/20 shrink-0">
                      Custom
                    </span>
                  </div>

                  {frame?.fromDisk ? (
                    <span className="text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-emerald-400/15 text-emerald-300 border border-emerald-400/25">
                      Disk .dds
                    </span>
                  ) : isDirty && isForgedOnDisk ? (
                    <span className="text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-amber-400/15 text-amber-200 border border-amber-400/25">
                      Unsaved Live
                    </span>
                  ) : isForgedOnDisk ? (
                    <span className="text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-emerald-400/12 text-emerald-200 border border-emerald-400/25">
                      Live · Forged
                    </span>
                  ) : (
                    <span className="text-[10px] font-medium px-1.5 py-0.5 rounded-full bg-sky-400/12 text-sky-300 border border-sky-400/25">
                      Live Preview
                    </span>
                  )}
                </div>

                <div className="p-3.5 flex items-center justify-center bg-[radial-gradient(circle_at_center,rgba(255,255,255,0.035)_0%,rgba(10,12,17,0.7)_100%)]">
                  <div
                    className="rounded-xl p-1.5 border border-white/[0.09] shadow-[0_8px_24px_rgba(0,0,0,0.55)] transition-all"
                    style={{ backgroundColor: spec.bg_top }}
                  >
                    {frame ? (
                      <RgbaCanvas
                        width={frame.width}
                        height={frame.height}
                        rgba={frame.rgba}
                        className="block rounded-lg"
                        style={{
                          width: `${px}px`,
                          height: `${px}px`,
                          imageRendering: oneToOne ? "pixelated" : "auto",
                        }}
                      />
                    ) : (
                      <div
                        style={{ width: `${px}px`, height: `${px}px` }}
                        className="rounded-lg bg-white/[0.03] animate-pulse flex items-center justify-center text-[10px] text-slate-500"
                      >
                        {engineOk ? "Rendering..." : "No meshes"}
                      </div>
                    )}
                  </div>
                </div>

                {iconRef && (
                  <div className="px-2.5 py-1.5 bg-[#0e1118] border-t border-white/[0.05] flex items-center gap-1.5">
                    <code
                      title={sceneInfo?.dds_paths[spec.id] ?? iconRef}
                      className="text-[10px] font-mono text-slate-400 truncate flex-1"
                    >
                      {iconRef}
                    </code>
                    <button
                      onClick={() => copyRef(spec.id, iconRef)}
                      title="Copy OStim JSON icon path"
                      className="p-1 rounded hover:bg-white/[0.08] text-slate-400 hover:text-white transition cursor-pointer shrink-0"
                    >
                      {copiedKey === spec.id ? (
                        <Check className="w-3 h-3 text-emerald-400" />
                      ) : (
                        <Copy className="w-3 h-3" />
                      )}
                    </button>
                  </div>
                )}
              </div>
            );
          })}
          </>
        )}
      </div>
    </aside>
  );
}
