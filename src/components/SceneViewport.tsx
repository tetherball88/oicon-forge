import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  Armchair,
  BookmarkCheck,
  Box,
  Check,
  ChevronLeft,
  ChevronRight,
  ClipboardPaste,
  Copy,
  Eye,
  EyeOff,
  FlipHorizontal2,
  FolderKanban,
  Grid2x2,
  Hammer,
  Loader2,
  Pause,
  Play,
  RotateCcw,
  Save,
  SkipBack,
  SkipForward,
  Sparkles,
  Star,
  Sun,
  Tag,
} from "lucide-react";
import { api, type RoughFramePayload } from "../api";
import {
  ACTIVITY_META,
  INTENT_META,
  type ActivityBadge,
  type ActivityBadgeOverride,
  type CameraOverride,
  type IntentBadge,
  type IntentBadgeOverride,
  type SceneDto,
  type SelectedSceneInfoDto,
} from "../types";
import { RgbaCanvas } from "./RgbaCanvas";

interface SceneViewportProps {
  scene: SceneDto | null;
  sceneInfo: SelectedSceneInfoDto | null;
  engineOk: boolean;
  engineError: string | null;
  defaultTime: number;
  timeNorm: number;
  camera: CameraOverride | null;
  actorSosBends: Record<number, number>;
  showSchlong: boolean | null;
  includeSchlongGlobal: boolean;
  schlongOnlyOnInteractionGlobal: boolean;
  schlongScaleGlobal: number;
  skyrimDataDirGlobal: string | null;
  modalOpen?: boolean;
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
  hasOverride: boolean;
  isPlaying: boolean;
  forging: boolean;
  lastForgeMs: number | null;
  selectedThemeCount: number;
  canPrev: boolean;
  canNext: boolean;
  folderSceneCount: number;
  folderLabel: string;
  packSceneCount: number;
  librarySceneCount: number;
  missingVisibleCount: number;
  onTimeChange: (t: number) => void;
  onCameraChange: (c: CameraOverride | null) => void;
  onActorSosBendChange: (actorIdx: number, bend: number | null) => void;
  onShowSchlongChange: (v: boolean | null) => void;
  onShowAnimObjectsChange: (v: boolean | null) => void;
  onToggleAnimObject: (edid: string) => void;
  onShowFurnitureChange: (v: boolean | null) => void;
  onShowMagicBadgeChange: (v: boolean | null) => void;
  onShowClimaxBadgeChange: (v: boolean | null) => void;
  onShowPackBadgeChange: (v: boolean | null) => void;
  onIntentBadgeChange: (v: IntentBadgeOverride | null) => void;
  onActivityBadgeChange: (v: ActivityBadgeOverride | null) => void;
  onSecondaryActivityBadgeChange: (v: ActivityBadgeOverride | null) => void;
  onTogglePlay: () => void;
  copiedSourceLabel: string | null;
  onCopySettings: () => void;
  onPasteSettings: () => void;
  onEffectiveCameraChange: (c: CameraOverride) => void;
  onSaveOverride: () => void;
  onResetOverride: () => void;
  onForgeScene: () => void;
  onPrevScene: () => void;
  onNextScene: () => void;
  onForgeFolder: () => void;
  onForgePack: () => void;
  onForgeAllLibrary: () => void;
  onForgeAllMissing: () => void;
  onOpenFolderGrid: () => void;
  onOpenSettings: () => void;
}

function wrapDeg(deg: number): number {
  let d = ((deg + 180) % 360 + 360) % 360 - 180;
  if (d < -180) d += 360;
  return d;
}

export function SceneViewport({
  scene,
  sceneInfo,
  engineOk,
  engineError,
  defaultTime,
  timeNorm,
  camera,
  actorSosBends,
  showSchlong,
  includeSchlongGlobal,
  schlongOnlyOnInteractionGlobal,
  schlongScaleGlobal,
  skyrimDataDirGlobal,
  modalOpen = false,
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
  hasOverride,
  isPlaying,
  forging,
  lastForgeMs,
  selectedThemeCount,
  canPrev,
  canNext,
  folderSceneCount,
  folderLabel,
  packSceneCount,
  librarySceneCount,
  missingVisibleCount,
  onTimeChange,
  onCameraChange,
  onActorSosBendChange,
  onShowSchlongChange,
  onShowAnimObjectsChange,
  onToggleAnimObject,
  onShowFurnitureChange,
  onShowMagicBadgeChange,
  onShowClimaxBadgeChange,
  onShowPackBadgeChange,
  onIntentBadgeChange,
  onActivityBadgeChange,
  onSecondaryActivityBadgeChange,
  onTogglePlay,
  copiedSourceLabel,
  onCopySettings,
  onPasteSettings,
  onEffectiveCameraChange,
  onSaveOverride,
  onResetOverride,
  onForgeScene,
  onPrevScene,
  onNextScene,
  onForgeFolder,
  onForgePack,
  onForgeAllLibrary,
  onForgeAllMissing,
  onOpenFolderGrid,
  onOpenSettings,
}: SceneViewportProps) {
  const [frame, setFrame] = useState<RoughFramePayload | null>(null);
  const [renderErr, setRenderErr] = useState<string | null>(null);
  const [isScrubbing, setIsScrubbing] = useState(false);
  const [effectiveCam, setEffectiveCam] = useState<CameraOverride>({
    azimuth_deg: 0,
    elevation_deg: 15,
    zoom: 1,
    pan_x: 0,
    pan_y: 0,
  });

  useEffect(() => {
    if (!isScrubbing) return;
    const stopScrub = () => setIsScrubbing(false);
    window.addEventListener("pointerup", stopScrub);
    window.addEventListener("pointercancel", stopScrub);
    window.addEventListener("blur", stopScrub);
    return () => {
      window.removeEventListener("pointerup", stopScrub);
      window.removeEventListener("pointercancel", stopScrub);
      window.removeEventListener("blur", stopScrub);
    };
  }, [isScrubbing]);

  const lockCamera = isPlaying || isScrubbing;

  // Coalesced render queue for lag-free 60 FPS orbiting & scrubbing
  const inFlightRef = useRef(false);
  const latestReqRef = useRef<{
    sceneIdx: number;
    timeNorm: number;
    camera: CameraOverride | null;
    actorSosBends: Record<number, number>;
    showSchlong: boolean | null;
    showAnimObjects: boolean | null;
    hiddenAnimObjects: string[];
    showFurniture: boolean | null;
    lockCamera: boolean;
    key: string;
  } | null>(null);
  const renderedKeyRef = useRef<string>("");

  const bendsKey = Object.entries(actorSosBends)
    .sort(([a], [b]) => Number(a) - Number(b))
    .map(([k, v]) => `${k}:${v}`)
    .join(",");
  const hiddenPropsKey = [...hiddenAnimObjects]
    .map((s) => s.toLowerCase())
    .sort()
    .join(",");

  const pumpRender = async () => {
    if (inFlightRef.current) return;
    const req = latestReqRef.current;
    if (!req || req.key === renderedKeyRef.current) return;

    inFlightRef.current = true;
    renderedKeyRef.current = req.key;
    try {
      const payload = await api.renderRoughPreview(
        req.sceneIdx,
        req.timeNorm,
        req.camera,
        req.actorSosBends,
        req.showSchlong,
        req.showAnimObjects,
        req.hiddenAnimObjects,
        req.showFurniture,
        380,
        req.lockCamera,
      );
      setFrame(payload);
      setEffectiveCam(payload.camera);
      onEffectiveCameraChange(payload.camera);
      setRenderErr(null);
    } catch (e) {
      setRenderErr(String(e));
    } finally {
      inFlightRef.current = false;
      if (
        latestReqRef.current &&
        latestReqRef.current.key !== renderedKeyRef.current
      ) {
        pumpRender();
      }
    }
  };

  useEffect(() => {
    if (!scene || !engineOk) {
      setFrame(null);
      renderedKeyRef.current = "";
      latestReqRef.current = null;
      return;
    }
    const camKey = camera
      ? `${camera.azimuth_deg.toFixed(2)},${camera.elevation_deg.toFixed(2)},${camera.auto_frame ? "af" : `${camera.zoom.toFixed(3)},${(camera.pan_x ?? 0).toFixed(3)},${(camera.pan_y ?? 0).toFixed(3)}`}`
      : "auto";
    const defaultSchlong =
      includeSchlongGlobal &&
      (!schlongOnlyOnInteractionGlobal ||
        scene.has_schlong_interaction ||
        Object.keys(actorSosBends).length > 0);
    const effSchlong = showSchlong ?? defaultSchlong;
    const effProps = showAnimObjects ?? includeAnimObjectsGlobal;
    const effFurn = showFurniture ?? includeFurnitureGlobal;
    const key = `${scene.index}|${scene.key}|${timeNorm.toFixed(4)}|${camKey}|${bendsKey || "auto"}|${effSchlong}|${schlongScaleGlobal.toFixed(3)}|${effProps}|${hiddenPropsKey}|${effFurn}|${skyrimDataDirGlobal ?? ""}|${autoBodyFocusGlobal}|${lockCamera ? "lock" : "free"}`;
    latestReqRef.current = {
      sceneIdx: scene.index,
      timeNorm,
      camera,
      actorSosBends,
      showSchlong,
      showAnimObjects,
      hiddenAnimObjects,
      showFurniture,
      lockCamera,
      key,
    };
    pumpRender();
  }, [
    scene?.index,
    scene?.key,
    scene?.has_schlong_interaction,
    engineOk,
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
    autoBodyFocusGlobal,
    lockCamera,
  ]);

  // Smooth real-time playback loop using requestAnimationFrame
  const timeRef = useRef(timeNorm);
  timeRef.current = timeNorm;
  const duration = sceneInfo?.duration ?? 1.5;

  useEffect(() => {
    if (!isPlaying || !scene || !engineOk) return;
    let rafId = 0;
    let lastTs = performance.now();
    const tick = (now: number) => {
      const dt = Math.min((now - lastTs) / 1000, 0.1);
      lastTs = now;
      const next = (timeRef.current + dt / Math.max(duration, 0.5)) % 1.0;
      timeRef.current = next;
      onTimeChange(next);
      rafId = window.requestAnimationFrame(tick);
    };
    rafId = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(rafId);
  }, [isPlaying, scene?.index, engineOk, duration]);

  // Interactive pointer drag: Left-drag = orbit, Right/Middle-drag or Shift+Left-drag = pan
  const dragRef = useRef<{
    pointerId: number;
    mode: "orbit" | "pan";
    startX: number;
    startY: number;
    stageW: number;
    stageH: number;
    startCam: CameraOverride;
  } | null>(null);
  const [dragMode, setDragMode] = useState<"orbit" | "pan" | null>(null);

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!scene) return;
    const isPan =
      e.button === 1 || e.button === 2 || (e.button === 0 && e.shiftKey);
    const isOrbit = e.button === 0 && !e.shiftKey;
    if (!isPan && !isOrbit) return;
    if (isPan) e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    const rect = e.currentTarget.getBoundingClientRect();
    const baseCam = camera
      ? camera.auto_frame
        ? {
            azimuth_deg: camera.azimuth_deg,
            elevation_deg: camera.elevation_deg,
            zoom: effectiveCam.zoom,
            pan_x: effectiveCam.pan_x ?? 0,
            pan_y: effectiveCam.pan_y ?? 0,
            auto_frame: true,
          }
        : camera
      : { ...effectiveCam, auto_frame: true };
    dragRef.current = {
      pointerId: e.pointerId,
      mode: isPan ? "pan" : "orbit",
      startX: e.clientX,
      startY: e.clientY,
      stageW: Math.max(rect.width, 1),
      stageH: Math.max(rect.height, 1),
      startCam: {
        ...baseCam,
        pan_x: baseCam.pan_x ?? 0,
        pan_y: baseCam.pan_y ?? 0,
      },
    };
    setDragMode(isPan ? "pan" : "orbit");
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== e.pointerId) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    if (drag.mode === "pan") {
      // Grab-and-drag feel: dragging scene right moves camera left (pan_x decreases);
      // dragging scene down moves camera up (pan_y increases). 1:1 with cursor at any zoom.
      const invZoom = 1 / Math.max(drag.startCam.zoom, 0.4);
      const nextPanX = Math.max(
        -1.2,
        Math.min(1.2, drag.startCam.pan_x - (dx / drag.stageW) * invZoom),
      );
      const nextPanY = Math.max(
        -1.2,
        Math.min(1.2, drag.startCam.pan_y + (dy / drag.stageH) * invZoom),
      );
      onCameraChange({
        azimuth_deg: drag.startCam.azimuth_deg,
        elevation_deg: drag.startCam.elevation_deg,
        zoom: drag.startCam.zoom,
        pan_x: Math.round(nextPanX * 1000) / 1000,
        pan_y: Math.round(nextPanY * 1000) / 1000,
        auto_frame: false,
      });
    } else {
      const az = wrapDeg(drag.startCam.azimuth_deg - dx * 0.65);
      const el = Math.max(-65, Math.min(75, drag.startCam.elevation_deg + dy * 0.45));
      onCameraChange({
        azimuth_deg: Math.round(az * 10) / 10,
        elevation_deg: Math.round(el * 10) / 10,
        zoom: drag.startCam.zoom,
        pan_x: drag.startCam.pan_x,
        pan_y: drag.startCam.pan_y,
        auto_frame: Boolean(drag.startCam.auto_frame),
      });
    }
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (dragRef.current?.pointerId === e.pointerId) {
      dragRef.current = null;
      setDragMode(null);
    }
  };

  const stageRef = useRef<HTMLDivElement | null>(null);
  const wheelHandlerRef = useRef<(e: WheelEvent) => void>(() => {});
  wheelHandlerRef.current = (e: WheelEvent) => {
    if (!scene) return;
    e.preventDefault();
    const baseCam = camera
      ? camera.auto_frame
        ? {
            ...camera,
            zoom: effectiveCam.zoom,
            pan_x: effectiveCam.pan_x ?? 0,
            pan_y: effectiveCam.pan_y ?? 0,
          }
        : camera
      : effectiveCam;
    const factor = e.deltaY < 0 ? 1.08 : 0.925;
    const zoom = Math.max(0.45, Math.min(2.2, baseCam.zoom * factor));
    onCameraChange({
      azimuth_deg: baseCam.azimuth_deg,
      elevation_deg: baseCam.elevation_deg,
      zoom: Math.round(zoom * 100) / 100,
      pan_x: baseCam.pan_x ?? 0,
      pan_y: baseCam.pan_y ?? 0,
      auto_frame: false,
    });
  };

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const listener = (e: WheelEvent) => wheelHandlerRef.current(e);
    el.addEventListener("wheel", listener, { passive: false });
    return () => el.removeEventListener("wheel", listener);
  }, [scene?.index]);

  const flip180 = () => {
    const keepAutoFrame = camera ? Boolean(camera.auto_frame) : true;
    const baseCam = camera ?? effectiveCam;
    onCameraChange({
      azimuth_deg: Math.round(wrapDeg(baseCam.azimuth_deg + 180) * 10) / 10,
      elevation_deg: baseCam.elevation_deg,
      zoom: baseCam.zoom,
      pan_x: keepAutoFrame ? 0 : -(baseCam.pan_x ?? 0),
      pan_y: keepAutoFrame ? 0 : (baseCam.pan_y ?? 0),
      auto_frame: keepAutoFrame,
    });
  };

  // WASD keyboard camera pan (up/down/left/right)
  const latestCamRef = useRef<CameraOverride>(effectiveCam);
  latestCamRef.current = camera
    ? camera.auto_frame
      ? {
          ...camera,
          zoom: effectiveCam.zoom,
          pan_x: effectiveCam.pan_x ?? 0,
          pan_y: effectiveCam.pan_y ?? 0,
        }
      : camera
    : effectiveCam;
  useEffect(() => {
    if (!scene || modalOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      const k = e.key.toLowerCase();
      if (k !== "w" && k !== "a" && k !== "s" && k !== "d") return;
      e.preventDefault();
      const base = latestCamRef.current;
      const step = (e.shiftKey ? 0.1 : 0.04) / Math.max(base.zoom, 0.4);
      let px = base.pan_x ?? 0;
      let py = base.pan_y ?? 0;
      if (k === "a") px -= step;
      if (k === "d") px += step;
      if (k === "w") py += step;
      if (k === "s") py -= step;
      onCameraChange({
        azimuth_deg: base.azimuth_deg,
        elevation_deg: base.elevation_deg,
        zoom: base.zoom,
        pan_x: Math.round(Math.max(-1.2, Math.min(1.2, px)) * 1000) / 1000,
        pan_y: Math.round(Math.max(-1.2, Math.min(1.2, py)) * 1000) / 1000,
        auto_frame: false,
      });
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [scene?.index, modalOpen, onCameraChange]);

  const [justCopied, setJustCopied] = useState(false);

  const handleCopyClick = () => {
    onCopySettings();
    setJustCopied(true);
    window.setTimeout(() => setJustCopied(false), 1200);
  };

  const displayCam: CameraOverride = camera
    ? camera.auto_frame
      ? {
          azimuth_deg: camera.azimuth_deg,
          elevation_deg: camera.elevation_deg,
          zoom: effectiveCam.zoom,
          pan_x: effectiveCam.pan_x ?? 0,
          pan_y: effectiveCam.pan_y ?? 0,
          auto_frame: true,
        }
      : camera
    : effectiveCam;
  const isAutoFrameActive = !camera || Boolean(camera.auto_frame);
  const customParts: string[] = [];
  if (camera) {
    customParts.push(camera.auto_frame ? "Orbit" : "Camera");
  }
  if (Math.abs(timeNorm - defaultTime) > 0.002) {
    customParts.push("Time");
  }
  if (Object.keys(actorSosBends).length > 0) {
    customParts.push("sosBend");
  }
  if (showSchlong !== null) {
    customParts.push("Schlong");
  }
  if (showAnimObjects !== null || hiddenAnimObjects.length > 0) {
    customParts.push("Props");
  }
  if (showFurniture !== null) {
    customParts.push("Furn");
  }
  if (
    showMagicBadge !== null ||
    showClimaxBadge !== null ||
    showPackBadge !== null ||
    intentBadge !== null ||
    activityBadge !== null ||
    secondaryActivityBadge !== null
  ) {
    customParts.push("Badges");
  }
  // Build ordered lists of male/female actors with matching 3D viewport accent colors (same_sex_rank % 6)
  const maleColors = [
    { dot: "#22f0e6", text: "text-cyan-300", badge: "bg-cyan-400/12 border-cyan-400/35 text-cyan-200" },
    { dot: "#24f5a8", text: "text-emerald-300", badge: "bg-emerald-400/12 border-emerald-400/35 text-emerald-200" },
    { dot: "#5ca8ff", text: "text-blue-300", badge: "bg-blue-400/12 border-blue-400/35 text-blue-200" },
    { dot: "#757aff", text: "text-indigo-300", badge: "bg-indigo-400/12 border-indigo-400/35 text-indigo-200" },
    { dot: "#7adbf9", text: "text-sky-300", badge: "bg-sky-400/12 border-sky-400/35 text-sky-200" },
    { dot: "#8ff561", text: "text-lime-300", badge: "bg-lime-400/12 border-lime-400/35 text-lime-200" },
  ];
  const femaleColors = [
    { dot: "#ff5c8f", badge: "bg-pink-400/12 border-pink-400/35 text-pink-200" },
    { dot: "#d96bff", badge: "bg-purple-400/12 border-purple-400/35 text-purple-200" },
    { dot: "#ff8f57", badge: "bg-orange-400/12 border-orange-400/35 text-orange-200" },
    { dot: "#5ceb8a", badge: "bg-emerald-400/12 border-emerald-400/35 text-emerald-200" },
    { dot: "#fadb47", badge: "bg-amber-400/12 border-amber-400/35 text-amber-200" },
    { dot: "#f5384d", badge: "bg-rose-400/12 border-rose-400/35 text-rose-200" },
  ];
  const femaleCount = (scene?.actor_sexes ?? []).filter((s) => s !== "male").length;
  const maleActors = (scene?.actor_sexes ?? []).reduce<
    Array<{
      actorIdx: number;
      maleRank: number;
      defaultBend: number;
      customBend: number | undefined;
      effectiveBend: number;
      color: (typeof maleColors)[number];
    }>
  >((acc, sex, actorIdx) => {
    if (sex === "male") {
      const maleRank = acc.length;
      const defaultBend =
        scene?.actor_default_sos_bends?.[actorIdx] ?? scene?.default_sos_bend ?? 0;
      const customBend = actorSosBends[actorIdx];
      acc.push({
        actorIdx,
        maleRank,
        defaultBend,
        customBend,
        effectiveBend: customBend ?? defaultBend,
        color: maleColors[maleRank % maleColors.length],
      });
    }
    return acc;
  }, []);
  const defaultSchlong =
    includeSchlongGlobal &&
    (!schlongOnlyOnInteractionGlobal ||
      Boolean(scene?.has_schlong_interaction) ||
      Object.keys(actorSosBends).length > 0);
  const effectiveSchlong = showSchlong ?? defaultSchlong;
  const effectiveProps = showAnimObjects ?? includeAnimObjectsGlobal;
  const effectiveFurn = showFurniture ?? includeFurnitureGlobal;
  const defaultMagic = includeMagicBadgeGlobal && Boolean(scene?.has_magic_tag);
  const effectiveMagic = showMagicBadge ?? defaultMagic;
  const defaultClimax =
    includeClimaxBadgeGlobal && Boolean(scene?.has_climax_annotation);
  const effectiveClimax = showClimaxBadge ?? defaultClimax;
  const defaultPackBadge =
    includePackBadgeGlobal && Boolean(scene?.has_pack_badge);
  const effectivePackBadge = Boolean(scene?.has_pack_badge) && (showPackBadge ?? includePackBadgeGlobal);
  const defaultIntent: IntentBadge | null = includeIntentBadgeGlobal
    ? (scene?.detected_intent ?? null)
    : null;
  const effectiveIntent: IntentBadge | null =
    intentBadge === "off"
      ? null
      : intentBadge !== null
        ? intentBadge
        : defaultIntent;
  const defaultActivity: ActivityBadge | null = includeActivityBadgeGlobal
    ? (scene?.detected_activity ?? null)
    : null;
  const effectiveActivity: ActivityBadge | null =
    activityBadge === "off"
      ? null
      : activityBadge !== null
        ? activityBadge
        : defaultActivity;
  const defaultSecondaryActivity: ActivityBadge | null =
    includeActivityBadgeGlobal
      ? (scene?.detected_secondary_activity ?? null)
      : null;
  const effectiveSecondaryActivity: ActivityBadge | null =
    secondaryActivityBadge === "off"
      ? null
      : secondaryActivityBadge !== null
        ? secondaryActivityBadge
        : defaultSecondaryActivity;
  const propCount = scene?.anim_object_names.length ?? 0;
  const hiddenPropSet = new Set(hiddenAnimObjects.map((s) => s.toLowerCase()));
  const visiblePropCount = effectiveProps
    ? (scene?.anim_object_names ?? []).filter(
        (n) => !hiddenPropSet.has(n.toLowerCase()),
      ).length
    : 0;
  const furnType = scene?.furniture ?? null;

  const toggleSceneSchlong = () => {
    const next = !effectiveSchlong;
    onShowSchlongChange(next === defaultSchlong ? null : next);
  };

  const toggleSceneProps = () => {
    const next = !effectiveProps;
    onShowAnimObjectsChange(next === includeAnimObjectsGlobal ? null : next);
  };

  const toggleSceneFurn = () => {
    const next = !effectiveFurn;
    onShowFurnitureChange(next === includeFurnitureGlobal ? null : next);
  };

  const toggleSceneMagic = () => {
    const next = !effectiveMagic;
    onShowMagicBadgeChange(next === defaultMagic ? null : next);
  };

  const toggleSceneClimax = () => {
    const next = !effectiveClimax;
    onShowClimaxBadgeChange(next === defaultClimax ? null : next);
  };

  const toggleScenePackBadge = () => {
    const next = !effectivePackBadge;
    onShowPackBadgeChange(next === defaultPackBadge ? null : next);
  };

  if (!scene) {
    return (
      <main className="flex-1 min-w-0 bg-[#0b0d12] flex flex-col items-center justify-center p-8 text-center">
        <div className="w-16 h-16 rounded-2xl bg-gradient-to-br from-amber-400/20 to-amber-500/5 border border-amber-400/25 flex items-center justify-center mb-4">
          <Sparkles className="w-8 h-8 text-amber-300" />
        </div>
        <h2 className="text-base font-semibold text-white">
          Welcome to OIconForge Studio
        </h2>
        <p className="text-xs text-slate-400 max-w-md mt-1.5 leading-relaxed">
          Select any animation scene in the left folder explorer to inspect its
          3D pose, scrub the playback timeline, orbit the camera, and forge
          128×128 OStim `.dds` icons across all selected themes.
        </p>
        {!engineOk && (
          <button
            onClick={onOpenSettings}
            className="mt-5 px-4 py-2 rounded-lg bg-red-500/15 hover:bg-red-500/25 border border-red-400/40 text-red-200 text-xs font-medium flex items-center gap-2 cursor-pointer transition"
          >
            <AlertTriangle className="w-4 h-4" />
            <span>Configure Skyrim Mesh Assets in Settings</span>
          </button>
        )}
      </main>
    );
  }

  return (
    <main className="flex-1 min-w-0 bg-[#0b0d12] flex flex-col min-h-0 overflow-hidden">
      {/* Top Scene Metadata & Primary Forge CTA */}
      <div className="px-5 py-3 border-b border-white/[0.06] bg-[#0e1118]/90 flex items-center justify-between gap-4 shrink-0">
        <div className="min-w-0 flex-1">
          {/* Breadcrumb */}
          <div className="flex items-center gap-1.5 text-[11px] text-slate-400 truncate">
            <span className="text-sky-400 font-medium">{scene.pack_name}</span>
            {scene.rel_dir && (
              <>
                <span className="text-slate-600">/</span>
                <span className="font-mono text-slate-400 truncate">
                  {scene.rel_dir}
                </span>
              </>
            )}
          </div>

          {/* Title + Badges */}
          <div className="flex items-center gap-2 mt-0.5 flex-wrap">
            <h1 className="text-[15px] font-semibold text-white tracking-tight truncate">
              {scene.display_name || scene.stem}
            </h1>
            <span className="text-[10.5px] font-mono px-1.5 py-0.5 rounded bg-white/[0.06] text-slate-300 border border-white/[0.07]">
              {scene.stem}.json
            </span>
            <div className="flex items-center gap-1">
              {(() => {
                let mRank = 0;
                let fRank = 0;
                return scene.actor_sexes.map((sex, idx) => {
                  const isAny = Boolean(scene.actor_is_any?.[idx]);
                  if (sex === "male") {
                    const rank = mRank++;
                    const mc = maleColors[rank % maleColors.length];
                    return (
                      <span
                        key={idx}
                        title={`Actor ${idx + 1} (Male ${rank + 1}${isAny ? " · JSON: any" : ""})`}
                        className={`text-[10px] font-semibold px-1.5 py-0.5 rounded border flex items-center gap-1 ${mc.badge}`}
                      >
                        {maleActors.length > 1 && (
                          <span
                            className="w-1.5 h-1.5 rounded-full inline-block"
                            style={{ backgroundColor: mc.dot }}
                          />
                        )}
                        <span>
                          {maleActors.length > 1 ? `M${rank + 1}` : "M"}
                        </span>
                        {isAny && (
                          <span className="text-[9px] opacity-70 font-normal">
                            any
                          </span>
                        )}
                      </span>
                    );
                  }
                  const rank = fRank++;
                  const fc = femaleColors[rank % femaleColors.length];
                  return (
                    <span
                      key={idx}
                      title={`Actor ${idx + 1} (${sex === "female" ? `Female ${rank + 1}` : sex}${isAny ? " · JSON: any" : ""})`}
                      className={`text-[10px] font-semibold px-1.5 py-0.5 rounded border flex items-center gap-1 ${fc.badge}`}
                    >
                      {femaleCount > 1 && (
                        <span
                          className="w-1.5 h-1.5 rounded-full inline-block"
                          style={{ backgroundColor: fc.dot }}
                        />
                      )}
                      <span>
                        {sex === "female" ? (femaleCount > 1 ? `F${rank + 1}` : "F") : "?"}
                      </span>
                      {isAny && (
                        <span className="text-[9px] opacity-70 font-normal">
                          any
                        </span>
                      )}
                    </span>
                  );
                });
              })()}
            </div>
            {propCount > 0 && (
              <span
                title={`AnimObjects: ${scene.anim_object_names.join(", ")}`}
                className={`text-[10px] font-medium px-1.5 py-0.5 rounded-full border flex items-center gap-1 ${
                  visiblePropCount > 0
                    ? "bg-amber-400/15 border-amber-400/35 text-amber-200"
                    : "bg-white/[0.04] border-white/[0.08] text-slate-400 line-through"
                }`}
              >
                <Box className="w-2.5 h-2.5 shrink-0" />
                <span>
                  {scene.anim_object_names.slice(0, 2).join(", ")}
                  {propCount > 2 ? ` +${propCount - 2}` : ""}
                </span>
              </span>
            )}
            {furnType && (
              <span
                title={`OStim in-game furniture: ${furnType}`}
                className={`text-[10px] font-medium px-1.5 py-0.5 rounded-full border flex items-center gap-1 ${
                  effectiveFurn
                    ? "bg-indigo-400/15 border-indigo-400/35 text-indigo-200"
                    : "bg-white/[0.04] border-white/[0.08] text-slate-400 line-through"
                }`}
              >
                <Armchair className="w-2.5 h-2.5 shrink-0" />
                <span>{furnType}</span>
              </span>
            )}
            {(scene.has_magic_tag || effectiveMagic) && (
              <span
                title={
                  scene.has_magic_tag
                    ? "Magic tag detected — corner sparkles badge stamped on icons"
                    : "Manual magic sparkles badge enabled for this scene"
                }
                className={`text-[10px] font-medium px-1.5 py-0.5 rounded-full border flex items-center gap-1 ${
                  effectiveMagic
                    ? "bg-violet-400/15 border-violet-400/35 text-violet-200"
                    : "bg-white/[0.04] border-white/[0.08] text-slate-400 line-through"
                }`}
              >
                <Sparkles className="w-2.5 h-2.5 shrink-0" />
                <span>magic</span>
              </span>
            )}
            {(scene.has_climax_annotation || effectiveClimax) && (
              <span
                title={
                  scene.has_climax_annotation
                    ? "HKX OStimClimax annotation detected — bottom-left climax burst badge stamped on icons"
                    : "Manual bottom-left climax burst badge enabled for this scene"
                }
                className={`text-[10px] font-medium px-1.5 py-0.5 rounded-full border flex items-center gap-1 ${
                  effectiveClimax
                    ? "bg-rose-500/15 border-rose-400/35 text-rose-200"
                    : "bg-white/[0.04] border-white/[0.08] text-slate-400 line-through"
                }`}
              >
                <Sun className="w-2.5 h-2.5 shrink-0" />
                <span>climax</span>
              </span>
            )}
            {(scene.detected_intent || effectiveIntent) && (
              <span
                title={
                  effectiveIntent
                    ? `OStimNet intent badge: ${INTENT_META[effectiveIntent].label}`
                    : `Detected intent (${scene.detected_intent}) hidden for this scene`
                }
                className={`text-[10px] font-medium px-1.5 py-0.5 rounded-full border flex items-center gap-1 ${
                  effectiveIntent
                    ? INTENT_META[effectiveIntent].pillClass
                    : "bg-white/[0.04] border-white/[0.08] text-slate-400 line-through"
                }`}
              >
                <span>
                  {INTENT_META[(effectiveIntent ?? scene.detected_intent)!].symbol}
                </span>
                <span>
                  {INTENT_META[(effectiveIntent ?? scene.detected_intent)!].label}
                </span>
              </span>
            )}
            {(scene.detected_activity || effectiveActivity) && (
              <span
                title={
                  effectiveActivity
                    ? `Bottom-right activity badge: ${ACTIVITY_META[effectiveActivity].label} (${ACTIVITY_META[effectiveActivity].short})`
                    : `Detected activity (${scene.detected_activity}) hidden for this scene`
                }
                className={`text-[10px] font-semibold px-1.5 py-0.5 rounded-full border flex items-center gap-1 ${
                  effectiveActivity
                    ? ACTIVITY_META[effectiveActivity].pillClass
                    : "bg-white/[0.04] border-white/[0.08] text-slate-400 line-through"
                }`}
              >
                <span className="font-mono">
                  {ACTIVITY_META[(effectiveActivity ?? scene.detected_activity)!].short}
                </span>
                <span className="font-medium">
                  {ACTIVITY_META[(effectiveActivity ?? scene.detected_activity)!].label}
                </span>
              </span>
            )}
            {(scene.detected_secondary_activity || effectiveSecondaryActivity) && (
              <span
                title={
                  effectiveSecondaryActivity
                    ? `Bottom-left secondary activity badge: ${ACTIVITY_META[effectiveSecondaryActivity].label} (${ACTIVITY_META[effectiveSecondaryActivity].short})`
                    : `Detected secondary activity (${scene.detected_secondary_activity}) hidden for this scene`
                }
                className={`text-[10px] font-semibold px-1.5 py-0.5 rounded-full border flex items-center gap-1 ${
                  effectiveSecondaryActivity
                    ? ACTIVITY_META[effectiveSecondaryActivity].pillClass
                    : "bg-white/[0.04] border-white/[0.08] text-slate-400 line-through"
                }`}
              >
                <span className="font-mono">
                  {
                    ACTIVITY_META[
                      (effectiveSecondaryActivity ??
                        scene.detected_secondary_activity)!
                    ].short
                  }
                </span>
                <span className="font-medium">
                  {
                    ACTIVITY_META[
                      (effectiveSecondaryActivity ??
                        scene.detected_secondary_activity)!
                    ].label
                  }
                </span>
              </span>
            )}
            {(hasOverride || customParts.length > 0) && (
              <span
                title={
                  customParts.length > 0
                    ? `Active scene overrides: ${customParts.join(", ")}`
                    : "Scene has saved overrides"
                }
                className={`text-[10px] font-medium px-1.5 py-0.5 rounded-full border flex items-center gap-1 ${
                  camera && !camera.auto_frame
                    ? "bg-amber-400/15 border-amber-400/30 text-amber-300"
                    : "bg-sky-400/12 border-sky-400/30 text-sky-200"
                }`}
              >
                <Star
                  className={`w-2.5 h-2.5 ${
                    camera && !camera.auto_frame
                      ? "fill-amber-300"
                      : "fill-sky-300"
                  }`}
                />
                <span>
                  {customParts.length > 0
                    ? `Custom: ${customParts.join(" · ")}`
                    : "Custom Override"}
                </span>
              </span>
            )}
            {scene.tags.slice(0, 4).map((tag) => (
              <span
                key={tag}
                className="text-[10px] px-1.5 py-0.5 rounded bg-white/[0.03] text-slate-400 border border-white/[0.05] hidden 2xl:inline"
              >
                #{tag}
              </span>
            ))}
          </div>
        </div>

        {/* Scene Nav + Primary Forge CTA */}
        <div className="flex items-center gap-2 shrink-0">
          <div className="flex items-center rounded-lg bg-[#141822] border border-white/[0.07] p-0.5">
            <button
              onClick={onPrevScene}
              disabled={!canPrev}
              title="Previous scene"
              className="h-7 w-7 rounded-md hover:bg-white/[0.08] text-slate-300 hover:text-white flex items-center justify-center transition cursor-pointer disabled:opacity-30 disabled:cursor-default"
            >
              <ChevronLeft className="w-4 h-4" />
            </button>
            <button
              onClick={onNextScene}
              disabled={!canNext}
              title="Next scene"
              className="h-7 w-7 rounded-md hover:bg-white/[0.08] text-slate-300 hover:text-white flex items-center justify-center transition cursor-pointer disabled:opacity-30 disabled:cursor-default"
            >
              <ChevronRight className="w-4 h-4" />
            </button>
          </div>

          <button
            onClick={onForgeScene}
            disabled={forging || !engineOk || !scene.has_all_hkx || selectedThemeCount === 0}
            className="h-9 px-4 rounded-xl bg-gradient-to-b from-[#f7d87c] via-[#e6ae42] to-[#cc8f24] hover:brightness-110 active:scale-[0.98] text-[#111318] font-semibold text-xs flex items-center gap-2 shadow-[0_0_24px_rgba(234,179,72,0.28)] ring-1 ring-amber-200/40 transition cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed"
          >
            {forging ? (
              <Loader2 className="w-4 h-4 animate-spin" />
            ) : lastForgeMs !== null ? (
              <Check className="w-4 h-4 stroke-[2.6]" />
            ) : (
              <Hammer className="w-4 h-4 stroke-[2.2]" />
            )}
            <span>
              {forging
                ? "Forging..."
                : lastForgeMs !== null
                  ? `Forged (${lastForgeMs}ms)`
                  : `Forge Scene (${selectedThemeCount})`}
            </span>
          </button>
        </div>
      </div>

      {/* Main Scrollable Studio Body */}
      <div className="flex-1 overflow-y-auto px-5 py-4 flex flex-col items-center gap-4">
        {/* Error Banner if assets missing or HKX error */}
        {(!engineOk || sceneInfo?.clip_error || renderErr) && (
          <div className="w-full max-w-[680px] rounded-xl bg-red-500/10 border border-red-400/30 px-3.5 py-2.5 flex items-center justify-between gap-3 text-xs text-red-200">
            <div className="flex items-center gap-2 min-w-0">
              <AlertTriangle className="w-4 h-4 text-red-400 shrink-0" />
              <span className="truncate">
                {!engineOk
                  ? `Mesh engine unavailable: ${engineError ?? "Check Settings"}`
                  : sceneInfo?.clip_error || renderErr}
              </span>
            </div>
            {!engineOk && (
              <button
                onClick={onOpenSettings}
                className="px-2.5 py-1 rounded-md bg-red-500/20 hover:bg-red-500/30 text-red-100 font-medium shrink-0 cursor-pointer"
              >
                Open Settings
              </button>
            )}
          </div>
        )}

        {/* 3D Interactive Stage */}
        <div className="w-full max-w-[680px] flex flex-col items-center">
          <div
            ref={stageRef}
            onPointerDown={handlePointerDown}
            onPointerMove={handlePointerMove}
            onPointerUp={handlePointerUp}
            onPointerCancel={handlePointerUp}
            onContextMenu={(e) => e.preventDefault()}
            onDoubleClick={() => onCameraChange(null)}
            className={`relative w-full max-w-[420px] aspect-square rounded-2xl border overflow-hidden select-none shadow-[0_20px_50px_rgba(0,0,0,0.6)] transition-colors ${
              dragMode === "pan"
                ? "cursor-move border-sky-400/55"
                : dragMode === "orbit"
                  ? "cursor-grabbing border-amber-400/50"
                  : "cursor-grab border-white/[0.09] hover:border-white/[0.16]"
            }`}
            style={{
              background:
                "radial-gradient(circle at 50% 42%, #1d2230 0%, #11141d 68%, #0a0c12 100%)",
            }}
          >
            {/* Subtle studio dot grid backdrop */}
            <div
              className="absolute inset-0 pointer-events-none opacity-25"
              style={{
                backgroundImage:
                  "radial-gradient(rgba(255,255,255,0.22) 1px, transparent 1px)",
                backgroundSize: "20px 20px",
              }}
            />

            {/* Rendered 3D Rough Shape Canvas */}
            {frame ? (
              <RgbaCanvas
                width={frame.width}
                height={frame.height}
                rgba={frame.rgba}
                className="relative z-10 w-full h-full object-contain pointer-events-none"
              />
            ) : (
              <div className="relative z-10 w-full h-full flex flex-col items-center justify-center text-xs text-slate-500 gap-2">
                {engineOk && scene.has_all_hkx ? (
                  <>
                    <Loader2 className="w-5 h-5 animate-spin text-amber-400/70" />
                    <span>Posing skinned 3D meshes...</span>
                  </>
                ) : (
                  <span>Preview unavailable</span>
                )}
              </div>
            )}

            {/* Top-left HUD: Camera Mode & Angles */}
            <div className="absolute top-3 left-3 z-20 flex items-center gap-1.5 pointer-events-none">
              <span
                className={`px-2 py-1 rounded-lg text-[10.5px] font-medium backdrop-blur-md border ${
                  camera && !camera.auto_frame
                    ? "bg-amber-400/18 border-amber-400/35 text-amber-200"
                    : camera?.auto_frame
                      ? "bg-sky-400/18 border-sky-400/35 text-sky-200"
                      : "bg-[#0d1017]/75 border-white/[0.09] text-slate-300"
                }`}
              >
                {!camera
                  ? lockCamera
                    ? "Auto Camera · Locked"
                    : "Auto Camera"
                  : camera.auto_frame
                    ? lockCamera
                      ? "Custom Orbit · Locked"
                      : "Custom Orbit · Auto Zoom"
                    : "Custom Cam"}
              </span>
              <span className="px-2 py-1 rounded-lg text-[10.5px] font-mono tabular-nums bg-[#0d1017]/75 backdrop-blur-md border border-white/[0.08] text-slate-300">
                Az {displayCam.azimuth_deg.toFixed(0)}° · El{" "}
                {displayCam.elevation_deg.toFixed(0)}° ·{" "}
                {displayCam.zoom.toFixed(2)}×
              </span>
            </div>

            {/* Top-right HUD: Quick Camera Actions (kept compact so it never overlaps Top-left HUD) */}
            <div
              className="absolute top-3 right-3 z-20 flex items-center gap-1"
              onPointerDown={(e) => e.stopPropagation()}
            >
              <button
                onClick={flip180}
                title="Flip camera 180° around scene"
                className="h-7 px-2 rounded-lg bg-[#0d1017]/80 hover:bg-[#191f2d] backdrop-blur-md border border-white/[0.1] text-[10.5px] text-slate-200 flex items-center gap-1 transition cursor-pointer"
              >
                <FlipHorizontal2 className="w-3.5 h-3.5 text-amber-300" />
                <span>180°</span>
              </button>
              {camera && (
                <button
                  onClick={() => onCameraChange(null)}
                  title="Reset camera to Auto-Best angle (or double-click stage)"
                  className="h-7 px-2 rounded-lg bg-[#0d1017]/80 hover:bg-[#191f2d] backdrop-blur-md border border-white/[0.1] text-[10.5px] text-slate-200 flex items-center gap-1 transition cursor-pointer"
                >
                  <RotateCcw className="w-3 h-3" />
                  <span>Auto</span>
                </button>
              )}
            </div>

            {/* Bottom HUD Hint */}
            <div className="absolute bottom-2.5 inset-x-3 z-20 flex items-center justify-between pointer-events-none">
              <span className="text-[10px] text-slate-400/80 bg-[#0d1017]/65 backdrop-blur-sm px-2 py-0.5 rounded-md border border-white/[0.05]">
                Left-drag orbit · Right-drag / WASD pan · Scroll zoom · Dbl-click reset
              </span>
              {maleActors.length > 0 && (
                <span
                  className={`text-[10px] font-mono bg-[#0d1017]/75 px-2 py-0.5 rounded-md border ${
                    effectiveSchlong
                      ? "text-sky-300/90 border-sky-400/20"
                      : "text-slate-400 border-white/[0.08] line-through"
                  }`}
                >
                  {!effectiveSchlong
                    ? "Schlong Off"
                    : maleActors.length === 1
                      ? `sosBend ${maleActors[0].effectiveBend >= 0 ? `+${maleActors[0].effectiveBend}` : maleActors[0].effectiveBend}`
                      : maleActors
                          .map(
                            (m) =>
                              `M${m.maleRank + 1} ${m.effectiveBend >= 0 ? `+${m.effectiveBend}` : m.effectiveBend}`,
                          )
                          .join(" · ")}
                </span>
              )}
            </div>
          </div>

          {/* Scene Overlays & Corner Badges Strip */}
          <div className="mt-2.5 w-full flex items-center justify-center gap-1.5 flex-wrap">
            {maleActors.length > 0 && (
              <button
                onClick={toggleSceneSchlong}
                title={
                  effectiveSchlong
                    ? "Male schlong mesh visible — click to hide schlongs on this scene"
                    : "Male schlong mesh hidden on this scene — click to show"
                }
                className={`h-7 px-2.5 rounded-lg border text-[11px] font-medium flex items-center gap-1.5 transition cursor-pointer ${
                  effectiveSchlong
                    ? "bg-sky-400/16 hover:bg-sky-400/26 border-sky-400/40 text-sky-200"
                    : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
                }`}
              >
                {effectiveSchlong ? (
                  <Eye className="w-3.5 h-3.5" />
                ) : (
                  <EyeOff className="w-3.5 h-3.5" />
                )}
                <span>{effectiveSchlong ? "Schlong" : "Schlong Off"}</span>
              </button>
            )}
            {propCount > 0 && (
              <button
                onClick={toggleSceneProps}
                title={`AnimObjects: ${scene.anim_object_names.join(", ")}\nClick to ${effectiveProps ? "hide all" : "show"} props for this scene`}
                className={`h-7 px-2.5 rounded-lg border text-[11px] font-medium flex items-center gap-1.5 transition cursor-pointer ${
                  visiblePropCount > 0
                    ? "bg-amber-400/18 hover:bg-amber-400/28 border-amber-400/45 text-amber-200"
                    : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
                }`}
              >
                <Box className="w-3.5 h-3.5" />
                <span>
                  {!effectiveProps
                    ? "Props Off"
                    : visiblePropCount === propCount
                      ? `Props (${propCount})`
                      : `Props (${visiblePropCount}/${propCount})`}
                </span>
              </button>
            )}
            {furnType && (
              <button
                onClick={toggleSceneFurn}
                title={`OStim in-game furniture: ${furnType}\nClick to ${effectiveFurn ? "hide" : "show"} furniture for this scene`}
                className={`h-7 px-2.5 rounded-lg border text-[11px] font-medium flex items-center gap-1.5 transition cursor-pointer ${
                  effectiveFurn
                    ? "bg-indigo-400/18 hover:bg-indigo-400/28 border-indigo-400/45 text-indigo-200"
                    : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
                }`}
              >
                <Armchair className="w-3.5 h-3.5" />
                <span>{effectiveFurn ? furnType : "Furn Off"}</span>
              </button>
            )}
            <select
              value={intentBadge ?? "auto"}
              onChange={(e) => {
                const val = e.target.value;
                if (val === "auto") {
                  onIntentBadgeChange(null);
                } else {
                  const next = val as IntentBadgeOverride;
                  const resolved = next === "off" ? null : next;
                  onIntentBadgeChange(resolved === defaultIntent ? null : next);
                }
              }}
              title="Top-left OStimNet intent badge"
              className={`h-7 px-2 rounded-lg border text-[11px] font-medium outline-none cursor-pointer transition ${
                effectiveIntent
                  ? INTENT_META[effectiveIntent].pillClass
                  : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
              }`}
            >
              <option value="auto" className="bg-[#121620] text-slate-200">
                {defaultIntent
                  ? `${INTENT_META[defaultIntent].symbol} ${INTENT_META[defaultIntent].label} (Auto)`
                  : "Intent: Auto"}
              </option>
              <option value="off" className="bg-[#121620] text-slate-400">
                Intent: Off
              </option>
              <option value="romantic" className="bg-[#121620] text-rose-200">
                ♥ Romantic
              </option>
              <option value="lustful" className="bg-[#121620] text-orange-200">
                🔥 Lustful
              </option>
              <option value="platonic" className="bg-[#121620] text-emerald-200">
                🍀 Platonic
              </option>
              <option value="transactional" className="bg-[#121620] text-amber-200">
                ◈ Transactional
              </option>
              <option value="dom" className="bg-[#121620] text-purple-200">
                ♛ Dom
              </option>
              <option value="aggressive" className="bg-[#121620] text-red-200">
                ⚡ Aggressive
              </option>
            </select>
            <button
              onClick={toggleSceneMagic}
              title={
                effectiveMagic
                  ? "Bottom-left magic sparkles badge ON (stacks above Climax when both are shown) — click to hide on this scene"
                  : "Bottom-left magic sparkles badge OFF — click to stamp magic sparkles on this scene"
              }
              className={`h-7 px-2.5 rounded-lg border text-[11px] font-medium flex items-center gap-1.5 transition cursor-pointer ${
                effectiveMagic
                  ? "bg-violet-400/18 hover:bg-violet-400/28 border-violet-400/45 text-violet-200"
                  : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
              }`}
            >
              <Sparkles className="w-3.5 h-3.5" />
              <span>Magic</span>
            </button>
            <button
              onClick={toggleSceneClimax}
              title={
                effectiveClimax
                  ? "Bottom-left climax burst badge ON (auto from HKX OStimClimax) — click to hide on this scene"
                  : "Bottom-left climax burst badge OFF — click to stamp climax burst on this scene"
              }
              className={`h-7 px-2.5 rounded-lg border text-[11px] font-medium flex items-center gap-1.5 transition cursor-pointer ${
                effectiveClimax
                  ? "bg-rose-500/20 hover:bg-rose-500/30 border-rose-400/45 text-rose-200"
                  : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
              }`}
            >
              <Sun className="w-3.5 h-3.5" />
              <span>Climax</span>
            </button>
            {scene.has_pack_badge && (
              <button
                onClick={toggleScenePackBadge}
                title={
                  effectivePackBadge
                    ? `Top-right pack logo badge ON (${scene.pack_logo_key ?? scene.pack_name}) — click to hide on this scene`
                    : `Top-right pack logo badge OFF (${scene.pack_logo_key ?? scene.pack_name}) — click to show on this scene`
                }
                className={`h-7 px-2.5 rounded-lg border text-[11px] font-medium flex items-center gap-1.5 transition cursor-pointer ${
                  effectivePackBadge
                    ? "bg-sky-400/18 hover:bg-sky-400/28 border-sky-400/45 text-sky-200"
                    : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
                }`}
              >
                <Tag className="w-3.5 h-3.5" />
                <span>Pack Logo</span>
              </button>
            )}
            <select
              value={activityBadge ?? "auto"}
              onChange={(e) => {
                const val = e.target.value;
                if (val === "auto") {
                  onActivityBadgeChange(null);
                } else {
                  const next = val as ActivityBadgeOverride;
                  const resolved = next === "off" ? null : next;
                  onActivityBadgeChange(resolved === defaultActivity ? null : next);
                }
              }}
              title="Bottom-right primary explicit activity badge (V, A, DP, BJ, DT, FJ, GR, Cumshot, Vampire Bite)"
              className={`h-7 px-2 rounded-lg border text-[11px] font-medium outline-none cursor-pointer transition ${
                effectiveActivity
                  ? ACTIVITY_META[effectiveActivity].pillClass
                  : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
              }`}
            >
              <option value="auto" className="bg-[#121620] text-slate-200">
                {defaultActivity
                  ? `[${ACTIVITY_META[defaultActivity].short}] ${ACTIVITY_META[defaultActivity].label} (Auto)`
                  : "Activity: Auto"}
              </option>
              <option value="off" className="bg-[#121620] text-slate-400">
                Activity: Off
              </option>
              <option value="vaginal" className="bg-[#121620] text-pink-200">
                [V] Vaginal
              </option>
              <option value="anal" className="bg-[#121620] text-amber-200">
                [A] Anal
              </option>
              <option value="doublepen" className="bg-[#121620] text-fuchsia-200">
                [DP] Double Pen
              </option>
              <option value="blowjob" className="bg-[#121620] text-sky-200">
                [BJ] Blowjob
              </option>
              <option value="deepthroat" className="bg-[#121620] text-indigo-200">
                [DT] Deepthroat
              </option>
              <option value="footjob" className="bg-[#121620] text-lime-200">
                [FJ] Footjob
              </option>
              <option value="grinding" className="bg-[#121620] text-teal-200">
                [GR] Grinding
              </option>
              <option value="cumshot" className="bg-[#121620] text-slate-100">
                💧 Cumshot
              </option>
              <option value="vampirebite" className="bg-[#121620] text-red-200">
                🦇 Vampire Bite
              </option>
            </select>
            <select
              value={secondaryActivityBadge ?? "auto"}
              onChange={(e) => {
                const val = e.target.value;
                if (val === "auto") {
                  onSecondaryActivityBadgeChange(null);
                } else {
                  const next = val as ActivityBadgeOverride;
                  const resolved = next === "off" ? null : next;
                  onSecondaryActivityBadgeChange(
                    resolved === defaultSecondaryActivity ? null : next,
                  );
                }
              }}
              title="Upper-right stacked secondary activity badge (auto-populated when a scene has 2+ activities, e.g. Vaginal + Vampire Bite or Spitroast)"
              className={`h-7 px-2 rounded-lg border text-[11px] font-medium outline-none cursor-pointer transition ${
                effectiveSecondaryActivity
                  ? ACTIVITY_META[effectiveSecondaryActivity].pillClass
                  : "bg-[#121620] hover:bg-[#191f2d] border-white/[0.09] text-slate-400"
              }`}
            >
              <option value="auto" className="bg-[#121620] text-slate-200">
                {defaultSecondaryActivity
                  ? `+ [${ACTIVITY_META[defaultSecondaryActivity].short}] ${ACTIVITY_META[defaultSecondaryActivity].label} (Auto)`
                  : "+ 2nd: Auto"}
              </option>
              <option value="off" className="bg-[#121620] text-slate-400">
                + 2nd: Off
              </option>
              <option value="vaginal" className="bg-[#121620] text-pink-200">
                [V] Vaginal
              </option>
              <option value="anal" className="bg-[#121620] text-amber-200">
                [A] Anal
              </option>
              <option value="doublepen" className="bg-[#121620] text-fuchsia-200">
                [DP] Double Pen
              </option>
              <option value="blowjob" className="bg-[#121620] text-sky-200">
                [BJ] Blowjob
              </option>
              <option value="deepthroat" className="bg-[#121620] text-indigo-200">
                [DT] Deepthroat
              </option>
              <option value="footjob" className="bg-[#121620] text-lime-200">
                [FJ] Footjob
              </option>
              <option value="grinding" className="bg-[#121620] text-teal-200">
                [GR] Grinding
              </option>
              <option value="cumshot" className="bg-[#121620] text-slate-100">
                💧 Cumshot
              </option>
              <option value="vampirebite" className="bg-[#121620] text-red-200">
                🦇 Vampire Bite
              </option>
            </select>
          </div>

          {/* Per-AnimObject Render Checkboxes */}
          {propCount > 0 && (
            <div className="mt-1.5 w-full flex items-center justify-center gap-1.5 flex-wrap">
              <span className="text-[10px] uppercase tracking-wider text-slate-500 font-semibold">
                AnimObjects:
              </span>
              {scene.anim_object_names.map((edid) => {
                const checked =
                  effectiveProps && !hiddenPropSet.has(edid.toLowerCase());
                return (
                  <label
                    key={edid}
                    title={
                      checked
                        ? `Uncheck to disable '${edid}' from rendering in this scene`
                        : `Check to include '${edid}' in 3D preview & forged icons`
                    }
                    className={`h-6 px-2 rounded-md border text-[10.5px] font-mono flex items-center gap-1.5 cursor-pointer select-none transition ${
                      checked
                        ? "bg-amber-400/14 hover:bg-amber-400/22 border-amber-400/35 text-amber-200"
                        : "bg-[#11141d] hover:bg-[#191f2d] border-white/[0.08] text-slate-500 line-through"
                    }`}
                  >
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => onToggleAnimObject(edid)}
                      className="accent-amber-400 w-3 h-3 rounded cursor-pointer"
                    />
                    <span>{edid}</span>
                  </label>
                );
              })}
            </div>
          )}
        </div>

        {/* Media-Style Playback & Frame Timeline Card */}
        <div className="w-full max-w-[680px] rounded-2xl bg-[#121620] border border-white/[0.07] p-3.5 space-y-3 shadow-sm">
          <div className="flex items-center gap-2.5">
            <button
              onClick={onTogglePlay}
              title="Play / Pause animation preview (Space)"
              className={`h-8 w-8 rounded-lg flex items-center justify-center transition cursor-pointer shrink-0 ${
                isPlaying
                  ? "bg-amber-400 text-[#101318] shadow-[0_0_14px_rgba(234,179,72,0.35)]"
                  : "bg-white/[0.08] hover:bg-white/[0.14] text-white"
              }`}
            >
              {isPlaying ? (
                <Pause className="w-3.5 h-3.5 fill-current" />
              ) : (
                <Play className="w-3.5 h-3.5 fill-current ml-0.5" />
              )}
            </button>

            <button
              onClick={() => onTimeChange((timeNorm + 0.95) % 1.0)}
              title="Step backward 5% ([)"
              className="h-7 w-7 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] text-slate-300 flex items-center justify-center transition cursor-pointer shrink-0"
            >
              <SkipBack className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={() => onTimeChange((timeNorm + 0.05) % 1.0)}
              title="Step forward 5% (])"
              className="h-7 w-7 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] text-slate-300 flex items-center justify-center transition cursor-pointer shrink-0"
            >
              <SkipForward className="w-3.5 h-3.5" />
            </button>

            {/* Frame Scrubber */}
            <div className="flex-1 flex flex-col gap-1 px-1">
              <input
                type="range"
                min={0}
                max={1}
                step={0.005}
                value={timeNorm}
                onPointerDown={() => setIsScrubbing(true)}
                onPointerUp={() => setIsScrubbing(false)}
                onPointerCancel={() => setIsScrubbing(false)}
                onBlur={() => setIsScrubbing(false)}
                onChange={(e) => onTimeChange(parseFloat(e.target.value))}
                className="studio-slider w-full"
              />
              <div className="flex justify-between text-[9.5px] font-mono text-slate-500 px-0.5">
                <span>0%</span>
                <span>25%</span>
                <span>50%</span>
                <span>75%</span>
                <span>100%</span>
              </div>
            </div>

            {/* Timecode Readout */}
            <div className="text-right shrink-0 pl-1">
              <div className="text-xs font-mono font-semibold text-amber-300 tabular-nums">
                {(timeNorm * 100).toFixed(0)}%
              </div>
              <div className="text-[10px] font-mono text-slate-400 tabular-nums">
                {(timeNorm * duration).toFixed(2)}s / {duration.toFixed(2)}s
              </div>
            </div>

            <button
              onClick={() => onTimeChange(defaultTime)}
              title={`Reset to default frame (${(defaultTime * 100).toFixed(0)}%)`}
              className="h-7 px-2 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.06] text-[10.5px] text-slate-300 transition cursor-pointer shrink-0"
            >
              Default
            </button>
          </div>

          {/* Fine-Tuning Sliders: Azimuth, Elevation, Zoom, Pan X, Pan Y, sosBend */}
          <div className="pt-2.5 border-t border-white/[0.06] grid grid-cols-2 md:grid-cols-3 gap-x-3.5 gap-y-2.5">
            {/* Azimuth */}
            <div className="space-y-1">
              <div className="flex justify-between text-[10.5px]">
                <span className="text-slate-400">Azimuth</span>
                <span className="font-mono text-slate-200 tabular-nums">
                  {displayCam.azimuth_deg.toFixed(0)}°
                </span>
              </div>
              <input
                type="range"
                min={-180}
                max={180}
                step={1}
                value={displayCam.azimuth_deg}
                onChange={(e) =>
                  onCameraChange({
                    azimuth_deg: parseFloat(e.target.value),
                    elevation_deg: displayCam.elevation_deg,
                    zoom: displayCam.zoom,
                    pan_x: displayCam.pan_x ?? 0,
                    pan_y: displayCam.pan_y ?? 0,
                    auto_frame: isAutoFrameActive,
                  })
                }
                className="studio-slider w-full"
              />
            </div>

            {/* Elevation */}
            <div className="space-y-1">
              <div className="flex justify-between text-[10.5px]">
                <span className="text-slate-400">Elevation</span>
                <span className="font-mono text-slate-200 tabular-nums">
                  {displayCam.elevation_deg.toFixed(0)}°
                </span>
              </div>
              <input
                type="range"
                min={-65}
                max={75}
                step={1}
                value={displayCam.elevation_deg}
                onChange={(e) =>
                  onCameraChange({
                    azimuth_deg: displayCam.azimuth_deg,
                    elevation_deg: parseFloat(e.target.value),
                    zoom: displayCam.zoom,
                    pan_x: displayCam.pan_x ?? 0,
                    pan_y: displayCam.pan_y ?? 0,
                    auto_frame: isAutoFrameActive,
                  })
                }
                className="studio-slider w-full"
              />
            </div>

            {/* Zoom */}
            <div className="space-y-1">
              <div className="flex justify-between text-[10.5px]">
                <span className="text-slate-400">Zoom</span>
                <button
                  onClick={() => {
                    if (camera && !camera.auto_frame) {
                      onCameraChange({
                        azimuth_deg: displayCam.azimuth_deg,
                        elevation_deg: displayCam.elevation_deg,
                        zoom: 1.0,
                        pan_x: 0,
                        pan_y: 0,
                        auto_frame: true,
                      });
                    }
                  }}
                  title={
                    isAutoFrameActive
                      ? "Auto Framing active (scroll or drag slider to lock custom zoom)"
                      : "Click to reset Zoom & Pan back to Auto Framing while keeping orbit angle"
                  }
                  className={`font-mono tabular-nums ${
                    isAutoFrameActive
                      ? "text-sky-300 cursor-default"
                      : "text-amber-300 hover:underline cursor-pointer"
                  }`}
                >
                  {displayCam.zoom.toFixed(2)}×
                  {isAutoFrameActive ? " (auto)" : ""}
                </button>
              </div>
              <input
                type="range"
                min={0.45}
                max={2.2}
                step={0.02}
                value={displayCam.zoom}
                onChange={(e) =>
                  onCameraChange({
                    azimuth_deg: displayCam.azimuth_deg,
                    elevation_deg: displayCam.elevation_deg,
                    zoom: parseFloat(e.target.value),
                    pan_x: displayCam.pan_x ?? 0,
                    pan_y: displayCam.pan_y ?? 0,
                    auto_frame: false,
                  })
                }
                className="studio-slider w-full"
              />
            </div>

            {/* Pan X (Left / Right) */}
            <div className="space-y-1">
              <div className="flex justify-between text-[10.5px]">
                <span className="text-slate-400">Pan X</span>
                <button
                  onClick={() =>
                    onCameraChange({
                      azimuth_deg: displayCam.azimuth_deg,
                      elevation_deg: displayCam.elevation_deg,
                      zoom: displayCam.zoom,
                      pan_x: 0,
                      pan_y: displayCam.pan_y ?? 0,
                      auto_frame: false,
                    })
                  }
                  title="Click to recenter horizontal pan (A / D)"
                  className="font-mono text-slate-200 hover:text-amber-300 tabular-nums cursor-pointer"
                >
                  {(displayCam.pan_x ?? 0) >= 0 ? "+" : ""}
                  {((displayCam.pan_x ?? 0) * 100).toFixed(0)}%
                </button>
              </div>
              <input
                type="range"
                min={-1.0}
                max={1.0}
                step={0.01}
                value={displayCam.pan_x ?? 0}
                onChange={(e) =>
                  onCameraChange({
                    azimuth_deg: displayCam.azimuth_deg,
                    elevation_deg: displayCam.elevation_deg,
                    zoom: displayCam.zoom,
                    pan_x: parseFloat(e.target.value),
                    pan_y: displayCam.pan_y ?? 0,
                    auto_frame: false,
                  })
                }
                className="studio-slider w-full"
              />
            </div>

            {/* Pan Y (Up / Down) */}
            <div className="space-y-1">
              <div className="flex justify-between text-[10.5px]">
                <span className="text-slate-400">Pan Y</span>
                <button
                  onClick={() =>
                    onCameraChange({
                      azimuth_deg: displayCam.azimuth_deg,
                      elevation_deg: displayCam.elevation_deg,
                      zoom: displayCam.zoom,
                      pan_x: displayCam.pan_x ?? 0,
                      pan_y: 0,
                      auto_frame: false,
                    })
                  }
                  title="Click to recenter vertical pan (W / S)"
                  className="font-mono text-slate-200 hover:text-amber-300 tabular-nums cursor-pointer"
                >
                  {(displayCam.pan_y ?? 0) >= 0 ? "+" : ""}
                  {((displayCam.pan_y ?? 0) * 100).toFixed(0)}%
                </button>
              </div>
              <input
                type="range"
                min={-1.0}
                max={1.0}
                step={0.01}
                value={displayCam.pan_y ?? 0}
                onChange={(e) =>
                  onCameraChange({
                    azimuth_deg: displayCam.azimuth_deg,
                    elevation_deg: displayCam.elevation_deg,
                    zoom: displayCam.zoom,
                    pan_x: displayCam.pan_x ?? 0,
                    pan_y: parseFloat(e.target.value),
                    auto_frame: false,
                  })
                }
                className="studio-slider w-full"
              />
            </div>

            {/* Per-actor sosBend slider(s) */}
            {maleActors.length === 0 ? (
              <div className="space-y-1 opacity-40">
                <div className="flex justify-between text-[10.5px]">
                  <span className="text-slate-400">sosBend</span>
                  <span className="font-mono text-slate-400 tabular-nums">—</span>
                </div>
                <input
                  type="range"
                  min={-10}
                  max={10}
                  step={1}
                  disabled
                  value={0}
                  readOnly
                  className="studio-slider w-full"
                />
              </div>
            ) : (
              maleActors.map((m) => (
                <div
                  key={m.actorIdx}
                  className={`space-y-1 transition-opacity ${!effectiveSchlong ? "opacity-40" : ""}`}
                >
                  <div className="flex justify-between text-[10.5px] items-center gap-1">
                    <span
                      title={`Actor ${m.actorIdx + 1} (Male ${m.maleRank + 1}) schlong bend`}
                      className="text-slate-400 flex items-center gap-1.5"
                    >
                      {maleActors.length > 1 && (
                        <span
                          className="w-2 h-2 rounded-full inline-block shrink-0"
                          style={{ backgroundColor: m.color.dot }}
                        />
                      )}
                      <span>
                        {maleActors.length > 1
                          ? `M${m.maleRank + 1} sosBend`
                          : "sosBend"}
                      </span>
                    </span>
                    <button
                      onClick={() => onActorSosBendChange(m.actorIdx, null)}
                      disabled={!effectiveSchlong}
                      title={`Click to reset Actor ${m.actorIdx + 1} to scene JSON default (${m.defaultBend >= 0 ? `+${m.defaultBend}` : m.defaultBend})`}
                      className={`font-mono ${m.color.text} hover:underline tabular-nums cursor-pointer disabled:cursor-not-allowed`}
                    >
                      {!effectiveSchlong
                        ? "hidden"
                        : m.customBend !== undefined
                          ? `${m.customBend >= 0 ? "+" : ""}${m.customBend} (custom)`
                          : `${m.defaultBend >= 0 ? "+" : ""}${m.defaultBend} (JSON)`}
                    </button>
                  </div>
                  <input
                    type="range"
                    min={-10}
                    max={10}
                    step={1}
                    disabled={!effectiveSchlong}
                    value={m.effectiveBend}
                    onChange={(e) => {
                      const val = parseInt(e.target.value, 10);
                      onActorSosBendChange(
                        m.actorIdx,
                        val === m.defaultBend ? null : val,
                      );
                    }}
                    className="studio-slider w-full"
                  />
                </div>
              ))
            )}
          </div>

          {/* Override Persistence Row */}
          <div className="pt-2 border-t border-white/[0.05] flex items-center justify-between gap-2 flex-wrap">
            <div className="text-[11px] text-slate-400 flex items-center gap-1.5">
              <BookmarkCheck className="w-3.5 h-3.5 text-amber-400/80" />
              <span>
                Overrides auto-save when forging and persist across batch runs.
              </span>
            </div>
            <div className="flex items-center gap-1.5 flex-wrap">
              <button
                onClick={handleCopyClick}
                title="Copy camera (orbit/zoom/pan), frame time, sosBend, props, furniture, magic, intent & activity (Ctrl+C)"
                className="h-7 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.11] border border-white/[0.08] text-[11px] font-medium text-slate-200 flex items-center gap-1.5 transition cursor-pointer"
              >
                {justCopied ? (
                  <Check className="w-3 h-3 text-emerald-400" />
                ) : (
                  <Copy className="w-3 h-3 text-sky-300" />
                )}
                <span>{justCopied ? "Copied" : "Copy"}</span>
              </button>
              <button
                onClick={onPasteSettings}
                disabled={!copiedSourceLabel}
                title={
                  copiedSourceLabel
                    ? `Paste settings copied from '${copiedSourceLabel}' (Ctrl+V)`
                    : "Copy a scene's settings first (Ctrl+C)"
                }
                className={`h-7 px-2.5 rounded-lg border text-[11px] font-medium flex items-center gap-1.5 transition ${
                  copiedSourceLabel
                    ? "bg-sky-500/15 hover:bg-sky-500/25 border-sky-400/35 text-sky-200 cursor-pointer"
                    : "bg-white/[0.03] border-white/[0.06] text-slate-500 cursor-not-allowed opacity-55"
                }`}
              >
                <ClipboardPaste className="w-3 h-3" />
                <span>Paste</span>
              </button>
              <button
                onClick={onSaveOverride}
                className="h-7 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-[11px] font-medium text-slate-200 flex items-center gap-1.5 transition cursor-pointer"
              >
                <Save className="w-3 h-3 text-amber-300" />
                <span>Save Override</span>
              </button>
              {camera && (
                <button
                  onClick={() => onCameraChange(null)}
                  title="Reset ONLY camera to Auto Camera (keeps sosBend, AnimObjects & badges)"
                  className="h-7 px-2.5 rounded-lg bg-sky-500/12 hover:bg-sky-500/22 border border-sky-400/30 text-[11px] text-sky-200 flex items-center gap-1 transition cursor-pointer"
                >
                  <RotateCcw className="w-3 h-3" />
                  <span>Auto Cam</span>
                </button>
              )}
              {(hasOverride || customParts.length > 0) && (
                <button
                  onClick={onResetOverride}
                  title="Reset camera, frame time, sosBend, AnimObjects & badges to defaults"
                  className="h-7 px-2.5 rounded-lg bg-white/[0.04] hover:bg-red-500/15 border border-white/[0.06] hover:border-red-400/30 text-[11px] text-slate-300 hover:text-red-200 flex items-center gap-1 transition cursor-pointer"
                >
                  <RotateCcw className="w-3 h-3" />
                  <span>Reset All</span>
                </button>
              )}
            </div>
          </div>
        </div>

        {/* Batch Forge Quick Strip */}
        <div className="w-full max-w-[680px] rounded-xl bg-[#10131b] border border-white/[0.06] px-3.5 py-2.5 flex items-center justify-between gap-2 flex-wrap">
          <div className="flex items-center gap-1.5 text-[11px] text-slate-400">
            <FolderKanban className="w-3.5 h-3.5 text-slate-500" />
            <span className="font-medium text-slate-300">Batch Forge:</span>
          </div>
          <div className="flex items-center gap-1.5 flex-wrap">
            <button
              onClick={onForgeFolder}
              disabled={!engineOk || folderSceneCount === 0}
              title={`Forge all ${folderSceneCount} scenes in ${folderLabel}`}
              className="h-7 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.07] text-[11px] font-medium text-slate-200 flex items-center gap-1.5 transition cursor-pointer disabled:opacity-40"
            >
              <Hammer className="w-3 h-3 text-amber-400" />
              <span>This Folder ({folderSceneCount})</span>
            </button>
            <button
              onClick={onForgePack}
              disabled={!engineOk || packSceneCount === 0}
              className="h-7 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.07] text-[11px] font-medium text-slate-200 flex items-center gap-1.5 transition cursor-pointer disabled:opacity-40"
            >
              <span>Pack ({packSceneCount})</span>
            </button>
            <button
              onClick={onForgeAllLibrary}
              disabled={!engineOk || librarySceneCount === 0}
              title={`Forge all ${librarySceneCount} visible scenes across every loaded pack`}
              className="h-7 px-2.5 rounded-lg bg-amber-400/15 hover:bg-amber-400/25 border border-amber-400/35 text-[11px] font-medium text-amber-200 flex items-center gap-1.5 transition cursor-pointer disabled:opacity-40"
            >
              <Hammer className="w-3 h-3 text-amber-300" />
              <span>All Library ({librarySceneCount})</span>
            </button>
            <button
              onClick={onForgeAllMissing}
              disabled={!engineOk || missingVisibleCount === 0}
              className="h-7 px-2.5 rounded-lg bg-emerald-500/12 hover:bg-emerald-500/22 border border-emerald-400/30 text-[11px] font-medium text-emerald-200 flex items-center gap-1.5 transition cursor-pointer disabled:opacity-40"
            >
              <span>All Missing ({missingVisibleCount})</span>
            </button>
            <button
              onClick={onOpenFolderGrid}
              className="h-7 px-2.5 rounded-lg bg-sky-500/12 hover:bg-sky-500/22 border border-sky-400/25 text-[11px] font-medium text-sky-200 flex items-center gap-1.5 transition cursor-pointer"
            >
              <Grid2x2 className="w-3 h-3" />
              <span>Contact Grid</span>
            </button>
          </div>
        </div>
      </div>
    </main>
  );
}
