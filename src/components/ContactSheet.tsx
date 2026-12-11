import { useEffect, useRef, useState } from "react";
import { Download, Hammer, ImageOff, Sparkles, Star } from "lucide-react";
import { api, type ThemeFramePayload } from "../api";
import {
  ALL_THEMES,
  THEME_BY_ID,
  getSceneOverride,
  type CustomStyleSpec,
  type MeshTheme,
  type OverrideStore,
  type SceneDto,
} from "../types";
import { RgbaCanvas } from "./RgbaCanvas";

interface ContactSheetProps {
  scopeLabel: string;
  scenes: SceneDto[];
  overrides: OverrideStore;
  theme: string;
  selectedThemes: MeshTheme[];
  customStyles: CustomStyleSpec[];
  selectedCustomStyles: string[];
  forgedRevision: number;
  engineOk: boolean;
  onThemeChange: (t: string) => void;
  onOpenScene: (sceneIdx: number) => void;
  onForgeAll: () => void;
  onForgeMissing: () => void;
  onExportPng: () => void;
}

interface TileProps {
  scene: SceneDto;
  theme: string;
  tileBg: string;
  hasCustom: boolean;
  forgedRevision: number;
  onClick: () => void;
}

function ContactSheetTile({
  scene,
  theme,
  tileBg,
  hasCustom,
  forgedRevision,
  onClick,
}: TileProps) {
  const cardRef = useRef<HTMLButtonElement | null>(null);
  const [inView, setInView] = useState(false);
  const [thumb, setThumb] = useState<ThemeFramePayload | null>(null);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    const el = cardRef.current;
    if (!el) return;
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setInView(true);
          obs.disconnect();
        }
      },
      { rootMargin: "240px" },
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  useEffect(() => {
    if (!inView) return;
    let alive = true;
    setLoaded(false);
    api
      .readForgedDds(scene.index, theme)
      .then((res) => {
        if (!alive) return;
        setThumb(res);
        setLoaded(true);
      })
      .catch(() => {
        if (!alive) return;
        setThumb(null);
        setLoaded(true);
      });
    return () => {
      alive = false;
    };
  }, [inView, scene.index, theme, forgedRevision]);

  return (
    <button
      ref={cardRef}
      onClick={onClick}
      title={`${scene.display_name || scene.stem}\n${scene.pack_name}/${scene.rel_dir}/${scene.stem}\nClick to open in Scene Studio`}
      className="group rounded-xl bg-[#131722] hover:bg-[#181d2b] border border-white/[0.07] hover:border-amber-400/45 p-2 flex flex-col items-center gap-2 transition hover:-translate-y-0.5 shadow-sm hover:shadow-[0_10px_24px_rgba(0,0,0,0.45)] cursor-pointer text-left"
    >
      {/* 128×128 Icon Box */}
      <div
        className="relative w-[128px] h-[128px] rounded-lg overflow-hidden border border-white/[0.08] flex items-center justify-center shrink-0"
        style={{ backgroundColor: thumb ? tileBg : "#0c0e14" }}
      >
        {thumb ? (
          <RgbaCanvas
            width={thumb.width}
            height={thumb.height}
            rgba={thumb.rgba}
            className="w-[128px] h-[128px] block"
          />
        ) : loaded ? (
          <div className="flex flex-col items-center justify-center gap-1.5 text-slate-600">
            <ImageOff className="w-5 h-5" />
            <span className="text-[10px]">Not forged</span>
          </div>
        ) : (
          <div className="w-full h-full bg-white/[0.03] animate-pulse" />
        )}

        {hasCustom && (
          <span className="absolute top-1.5 right-1.5 w-5 h-5 rounded-full bg-black/70 border border-amber-400/40 flex items-center justify-center">
            <Star className="w-2.5 h-2.5 text-amber-300 fill-amber-300" />
          </span>
        )}
        <span className="absolute bottom-1.5 left-1.5 text-[9.5px] font-mono px-1.5 py-0.5 rounded bg-black/70 text-slate-200 border border-white/[0.08]">
          {scene.actor_summary}
        </span>
      </div>

      {/* Caption */}
      <div className="w-full min-w-0 px-0.5">
        <div className="text-[11.5px] font-medium text-slate-200 group-hover:text-white truncate">
          {scene.display_name || scene.stem}
        </div>
        <div className="text-[10px] font-mono text-slate-500 truncate">
          {scene.stem}
        </div>
      </div>
    </button>
  );
}

export function ContactSheet({
  scopeLabel,
  scenes,
  overrides,
  theme,
  selectedThemes,
  customStyles,
  selectedCustomStyles,
  forgedRevision,
  engineOk,
  onThemeChange,
  onOpenScene,
  onForgeAll,
  onForgeMissing,
  onExportPng,
}: ContactSheetProps) {
  const customId = theme.startsWith("custom:") ? theme.slice("custom:".length) : null;
  const activeCustom = customId ? customStyles.find((s) => s.id === customId) : null;
  const tileBg = activeCustom
    ? activeCustom.bg_top
    : (THEME_BY_ID[theme as MeshTheme]?.bg ?? "#14151a");

  const forgedCount = scenes.filter((s) =>
    customId
      ? (s.forged_custom_styles ?? []).includes(customId)
      : s.forged_themes.includes(theme as MeshTheme),
  ).length;
  const missingCount = scenes.filter(
    (s) =>
      s.has_all_hkx &&
      (selectedThemes.some((th) => !s.forged_themes.includes(th)) ||
        selectedCustomStyles.some(
          (cid) => !(s.forged_custom_styles ?? []).includes(cid),
        )),
  ).length;

  return (
    <main className="flex-1 min-w-0 bg-[#0b0d12] flex flex-col min-h-0 overflow-hidden">
      {/* Header Bar */}
      <div className="px-5 py-3 border-b border-white/[0.06] bg-[#0e1118]/90 flex items-center justify-between gap-3 flex-wrap shrink-0">
        <div className="min-w-0">
          <div className="text-[11px] text-slate-400">Contact Sheet Review</div>
          <div className="flex items-center gap-2 mt-0.5">
            <h1 className="text-[15px] font-semibold text-white truncate">
              {scopeLabel}
            </h1>
            <span className="text-[11px] font-mono px-2 py-0.5 rounded-full bg-white/[0.06] text-slate-300 tabular-nums">
              {forgedCount}/{scenes.length} forged
            </span>
          </div>
        </div>

        {/* Theme Switcher + Actions */}
        <div className="flex items-center gap-2 flex-wrap">
          <div className="flex items-center gap-1 p-1 rounded-xl bg-[#0a0c11] border border-white/[0.06]">
            {ALL_THEMES.map((t) => (
              <button
                key={t.id}
                onClick={() => onThemeChange(t.id)}
                title={t.label}
                className={`h-6 px-2 rounded-lg text-[11px] font-medium flex items-center gap-1.5 transition cursor-pointer ${
                  theme === t.id
                    ? "bg-white/[0.12] text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <span
                  className="w-2.5 h-2.5 rounded-full shrink-0"
                  style={{
                    background: `linear-gradient(135deg, ${t.swatchA} 50%, ${t.swatchB} 50%)`,
                  }}
                />
                <span className="hidden xl:inline">{t.label.split(" ")[0]}</span>
              </button>
            ))}
            {customStyles.map((st) => {
              const key = `custom:${st.id}`;
              return (
                <button
                  key={key}
                  onClick={() => onThemeChange(key)}
                  title={`Custom: ${st.name}`}
                  className={`h-6 px-2 rounded-lg text-[11px] font-medium flex items-center gap-1.5 transition cursor-pointer ${
                    theme === key
                      ? "bg-amber-400/20 text-amber-200"
                      : "text-slate-400 hover:text-slate-200"
                  }`}
                >
                  <span
                    className="w-2.5 h-2.5 rounded-full shrink-0"
                    style={{
                      background: `linear-gradient(135deg, ${st.male_primary} 50%, ${st.female_primary} 50%)`,
                    }}
                  />
                  <span className="hidden xl:inline max-w-[70px] truncate">{st.name}</span>
                </button>
              );
            })}
          </div>

          <button
            onClick={onForgeMissing}
            disabled={!engineOk || missingCount === 0}
            className="h-8 px-3 rounded-lg bg-emerald-500/15 hover:bg-emerald-500/25 border border-emerald-400/30 text-emerald-200 text-xs font-medium flex items-center gap-1.5 transition cursor-pointer disabled:opacity-40"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>Forge Missing ({missingCount})</span>
          </button>

          <button
            onClick={onForgeAll}
            disabled={!engineOk || scenes.length === 0}
            className="h-8 px-3 rounded-lg bg-gradient-to-b from-[#f6d57a] to-[#d99b2a] text-[#101318] text-xs font-semibold flex items-center gap-1.5 shadow-sm hover:brightness-110 transition cursor-pointer disabled:opacity-40"
          >
            <Hammer className="w-3.5 h-3.5" />
            <span>Forge All</span>
          </button>

          <button
            onClick={onExportPng}
            disabled={forgedCount === 0}
            title="Stitch forged icons in this view into one PNG contact sheet"
            className="h-8 px-3 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-slate-200 text-xs font-medium flex items-center gap-1.5 transition cursor-pointer disabled:opacity-40"
          >
            <Download className="w-3.5 h-3.5 text-sky-400" />
            <span>Export PNG</span>
          </button>
        </div>
      </div>

      {/* Scrollable Thumbnail Grid */}
      <div className="flex-1 overflow-y-auto p-5">
        {scenes.length === 0 ? (
          <div className="h-full flex items-center justify-center text-xs text-slate-500">
            No scenes in this folder match the active filter.
          </div>
        ) : (
          <div
            className="grid gap-3.5"
            style={{
              gridTemplateColumns: "repeat(auto-fill, minmax(150px, 1fr))",
            }}
          >
            {scenes.map((scene) => (
              <ContactSheetTile
                key={scene.key}
                scene={scene}
                theme={theme}
                tileBg={tileBg}
                hasCustom={Boolean(getSceneOverride(overrides, scene))}
                forgedRevision={forgedRevision}
                onClick={() => onOpenScene(scene.index)}
              />
            ))}
          </div>
        )}
      </div>
    </main>
  );
}
