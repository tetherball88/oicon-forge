import {
  FolderOpen,
  FolderOutput,
  Hammer,
  Palette,
  RefreshCw,
  Settings,
  Sparkles,
} from "lucide-react";
import {
  ALL_THEMES,
  type AppConfig,
  type MeshTheme,
} from "../types";

interface TopBarProps {
  config: AppConfig;
  engineOk: boolean;
  scanning: boolean;
  onScanFolder: () => void;
  onRescan: () => void;
  onToggleTheme: (theme: MeshTheme) => void;
  onToggleCustomStyle: (styleId: string) => void;
  onToggleAllThemes: () => void;
  onOpenCustomStyles: (editId?: string | null) => void;
  onOpenOverridesModal: () => void;
  onOpenSettings: () => void;
}

const SHORT_LABEL: Record<MeshTheme, string> = {
  Ostim: "OStim",
  Neon: "Neon",
  SkyrimGold: "Gold",
  MinimalWhite: "Minimal",
  Parchment: "Parchment",
  Clay: "Clay",
};

export function TopBar({
  config,
  engineOk,
  scanning,
  onScanFolder,
  onRescan,
  onToggleTheme,
  onToggleCustomStyle,
  onToggleAllThemes,
  onOpenCustomStyles,
  onOpenOverridesModal,
  onOpenSettings,
}: TopBarProps) {
  const customStyles = config.custom_styles ?? [];
  const selectedCustom = config.selected_custom_styles ?? [];
  const allSelected =
    config.selected_themes.length === ALL_THEMES.length &&
    selectedCustom.length === customStyles.length;
  const folderName =
    config.scan_root.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ||
    config.scan_root;

  return (
    <header className="h-[54px] shrink-0 bg-[#10131b]/95 backdrop-blur-md border-b border-white/[0.07] px-3.5 flex items-center justify-between gap-3 select-none z-20">
      {/* Left: Brand, Mode Switcher & Mod Folder Controls */}
      <div className="flex items-center gap-2.5 min-w-0">
        <div className="flex items-center gap-2 pr-2.5 border-r border-white/[0.08]">
          <div className="w-8 h-8 rounded-lg bg-gradient-to-br from-[#f6d57a] via-[#e2a83c] to-[#b57618] flex items-center justify-center shadow-[0_0_18px_rgba(234,179,72,0.28)] ring-1 ring-amber-200/30">
            <Hammer className="w-4 h-4 text-[#0e1015] stroke-[2.4]" />
          </div>
          <div className="leading-tight hidden sm:block">
            <div className="flex items-center gap-1.5">
              <span className="font-semibold tracking-tight text-[14px] text-white">
                OIconForge
              </span>
              <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-amber-400/10 text-amber-300/90 border border-amber-400/20">
                v1.1.1
              </span>
            </div>
            <div className="text-[10px] text-slate-400 tracking-wide">
              3D Pose Icon Studio
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            onClick={onScanFolder}
            title={`Current scan folder:\n${config.scan_root}`}
            className="h-8 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.09] active:bg-white/[0.12] border border-white/[0.08] text-slate-200 text-xs font-medium flex items-center gap-2 transition cursor-pointer max-w-[180px]"
          >
            <FolderOpen className="w-3.5 h-3.5 text-amber-400 shrink-0" />
            <span className="truncate">{folderName}</span>
          </button>
          <button
            onClick={onRescan}
            disabled={scanning}
            title="Rescan mod folder"
            className="h-8 w-8 rounded-lg bg-white/[0.04] hover:bg-white/[0.09] border border-white/[0.07] text-slate-300 hover:text-white flex items-center justify-center transition cursor-pointer disabled:opacity-50"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 ${scanning ? "animate-spin text-amber-400" : ""}`}
            />
          </button>
        </div>
      </div>

      {/* Center: Global Multi-Theme Selector */}
      <div className="flex items-center gap-1 bg-[#0a0c11]/80 px-2 py-1 rounded-xl border border-white/[0.06]">
        <span className="text-[10px] uppercase tracking-wider font-semibold text-slate-500 px-1.5 hidden xl:inline">
          Styles
        </span>
        {ALL_THEMES.map((t) => {
          const active = config.selected_themes.includes(t.id);
          return (
            <button
              key={t.id}
              onClick={() => onToggleTheme(t.id)}
              title={`${t.label} — ${t.desc}`}
              className={`h-7 px-2 rounded-lg text-[11.5px] font-medium flex items-center gap-1.5 transition cursor-pointer border ${
                active
                  ? "bg-white/[0.11] border-amber-400/45 text-white shadow-[inset_0_1px_0_rgba(255,255,255,0.12)]"
                  : "bg-transparent border-transparent text-slate-400 hover:text-slate-200 hover:bg-white/[0.04]"
              }`}
            >
              <span
                className="w-3 h-3 rounded-full shrink-0 ring-1 ring-black/40"
                style={{
                  background: `linear-gradient(135deg, ${t.swatchA} 50%, ${t.swatchB} 50%)`,
                }}
              />
              <span>{SHORT_LABEL[t.id]}</span>
            </button>
          );
        })}
        {customStyles.map((st) => {
          const active = selectedCustom.includes(st.id);
          return (
            <button
              key={st.id}
              onClick={() => onToggleCustomStyle(st.id)}
              onContextMenu={(e) => {
                e.preventDefault();
                onOpenCustomStyles(st.id);
              }}
              title={`Custom Style: ${st.name} (${st.mode}) — click to toggle, right-click to edit`}
              className={`h-7 px-2 rounded-lg text-[11.5px] font-medium flex items-center gap-1.5 transition cursor-pointer border ${
                active
                  ? "bg-white/[0.11] border-amber-400/45 text-white shadow-[inset_0_1px_0_rgba(255,255,255,0.12)]"
                  : "bg-transparent border-transparent text-slate-400 hover:text-slate-200 hover:bg-white/[0.04]"
              }`}
            >
              <span
                className="w-3 h-3 rounded-full shrink-0 ring-1 ring-black/40"
                style={{
                  background: `linear-gradient(135deg, ${st.male_primary} 50%, ${st.female_primary} 50%)`,
                }}
              />
              <span className="max-w-[84px] truncate">{st.name}</span>
            </button>
          );
        })}
        <button
          onClick={() => onOpenCustomStyles(null)}
          title="Create or edit custom icon drawing styles"
          className="h-7 px-2 rounded-lg text-[11px] font-medium flex items-center gap-1 text-amber-300/90 hover:text-amber-200 hover:bg-amber-400/12 border border-amber-400/25 transition cursor-pointer"
        >
          <Palette className="w-3 h-3" />
          <span className="hidden lg:inline">Custom</span>
        </button>
        <div className="w-px h-4 bg-white/[0.08] mx-0.5" />
        <button
          onClick={onToggleAllThemes}
          title={allSelected ? "Reset to OStim Classic" : "Select all 6 styles"}
          className={`h-7 px-2 rounded-lg text-[11px] font-medium flex items-center gap-1 transition cursor-pointer ${
            allSelected
              ? "bg-amber-400/20 text-amber-300 border border-amber-400/35"
              : "text-slate-400 hover:text-white hover:bg-white/[0.05] border border-transparent"
          }`}
        >
          <Sparkles className="w-3 h-3" />
          <span>All</span>
        </button>
      </div>

      {/* Right: Export Overrides & Settings */}
      <div className="flex items-center gap-1.5 shrink-0">
        <button
          onClick={onOpenOverridesModal}
          title="Export per-pack SKSE/Plugins/OIconForge/overrides/<Pack>.json files for OIconForge.dll"
          className="h-8 px-3 rounded-lg bg-amber-400/15 hover:bg-amber-400/25 border border-amber-400/35 text-amber-200 text-xs font-medium flex items-center gap-1.5 transition cursor-pointer"
        >
          <FolderOutput className="w-3.5 h-3.5 text-amber-300" />
          <span className="hidden md:inline">Export Overrides</span>
        </button>

        <button
          onClick={onOpenSettings}
          title="Skyrim asset paths, schlong scale & output folder"
          className={`relative h-8 px-2.5 rounded-lg border text-xs font-medium flex items-center gap-1.5 transition cursor-pointer ${
            engineOk
              ? "bg-white/[0.04] hover:bg-white/[0.09] border-white/[0.07] text-slate-200"
              : "bg-red-500/15 hover:bg-red-500/25 border-red-400/40 text-red-200"
          }`}
        >
          <Settings className="w-3.5 h-3.5" />
          <span className="hidden lg:inline">Settings</span>
          {!engineOk && (
            <span className="w-2 h-2 rounded-full bg-red-400 animate-pulse" />
          )}
        </button>
      </div>
    </header>
  );
}
