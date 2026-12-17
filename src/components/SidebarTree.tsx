import { useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Folder,
  FolderOpen,
  Grid2x2,
  Hammer,
  Layers,
  Package,
  Search,
  SlidersHorizontal,
  Sparkles,
  Star,
  X,
} from "lucide-react";
import {
  getSceneOverride,
  type CenterViewMode,
  type FolderNodeDto,
  type LibraryDto,
  type MeshTheme,
  type Mo2ModFilter,
  type OverrideStore,
  type PackDto,
  type SceneDto,
  type StatusFilter,
} from "../types";

export interface SelectedFolderScope {
  packIdx: number;
  relPath: string;
  label: string;
}

interface SidebarTreeProps {
  library: LibraryDto;
  overrides: OverrideStore;
  selectedThemes: MeshTheme[];
  selectedCustomStyles: string[];
  selectedSceneIdx: number | null;
  selectedFolder: SelectedFolderScope | null;
  viewMode: CenterViewMode;
  firstScenesOnly: boolean;
  statusFilter: StatusFilter;
  searchQuery: string;
  visibleSceneSet: Set<number>;
  visibleCount: number;
  forgeableVisibleCount: number;
  missingVisibleCount: number;
  engineOk: boolean;
  scanning: boolean;
  onViewModeChange: (mode: CenterViewMode) => void;
  onFirstScenesOnlyChange: (v: boolean) => void;
  onMo2FilterChange: (filter: Mo2ModFilter) => void;
  onMo2ProfileChange: (profile: string) => void;
  onStatusFilterChange: (f: StatusFilter) => void;
  onSearchChange: (q: string) => void;
  onSelectScene: (idx: number) => void;
  onSelectFolder: (scope: SelectedFolderScope, openGrid: boolean) => void;
  onForgeFolder: (label: string, sceneIndices: number[]) => void;
  onForgeAllLibrary: () => void;
  onForgeAllMissing: () => void;
}

function collectFolderScenes(node: FolderNodeDto, out: number[]) {
  for (const idx of node.scene_indices) out.push(idx);
  for (const sub of node.subfolders) collectFolderScenes(sub, out);
}

export function SidebarTree({
  library,
  overrides,
  selectedThemes,
  selectedCustomStyles,
  selectedSceneIdx,
  selectedFolder,
  viewMode,
  firstScenesOnly,
  statusFilter,
  searchQuery,
  visibleSceneSet,
  visibleCount,
  forgeableVisibleCount,
  missingVisibleCount,
  engineOk,
  scanning,
  onViewModeChange,
  onFirstScenesOnlyChange,
  onMo2FilterChange,
  onMo2ProfileChange,
  onStatusFilterChange,
  onSearchChange,
  onSelectScene,
  onSelectFolder,
  onForgeFolder,
  onForgeAllLibrary,
  onForgeAllMissing,
}: SidebarTreeProps) {
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const treeScrollRef = useRef<HTMLDivElement | null>(null);
  const selectedRowRef = useRef<HTMLButtonElement | null>(null);
  const hasSearch = searchQuery.trim().length > 0;

  // Auto-expand ancestor folders and scroll the active scene row into view whenever a scene is opened
  useEffect(() => {
    if (selectedSceneIdx === null || viewMode !== "studio") return;
    const scene = library.scenes[selectedSceneIdx];
    if (!scene) return;

    const neededIds: string[] = [`p:${scene.pack_index}`];
    if (scene.rel_dir) {
      let acc = "";
      for (const part of scene.rel_dir.split("/").filter(Boolean)) {
        acc = acc ? `${acc}/${part}` : part;
        neededIds.push(`f:${scene.pack_index}:${acc}`);
      }
    }

    setExpanded((prev) => {
      if (neededIds.every((id) => prev[id] === true)) return prev;
      const next = { ...prev };
      for (const id of neededIds) next[id] = true;
      return next;
    });

    // Wait two frames so newly expanded folders mount before scrolling the selected row into view
    let raf1 = 0;
    let raf2 = 0;
    raf1 = window.requestAnimationFrame(() => {
      raf2 = window.requestAnimationFrame(() => {
        const row = selectedRowRef.current;
        const container = treeScrollRef.current;
        if (!row || !container) return;
        const cRect = container.getBoundingClientRect();
        const rRect = row.getBoundingClientRect();
        const pad = 28;
        const outOfView =
          rRect.top < cRect.top + pad || rRect.bottom > cRect.bottom - pad;
        if (outOfView) {
          row.scrollIntoView({ block: "center", behavior: "smooth" });
        }
      });
    });

    return () => {
      window.cancelAnimationFrame(raf1);
      window.cancelAnimationFrame(raf2);
    };
  }, [selectedSceneIdx, viewMode, hasSearch, library.scenes.length]);

  const toggleNode = (id: string, defaultOpen: boolean) => {
    setExpanded((prev) => ({ ...prev, [id]: !(prev[id] ?? defaultOpen) }));
  };

  const isExpanded = (id: string, defaultOpen: boolean) => {
    if (searchQuery.trim().length > 0) return true;
    return expanded[id] ?? defaultOpen;
  };

  const totalSelectedStyles = selectedThemes.length + selectedCustomStyles.length;

  const getForgeState = (scene: SceneDto): "all" | "partial" | "none" => {
    if (totalSelectedStyles === 0) return "none";
    const forgedCustom = scene.forged_custom_styles ?? [];
    const hits =
      selectedThemes.filter((t) => scene.forged_themes.includes(t)).length +
      selectedCustomStyles.filter((cid) => forgedCustom.includes(cid)).length;
    if (hits === totalSelectedStyles) return "all";
    if (hits > 0) return "partial";
    return "none";
  };

  const countNodeStats = useMemo(() => {
    const cache = new Map<
      string,
      { visible: number[]; forged: number }
    >();
    const compute = (packIdx: number, node: FolderNodeDto) => {
      const key = `${packIdx}:${node.rel_path}`;
      const existing = cache.get(key);
      if (existing) return existing;
      const all: number[] = [];
      collectFolderScenes(node, all);
      const visible = all.filter((i) => visibleSceneSet.has(i));
      let forged = 0;
      for (const idx of visible) {
        const sc = library.scenes[idx];
        if (
          sc &&
          totalSelectedStyles > 0 &&
          selectedThemes.every((t) => sc.forged_themes.includes(t)) &&
          selectedCustomStyles.every((cid) =>
            (sc.forged_custom_styles ?? []).includes(cid),
          )
        ) {
          forged++;
        }
      }
      const res = { visible, forged };
      cache.set(key, res);
      return res;
    };
    return compute;
  }, [
    library,
    visibleSceneSet,
    selectedThemes,
    selectedCustomStyles,
    totalSelectedStyles,
  ]);

  const renderSceneRow = (sceneIdx: number, depth: number) => {
    const scene = library.scenes[sceneIdx];
    if (!scene || !visibleSceneSet.has(sceneIdx)) return null;
    const isSelected = selectedSceneIdx === sceneIdx && viewMode === "studio";
    const forgeState = getForgeState(scene);
    const hasCustom = Boolean(getSceneOverride(overrides, scene));

    return (
      <button
        key={scene.key}
        ref={isSelected ? selectedRowRef : undefined}
        onClick={() => onSelectScene(sceneIdx)}
        style={{ paddingLeft: `${12 + depth * 14}px` }}
        className={`w-full pr-2.5 py-1.5 flex items-center gap-2 text-left transition cursor-pointer group border-l-2 ${
          isSelected
            ? "bg-amber-400/[0.11] border-amber-400 text-white"
            : "border-transparent hover:bg-white/[0.04] text-slate-300 hover:text-white"
        }`}
      >
        {/* Forge Status Dot */}
        <span
          title={
            !scene.has_all_hkx
              ? "Missing .hkx animation file"
              : forgeState === "all"
                ? "Forged for all selected styles"
                : forgeState === "partial"
                  ? "Forged for some selected styles"
                  : "Not forged yet"
          }
          className={`w-2 h-2 rounded-full shrink-0 ${
            !scene.has_all_hkx
              ? "bg-red-400/80"
              : forgeState === "all"
                ? "bg-emerald-400 shadow-[0_0_6px_rgba(52,211,153,0.6)]"
                : forgeState === "partial"
                  ? "bg-amber-400"
                  : "bg-slate-600/80"
          }`}
        />

        {/* Name */}
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span className="truncate text-[12px] font-medium leading-snug">
              {scene.display_name || scene.stem}
            </span>
            {hasCustom && (
              <Star className="w-3 h-3 text-amber-400 fill-amber-400 shrink-0" />
            )}
          </div>
          {scene.display_name &&
            scene.display_name.toLowerCase() !== scene.stem.toLowerCase() && (
              <div className="truncate text-[10px] font-mono text-slate-500 leading-tight">
                {scene.stem}
              </div>
            )}
        </div>

        {/* Hub Indicator + Actor Sex Pill */}
        {scene.is_hub && (
          <span
            title="OStim navigation hub (protected during JSON icon updates & .dds copying)"
            className="shrink-0 text-[9px] font-mono px-1 py-0.5 rounded bg-slate-700/60 text-slate-400 border border-white/[0.06]"
          >
            HUB
          </span>
        )}
        <span className="shrink-0 text-[10px] font-mono px-1.5 py-0.5 rounded bg-white/[0.05] text-slate-400 border border-white/[0.06]">
          {scene.actor_summary}
        </span>
      </button>
    );
  };

  const renderFolderNode = (
    pack: PackDto,
    packIdx: number,
    node: FolderNodeDto,
    depth: number,
  ) => {
    const stats = countNodeStats(packIdx, node);
    if (stats.visible.length === 0) return null;

    const nodeId = `f:${packIdx}:${node.rel_path}`;
    const open = isExpanded(nodeId, depth <= 1);
    const isFolderActive =
      selectedFolder?.packIdx === packIdx &&
      selectedFolder?.relPath === node.rel_path;
    const scopeLabel = `${pack.name} / ${node.rel_path}`;

    return (
      <div key={nodeId}>
        <div
          style={{ paddingLeft: `${8 + depth * 14}px` }}
          className={`group flex items-center gap-1.5 pr-2 py-1.5 cursor-pointer select-none transition ${
            isFolderActive && viewMode === "grid"
              ? "bg-sky-400/[0.12] text-sky-100"
              : "hover:bg-white/[0.04] text-slate-300"
          }`}
          onClick={() => {
            toggleNode(nodeId, depth <= 1);
            onSelectFolder(
              { packIdx, relPath: node.rel_path, label: scopeLabel },
              false,
            );
          }}
        >
          {open ? (
            <ChevronDown className="w-3.5 h-3.5 text-slate-500 shrink-0" />
          ) : (
            <ChevronRight className="w-3.5 h-3.5 text-slate-500 shrink-0" />
          )}
          {open ? (
            <FolderOpen className="w-3.5 h-3.5 text-amber-400/85 shrink-0" />
          ) : (
            <Folder className="w-3.5 h-3.5 text-amber-400/65 shrink-0" />
          )}
          <span className="truncate text-[12px] font-medium flex-1">
            {node.name}
          </span>

          {/* Quick hover actions */}
          <div className="hidden group-hover:flex items-center gap-1 shrink-0">
            <button
              title="View folder as Contact Sheet Grid"
              onClick={(e) => {
                e.stopPropagation();
                onSelectFolder(
                  { packIdx, relPath: node.rel_path, label: scopeLabel },
                  true,
                );
              }}
              className="p-1 rounded bg-white/[0.07] hover:bg-sky-400/25 text-slate-300 hover:text-sky-200 transition cursor-pointer"
            >
              <Grid2x2 className="w-3 h-3" />
            </button>
            <button
              title={`Forge all ${stats.visible.length} scenes in '${node.name}'`}
              onClick={(e) => {
                e.stopPropagation();
                onForgeFolder(scopeLabel, stats.visible);
              }}
              className="p-1 rounded bg-white/[0.07] hover:bg-amber-400/25 text-slate-300 hover:text-amber-200 transition cursor-pointer"
            >
              <Hammer className="w-3 h-3" />
            </button>
          </div>

          <span className="text-[10px] font-mono text-slate-500 group-hover:hidden shrink-0 tabular-nums">
            {stats.forged}/{stats.visible.length}
          </span>
        </div>

        {open && (
          <div>
            {node.subfolders.map((sub) =>
              renderFolderNode(pack, packIdx, sub, depth + 1),
            )}
            {node.scene_indices.map((si) => renderSceneRow(si, depth + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <aside className="w-[316px] shrink-0 bg-[#11141c] border-r border-white/[0.07] flex flex-col min-h-0 select-none">
      {/* Mode Switch + Counter */}
      <div className="p-3 pb-2.5 border-b border-white/[0.06] space-y-2.5">
        <div className="flex items-center justify-between gap-2">
          <div className="flex-1 grid grid-cols-2 p-0.5 rounded-lg bg-[#0a0c11] border border-white/[0.06]">
            <button
              onClick={() => onViewModeChange("studio")}
              className={`h-7 rounded-md text-[11.5px] font-medium flex items-center justify-center gap-1.5 transition cursor-pointer ${
                viewMode === "studio"
                  ? "bg-white/[0.11] text-white shadow-sm"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              <span>Scene Studio</span>
            </button>
            <button
              onClick={() => onViewModeChange("grid")}
              className={`h-7 rounded-md text-[11.5px] font-medium flex items-center justify-center gap-1.5 transition cursor-pointer ${
                viewMode === "grid"
                  ? "bg-white/[0.11] text-white shadow-sm"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              <Grid2x2 className="w-3.5 h-3.5" />
              <span>Contact Grid</span>
            </button>
          </div>
        </div>

        {/* Search */}
        <div className="relative">
          <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => onSearchChange(e.target.value)}
            placeholder="Search scene, folder, tag, MF..."
            className="w-full h-8 pl-8 pr-7 rounded-lg bg-[#0b0d13] border border-white/[0.08] focus:border-amber-400/50 text-xs text-slate-100 placeholder:text-slate-500 outline-none transition"
          />
          {searchQuery && (
            <button
              onClick={() => onSearchChange("")}
              className="absolute right-2 top-1/2 -translate-y-1/2 text-slate-500 hover:text-slate-200 cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {/* MO2 Profile & Enabled/Disabled Mod Filter (auto-shown when scan root is an MO2 mods/ folder) */}
        {library.mo2 && (
          <div className="rounded-lg bg-[#0a0d14] border border-emerald-400/20 p-2 space-y-1.5">
            <div className="flex items-center gap-1.5 min-w-0">
              <Layers className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
              <span
                title={`MO2 instance: ${library.mo2.instance_dir}`}
                className="text-[10px] uppercase tracking-wider font-semibold text-emerald-300/90 shrink-0"
              >
                MO2
              </span>
              <select
                value={library.mo2.active_profile}
                disabled={scanning}
                onChange={(e) => onMo2ProfileChange(e.target.value)}
                title={`MO2 Profile (${library.mo2.instance_dir})`}
                className="flex-1 min-w-0 h-6 px-1.5 rounded bg-[#121622] border border-white/[0.09] text-[11px] text-slate-200 outline-none focus:border-emerald-400/50 cursor-pointer disabled:opacity-50"
              >
                {library.mo2.available_profiles.map((prof) => (
                  <option key={prof} value={prof}>
                    {prof}
                    {library.mo2?.ini_selected_profile === prof
                      ? " (active)"
                      : ""}
                  </option>
                ))}
              </select>
            </div>
            <div className="grid grid-cols-3 gap-1">
              {(
                [
                  [
                    "enabled_only",
                    `Enabled (${library.mo2.enabled_pack_count})`,
                    "bg-emerald-500/20 border-emerald-400/45 text-emerald-200",
                  ],
                  [
                    "disabled_only",
                    `Disabled (${library.mo2.disabled_pack_count})`,
                    "bg-rose-500/18 border-rose-400/40 text-rose-200",
                  ],
                  [
                    "all",
                    `All (${library.mo2.total_pack_count})`,
                    "bg-amber-400/18 border-amber-400/40 text-amber-200",
                  ],
                ] as const
              ).map(([id, label, activeClass]) => (
                <button
                  key={id}
                  type="button"
                  disabled={scanning}
                  onClick={() => onMo2FilterChange(id)}
                  className={`py-1 px-1 rounded-md text-[10px] font-medium transition cursor-pointer border truncate disabled:opacity-50 ${
                    library.mo2?.filter === id
                      ? activeClass
                      : "bg-transparent border-white/[0.06] text-slate-400 hover:text-slate-200 hover:bg-white/[0.04]"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        )}

        {/* Global Scope: All vs First Only (persisted — controls folders, batch, JSON updates & .dds copy) */}
        <div className="flex items-center justify-between gap-2">
          <div className="inline-flex p-0.5 rounded-lg bg-[#0a0c11] border border-white/[0.06]">
            <button
              onClick={() => onFirstScenesOnlyChange(false)}
              title="Global scope: show, forge, update JSONs & copy .dds icons for ALL animations (recommended for non-Next/Prev packs)"
              className={`px-2 py-1 rounded-md text-[11px] font-medium transition cursor-pointer ${
                !firstScenesOnly
                  ? "bg-amber-400/20 text-amber-200"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              All ({library.scenes.length})
            </button>
            <button
              onClick={() => onFirstScenesOnlyChange(true)}
              title="Global scope: show, forge, update JSONs & copy .dds icons for Stage-1 / origin animations only (for Next/Prev packs)"
              className={`px-2 py-1 rounded-md text-[11px] font-medium transition cursor-pointer ${
                firstScenesOnly
                  ? "bg-amber-400/20 text-amber-200"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              First Only
            </button>
          </div>
          <span className="text-[11px] font-mono text-slate-400 tabular-nums">
            {visibleCount} shown
          </span>
        </div>

        {/* Status Filter Pills */}
        <div className="grid grid-cols-4 gap-1">
          {(
            [
              ["all", "All"],
              ["missing", "Missing"],
              ["forged", "Forged"],
              ["custom", "★ Custom"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              onClick={() => onStatusFilterChange(id)}
              className={`py-1 rounded-md text-[10.5px] font-medium transition cursor-pointer border ${
                statusFilter === id
                  ? "bg-white/[0.1] border-white/[0.18] text-white"
                  : "bg-transparent border-transparent text-slate-400 hover:text-slate-200 hover:bg-white/[0.04]"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        {/* Whole-Library Batch Forge Buttons */}
        {library.packs.length > 0 && (
          <div className="grid grid-cols-2 gap-1.5 pt-0.5">
            <button
              type="button"
              onClick={onForgeAllMissing}
              disabled={!engineOk || totalSelectedStyles === 0 || missingVisibleCount === 0}
              title={`Forge all ${missingVisibleCount} missing visible scenes across every loaded pack for the selected styles`}
              className="h-7 px-2 rounded-lg bg-emerald-500/12 hover:bg-emerald-500/22 border border-emerald-400/30 text-[11px] font-medium text-emerald-200 flex items-center justify-center gap-1 transition cursor-pointer disabled:opacity-40"
            >
              <Sparkles className="w-3 h-3 shrink-0" />
              <span className="truncate">Missing ({missingVisibleCount})</span>
            </button>
            <button
              type="button"
              onClick={onForgeAllLibrary}
              disabled={!engineOk || totalSelectedStyles === 0 || forgeableVisibleCount === 0}
              title={`Forge all ${forgeableVisibleCount} visible scenes across every loaded pack for the selected styles`}
              className="h-7 px-2 rounded-lg bg-amber-400/15 hover:bg-amber-400/25 border border-amber-400/35 text-[11px] font-semibold text-amber-200 flex items-center justify-center gap-1 transition cursor-pointer disabled:opacity-40"
            >
              <Hammer className="w-3 h-3 shrink-0" />
              <span className="truncate">Forge All ({forgeableVisibleCount})</span>
            </button>
          </div>
        )}
      </div>

      {/* Scrollable Folder Hierarchy Tree */}
      <div ref={treeScrollRef} className="flex-1 overflow-y-auto py-1.5">
        {library.packs.length === 0 ? (
          <div className="px-4 py-10 text-center space-y-2.5">
            <Package className="w-8 h-8 text-slate-600 mx-auto" />
            {library.mo2 && library.mo2.total_pack_count > 0 ? (
              <>
                <div className="text-xs font-medium text-slate-300">
                  No{" "}
                  {library.mo2.filter === "enabled_only"
                    ? "enabled"
                    : "disabled"}{" "}
                  OStim packs in profile &ldquo;{library.mo2.active_profile}
                  &rdquo;
                </div>
                <p className="text-[11px] text-slate-500 leading-relaxed">
                  {library.mo2.enabled_pack_count} enabled ·{" "}
                  {library.mo2.disabled_pack_count} disabled pack(s) detected in
                  MO2.
                </p>
                <button
                  type="button"
                  onClick={() => onMo2FilterChange("all")}
                  className="px-3 py-1.5 rounded-lg bg-amber-400/15 hover:bg-amber-400/25 border border-amber-400/35 text-[11px] font-medium text-amber-200 transition cursor-pointer"
                >
                  Show All Packs ({library.mo2.total_pack_count})
                </button>
              </>
            ) : (
              <>
                <div className="text-xs font-medium text-slate-300">
                  No OStim packs detected
                </div>
                <p className="text-[11px] text-slate-500 leading-relaxed">
                  Click the folder button in the top bar and select a pack or
                  MO2 <code className="text-slate-400">mods/</code> folder
                  containing{" "}
                  <code className="text-slate-400">
                    SKSE/Plugins/OStim/scenes/
                  </code>
                  .
                </p>
              </>
            )}
          </div>
        ) : visibleCount === 0 ? (
          <div className="px-4 py-10 text-center text-xs text-slate-500">
            No scenes match the current filter.
          </div>
        ) : (
          library.packs.map((pack, packIdx) => {
            const rootStats = countNodeStats(packIdx, pack.root_folder);
            if (rootStats.visible.length === 0) return null;
            const packId = `p:${packIdx}`;
            const open = isExpanded(packId, library.packs.length <= 2 || packIdx === 0);
            const isPackActive =
              selectedFolder?.packIdx === packIdx &&
              selectedFolder?.relPath === "";

            return (
              <div key={packId} className="mb-1">
                <div
                  onClick={() => {
                    toggleNode(packId, library.packs.length <= 2 || packIdx === 0);
                    onSelectFolder(
                      { packIdx, relPath: "", label: pack.name },
                      false,
                    );
                  }}
                  className={`group flex items-center gap-1.5 px-2.5 py-2 cursor-pointer transition border-y border-transparent ${
                    isPackActive && viewMode === "grid"
                      ? "bg-sky-400/[0.12] text-white"
                      : "hover:bg-white/[0.04] text-slate-100"
                  }`}
                >
                  {open ? (
                    <ChevronDown className="w-3.5 h-3.5 text-slate-400 shrink-0" />
                  ) : (
                    <ChevronRight className="w-3.5 h-3.5 text-slate-400 shrink-0" />
                  )}
                  <Package
                    className={`w-3.5 h-3.5 shrink-0 ${
                      pack.mo2_enabled === false
                        ? "text-slate-500"
                        : "text-sky-400"
                    }`}
                  />
                  <span
                    className={`text-[12.5px] font-semibold truncate flex-1 ${
                      pack.mo2_enabled === false ? "text-slate-400" : ""
                    }`}
                  >
                    {pack.name}
                  </span>
                  {pack.mo2_enabled === false && (
                    <span
                      title={`Disabled in MO2 profile '${library.mo2?.active_profile ?? ""}'`}
                      className="shrink-0 text-[9px] font-mono px-1 py-0.5 rounded bg-rose-500/15 text-rose-300 border border-rose-400/25 group-hover:hidden"
                    >
                      OFF
                    </span>
                  )}
                  {pack.mo2_enabled === true &&
                    library.mo2?.filter === "all" && (
                      <span
                        title={`Enabled in MO2 profile '${library.mo2.active_profile}'`}
                        className="shrink-0 text-[9px] font-mono px-1 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-400/25 group-hover:hidden"
                      >
                        ON
                      </span>
                    )}

                  <div className="hidden group-hover:flex items-center gap-1 shrink-0">
                    <button
                      title="Open Pack Contact Sheet Grid"
                      onClick={(e) => {
                        e.stopPropagation();
                        onSelectFolder(
                          { packIdx, relPath: "", label: pack.name },
                          true,
                        );
                      }}
                      className="p-1 rounded bg-white/[0.08] hover:bg-sky-400/25 text-slate-200 transition cursor-pointer"
                    >
                      <Grid2x2 className="w-3 h-3" />
                    </button>
                    <button
                      title={`Forge all ${rootStats.visible.length} scenes in '${pack.name}'`}
                      onClick={(e) => {
                        e.stopPropagation();
                        onForgeFolder(pack.name, rootStats.visible);
                      }}
                      className="p-1 rounded bg-white/[0.08] hover:bg-amber-400/25 text-slate-200 transition cursor-pointer"
                    >
                      <Hammer className="w-3 h-3" />
                    </button>
                  </div>

                  <span className="text-[10.5px] font-mono text-slate-400 group-hover:hidden shrink-0 tabular-nums">
                    {rootStats.forged}/{rootStats.visible.length}
                  </span>
                </div>

                {open && (
                  <div className="pb-1">
                    {pack.root_folder.subfolders.map((sub) =>
                      renderFolderNode(pack, packIdx, sub, 1),
                    )}
                    {pack.root_folder.scene_indices.map((si) =>
                      renderSceneRow(si, 1),
                    )}
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>
    </aside>
  );
}
