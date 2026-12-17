import { useEffect, useMemo, useState } from "react";
import {
  CheckCircle2,
  FolderOpen,
  FolderOutput,
  Loader2,
  Settings,
  Wand2,
  X,
} from "lucide-react";
import { api } from "../api";
import {
  getSceneOverride,
  type AppConfig,
  type BodyPresetsDto,
  type ExportOverridesResult,
  type LibraryDto,
  type OverrideStore,
} from "../types";

function ModalShell({
  title,
  subtitle,
  icon,
  onClose,
  children,
}: {
  title: string;
  subtitle: string;
  icon: React.ReactNode;
  onClose: () => void;
  children: React.ReactNode;
}) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4 animate-in fade-in duration-150"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[640px] max-h-[88vh] rounded-2xl bg-[#131722] border border-white/[0.11] shadow-[0_30px_80px_rgba(0,0,0,0.75)] flex flex-col overflow-hidden"
      >
        <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between gap-3 bg-[#10131c]">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-white/[0.06] border border-white/[0.08] flex items-center justify-center">
              {icon}
            </div>
            <div>
              <h2 className="text-sm font-semibold text-white">{title}</h2>
              <p className="text-[11px] text-slate-400">{subtitle}</p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="w-8 h-8 rounded-lg hover:bg-white/[0.08] text-slate-400 hover:text-white flex items-center justify-center transition cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="overflow-y-auto p-5 space-y-5">{children}</div>
      </div>
    </div>
  );
}

/* ========================================================================== */
/* Settings Modal                                                             */
/* ========================================================================== */

export function SettingsModal({
  config,
  engineOk,
  onClose,
  onSave,
}: {
  config: AppConfig;
  engineOk: boolean;
  onClose: () => void;
  onSave: (next: AppConfig, reloadEngine: boolean) => Promise<void>;
}) {
  const [draft, setDraft] = useState<AppConfig>({ ...config });
  const [saving, setSaving] = useState(false);
  const [saveErr, setSaveErr] = useState<string | null>(null);
  const [bodyPresets, setBodyPresets] = useState<BodyPresetsDto>({
    female: [],
    male: [],
  });

  useEffect(() => {
    let cancelled = false;
    if (!draft.mods_root.trim()) {
      setBodyPresets({ female: [], male: [] });
      return;
    }
    api
      .listBodyPresets(draft.mods_root, draft.mo2_profile)
      .then((res) => {
        if (!cancelled) setBodyPresets(res);
      })
      .catch(() => {
        if (!cancelled) setBodyPresets({ female: [], male: [] });
      });
    return () => {
      cancelled = true;
    };
  }, [draft.mods_root, draft.mo2_profile]);

  const pickDir = async (
    field: "mods_root" | "output_root",
    autoDetectSkel = false,
  ) => {
    try {
      const dir = await api.pickFolder(draft[field]);
      if (!dir) return;
      if (autoDetectSkel) {
        const skel = await api.autodetectSkeletonForMods(dir);
        setDraft((d) => ({
          ...d,
          mods_root: dir,
          skeleton_path: skel || d.skeleton_path,
        }));
      } else {
        setDraft((d) => ({ ...d, [field]: dir }));
      }
    } catch (e) {
      setSaveErr(String(e));
    }
  };

  const handleSave = async () => {
    setSaving(true);
    setSaveErr(null);
    try {
      const needsReload =
        !engineOk ||
        draft.mods_root !== config.mods_root ||
        draft.skeleton_path !== config.skeleton_path ||
        draft.female_body_nif !== config.female_body_nif ||
        draft.male_body_nif !== config.male_body_nif ||
        draft.schlong_nif !== config.schlong_nif ||
        draft.skyrim_data_dir !== config.skyrim_data_dir;
      await onSave(draft, needsReload);
      onClose();
    } catch (e) {
      setSaveErr(String(e));
    } finally {
      setSaving(false);
    }
  };

  const samplePath =
    "Interface/OStim/icons/OIconForge/{style}/{pack}/{folder}/{scene}.dds";

  return (
    <ModalShell
      title="Studio Settings"
      subtitle="Skyrim SE skeleton/NIF assets, anatomy scale & icon output paths"
      icon={<Settings className="w-4 h-4 text-amber-300" />}
      onClose={onClose}
    >
      {/* Skyrim Assets */}
      <section className="space-y-3">
        <div className="text-[11px] uppercase tracking-wider font-semibold text-slate-400">
          Skyrim SE Character Assets
        </div>

        <div className="space-y-1">
          <label className="text-xs text-slate-300 font-medium">
            MO2 Mods Folder (optional — auto-detects body/head/TNG/SOS NIFs or falls back to vanilla BSAs)
          </label>
          <div className="flex gap-2">
            <input
              value={draft.mods_root}
              onChange={(e) =>
                setDraft((d) => ({ ...d, mods_root: e.target.value }))
              }
              className="flex-1 h-9 px-3 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-xs font-mono text-slate-200 outline-none focus:border-amber-400/50"
            />
            <button
              onClick={() => pickDir("mods_root", true)}
              className="h-9 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-slate-200 flex items-center gap-1.5 cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5 text-amber-400" />
              Browse
            </button>
          </div>
        </div>

        <div className="space-y-1">
          <label className="text-xs text-slate-300 font-medium">
            Skyrim SE Data Folder (for vanilla Furniture BSAs)
          </label>
          <div className="flex gap-2">
            <input
              value={draft.skyrim_data_dir ?? ""}
              placeholder="Auto-detect Skyrim - Meshes0.bsa"
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  skyrim_data_dir: e.target.value.trim() || null,
                }))
              }
              className="flex-1 h-9 px-3 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-xs font-mono text-slate-200 placeholder:text-slate-500 outline-none focus:border-amber-400/50"
            />
            <button
              onClick={async () => {
                const dir = await api.pickFolder(draft.skyrim_data_dir ?? undefined);
                if (dir) setDraft((d) => ({ ...d, skyrim_data_dir: dir }));
              }}
              className="h-9 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-slate-200 flex items-center gap-1.5 cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5 text-amber-400" />
              Browse
            </button>
          </div>
        </div>

        <div className="space-y-1">
          <label className="text-xs text-slate-300 font-medium">
            XPMSSE Skeleton (.hkx)
          </label>
          <div className="flex gap-2">
            <input
              value={draft.skeleton_path}
              onChange={(e) =>
                setDraft((d) => ({ ...d, skeleton_path: e.target.value }))
              }
              className="flex-1 h-9 px-3 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-xs font-mono text-slate-200 outline-none focus:border-amber-400/50"
            />
            <button
              onClick={async () => {
                const f = await api.pickFile("XPMSSE Skeleton", "hkx");
                if (f) setDraft((d) => ({ ...d, skeleton_path: f }));
              }}
              className="h-9 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-slate-200 cursor-pointer"
            >
              Browse
            </button>
            <button
              title="Auto-detect skeleton.hkx inside MO2 Mods Folder"
              onClick={async () => {
                const s = await api.autodetectSkeletonForMods(draft.mods_root);
                if (s) setDraft((d) => ({ ...d, skeleton_path: s }));
              }}
              className="h-9 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-amber-300 cursor-pointer"
            >
              <Wand2 className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        {/* Character Body Presets (3BA / BHUNP / CBBE & HIMBO / SOS / Custom .nif) */}
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
          <div className="space-y-1">
            <label className="text-xs text-slate-300 font-medium">
              Female Body Preset (3BA / CBBE / BHUNP)
            </label>
            <div className="flex gap-1.5">
              <select
                value={
                  draft.female_body_nif &&
                  bodyPresets.female.some((p) => p.nif_path === draft.female_body_nif)
                    ? draft.female_body_nif
                    : draft.female_body_nif
                      ? "__custom__"
                      : ""
                }
                onChange={(e) => {
                  const v = e.target.value;
                  if (v === "__custom__") return;
                  setDraft((d) => ({
                    ...d,
                    female_body_nif: v || null,
                  }));
                }}
                className="flex-1 min-w-0 h-9 px-2.5 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-xs text-slate-200 outline-none focus:border-amber-400/50"
              >
                <option value="">Auto (MO2 VFS priority / Vanilla)</option>
                {bodyPresets.female.map((p) => {
                  const badges = [
                    ...p.tags,
                    p.is_mo2_winner ? "MO2 Active" : !p.enabled ? "Disabled" : "",
                  ]
                    .filter(Boolean)
                    .join(" · ");
                  return (
                    <option key={p.nif_path} value={p.nif_path}>
                      {p.mod_name}
                      {badges ? ` [${badges}]` : ""}
                    </option>
                  );
                })}
                {draft.female_body_nif &&
                  !bodyPresets.female.some((p) => p.nif_path === draft.female_body_nif) && (
                    <option value="__custom__">
                      Custom: {draft.female_body_nif.split(/[\\/]/).slice(-2).join("/")}
                    </option>
                  )}
              </select>
              <button
                type="button"
                title="Browse for any custom femalebody_1.nif"
                onClick={async () => {
                  const f = await api.pickFile("Female Body NIF (3BA/CBBE/BHUNP)", "nif");
                  if (f) setDraft((d) => ({ ...d, female_body_nif: f }));
                }}
                className="h-9 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-slate-200 cursor-pointer shrink-0"
              >
                .nif
              </button>
              {draft.female_body_nif && (
                <button
                  type="button"
                  title="Reset to Auto"
                  onClick={() => setDraft((d) => ({ ...d, female_body_nif: null }))}
                  className="h-9 px-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-slate-400 hover:text-white cursor-pointer shrink-0"
                >
                  ×
                </button>
              )}
            </div>
          </div>

          <div className="space-y-1">
            <label className="text-xs text-slate-300 font-medium">
              Male Body Preset (HIMBO / SOS / Custom)
            </label>
            <div className="flex gap-1.5">
              <select
                value={
                  draft.male_body_nif &&
                  bodyPresets.male.some((p) => p.nif_path === draft.male_body_nif)
                    ? draft.male_body_nif
                    : draft.male_body_nif
                      ? "__custom__"
                      : ""
                }
                onChange={(e) => {
                  const v = e.target.value;
                  if (v === "__custom__") return;
                  setDraft((d) => ({
                    ...d,
                    male_body_nif: v || null,
                  }));
                }}
                className="flex-1 min-w-0 h-9 px-2.5 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-xs text-slate-200 outline-none focus:border-amber-400/50"
              >
                <option value="">Auto (MO2 VFS priority / Vanilla)</option>
                {bodyPresets.male.map((p) => {
                  const badges = [
                    ...p.tags,
                    p.is_mo2_winner ? "MO2 Active" : !p.enabled ? "Disabled" : "",
                  ]
                    .filter(Boolean)
                    .join(" · ");
                  return (
                    <option key={p.nif_path} value={p.nif_path}>
                      {p.mod_name}
                      {badges ? ` [${badges}]` : ""}
                    </option>
                  );
                })}
                {draft.male_body_nif &&
                  !bodyPresets.male.some((p) => p.nif_path === draft.male_body_nif) && (
                    <option value="__custom__">
                      Custom: {draft.male_body_nif.split(/[\\/]/).slice(-2).join("/")}
                    </option>
                  )}
              </select>
              <button
                type="button"
                title="Browse for any custom malebody_1.nif"
                onClick={async () => {
                  const f = await api.pickFile("Male Body NIF (HIMBO/SOS)", "nif");
                  if (f) setDraft((d) => ({ ...d, male_body_nif: f }));
                }}
                className="h-9 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-slate-200 cursor-pointer shrink-0"
              >
                .nif
              </button>
              {draft.male_body_nif && (
                <button
                  type="button"
                  title="Reset to Auto"
                  onClick={() => setDraft((d) => ({ ...d, male_body_nif: null }))}
                  className="h-9 px-2 rounded-lg bg-white/[0.05] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-slate-400 hover:text-white cursor-pointer shrink-0"
                >
                  ×
                </button>
              )}
            </div>
          </div>
        </div>
      </section>

      {/* Anatomy & AnimObjects */}
      <section className="space-y-3 pt-4 border-t border-white/[0.07]">
        <div className="text-[11px] uppercase tracking-wider font-semibold text-slate-400">
          Anatomy &amp; AnimObject Props
        </div>

        <label className="flex items-center gap-2.5 cursor-pointer">
          <input
            type="checkbox"
            checked={draft.include_anim_objects}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                include_anim_objects: e.target.checked,
              }))
            }
            className="accent-amber-400 w-4 h-4 rounded"
          />
          <span className="text-xs text-slate-200">
            Render AnimObject props (toys, stools, barrels, weapons from pack{" "}
            <code className="text-amber-300">.esp</code> + animlists)
          </span>
        </label>

        <label className="flex items-center gap-2.5 cursor-pointer">
          <input
            type="checkbox"
            checked={draft.include_furniture}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                include_furniture: e.target.checked,
              }))
            }
            className="accent-indigo-400 w-4 h-4 rounded"
          />
          <span className="text-xs text-slate-200">
            Render in-game OStim furniture (chairs, beds, benches, tables, walls
            from <code className="text-indigo-300">Skyrim - Meshes0.bsa</code>)
          </span>
        </label>

        <label className="flex items-center gap-2.5 cursor-pointer">
          <input
            type="checkbox"
            checked={draft.include_magic_badge}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                include_magic_badge: e.target.checked,
              }))
            }
            className="accent-violet-400 w-4 h-4 rounded"
          />
          <span className="text-xs text-slate-200">
            Stamp bottom-left magic sparkles badge (stacks above Climax) on
            scenes tagged <code className="text-violet-300">magic</code> /{" "}
            <code className="text-violet-300">magick</code>
          </span>
        </label>

        <label className="flex items-center gap-2.5 cursor-pointer">
          <input
            type="checkbox"
            checked={draft.include_climax_badge}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                include_climax_badge: e.target.checked,
              }))
            }
            className="accent-rose-400 w-4 h-4 rounded"
          />
          <span className="text-xs text-slate-200">
            Stamp bottom-left climax burst badge on animations carrying the HKX{" "}
            <code className="text-rose-300">OStimClimax</code> annotation
          </span>
        </label>

        <label className="flex items-center gap-2.5 cursor-pointer">
          <input
            type="checkbox"
            checked={draft.include_intent_badge}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                include_intent_badge: e.target.checked,
              }))
            }
            className="accent-rose-400 w-4 h-4 rounded"
          />
          <span className="text-xs text-slate-200">
            Stamp top-left OStimNet intent badge (
            <code className="text-rose-300">romantic</code>,{" "}
            <code className="text-orange-300">lustful</code>,{" "}
            <code className="text-emerald-300">platonic</code>,{" "}
            <code className="text-amber-300">transactional</code>,{" "}
            <code className="text-purple-300">dom</code>,{" "}
            <code className="text-red-300">aggressive</code>)
          </span>
        </label>

        <label className="flex items-center gap-2.5 cursor-pointer">
          <input
            type="checkbox"
            checked={draft.include_activity_badge}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                include_activity_badge: e.target.checked,
              }))
            }
            className="accent-pink-400 w-4 h-4 rounded"
          />
          <span className="text-xs text-slate-200">
            Stamp right-aligned explicit activity badges (
            <code className="text-pink-300">V</code>,{" "}
            <code className="text-amber-300">A</code>,{" "}
            <code className="text-fuchsia-300">DP</code>,{" "}
            <code className="text-sky-300">BJ</code>,{" "}
            <code className="text-indigo-300">DT</code>,{" "}
            <code className="text-lime-300">FJ</code>,{" "}
            <code className="text-teal-300">GR</code>, Cumshot, Vampire Bite)
          </span>
        </label>

        <label className="flex items-center gap-2.5 cursor-pointer">
          <input
            type="checkbox"
            checked={draft.include_pack_badge}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                include_pack_badge: e.target.checked,
              }))
            }
            className="accent-sky-400 w-4 h-4 rounded"
          />
          <span className="text-xs text-slate-200">
            Stamp top-right animation pack logo badge (auto-detected from each
            pack's main hub icon)
          </span>
        </label>

        <div className="pt-1 flex items-center justify-between gap-3">
          <div>
            <div className="text-xs text-slate-200 font-medium">
              Global Scene Scope
            </div>
            <div className="text-[11px] text-slate-400">
              Controls which animations appear in folders, Contact Grid, JSON
              updates &amp; .dds icon copying (keep All for packs without
              Next/Prev stages)
            </div>
          </div>
          <div className="flex rounded-lg bg-[#0b0d13] border border-white/[0.09] p-0.5 shrink-0">
            <button
              type="button"
              onClick={() =>
                setDraft((d) => ({ ...d, first_scenes_only: false }))
              }
              className={`h-7 px-2.5 rounded-md text-[11px] font-medium transition cursor-pointer ${
                !draft.first_scenes_only
                  ? "bg-amber-400/20 text-amber-200 border border-amber-400/40"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              All Scenes
            </button>
            <button
              type="button"
              onClick={() =>
                setDraft((d) => ({ ...d, first_scenes_only: true }))
              }
              className={`h-7 px-2.5 rounded-md text-[11px] font-medium transition cursor-pointer ${
                draft.first_scenes_only
                  ? "bg-sky-400/20 text-sky-200 border border-sky-400/40"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              First Only
            </button>
          </div>
        </div>

        <div className="pt-1 flex items-center justify-between gap-3">
          <div>
            <div className="text-xs text-slate-200 font-medium">
              Auto Camera Framing
            </div>
            <div className="text-[11px] text-slate-400">
              Body Focus zooms onto heads, torsos, hips &amp; hands on stretched
              poses (saved custom overrides stay unchanged)
            </div>
          </div>
          <div className="flex rounded-lg bg-[#0b0d13] border border-white/[0.09] p-0.5 shrink-0">
            <button
              type="button"
              onClick={() => setDraft((d) => ({ ...d, auto_body_focus: true }))}
              className={`h-7 px-2.5 rounded-md text-[11px] font-medium transition cursor-pointer ${
                draft.auto_body_focus
                  ? "bg-amber-400/20 text-amber-200 border border-amber-400/40"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              Body Focus
            </button>
            <button
              type="button"
              onClick={() =>
                setDraft((d) => ({ ...d, auto_body_focus: false }))
              }
              className={`h-7 px-2.5 rounded-md text-[11px] font-medium transition cursor-pointer ${
                !draft.auto_body_focus
                  ? "bg-sky-400/20 text-sky-200 border border-sky-400/40"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              Full Body
            </button>
          </div>
        </div>

        <label className="flex items-center gap-2.5 cursor-pointer">
          <input
            type="checkbox"
            checked={draft.include_schlong}
            onChange={(e) =>
              setDraft((d) => ({ ...d, include_schlong: e.target.checked }))
            }
            className="accent-amber-400 w-4 h-4 rounded"
          />
          <span className="text-xs text-slate-200">
            Show skinned male genital mesh by default (driven by OStim{" "}
            <code className="text-sky-300">sosBend</code>; can also be hidden
            per-scene in Studio)
          </span>
        </label>

        {draft.include_schlong && (
          <div className="space-y-3 pt-1">
            <label className="flex items-center gap-2.5 pl-6 cursor-pointer">
              <input
                type="checkbox"
                checked={draft.schlong_only_on_interaction}
                onChange={(e) =>
                  setDraft((d) => ({
                    ...d,
                    schlong_only_on_interaction: e.target.checked,
                  }))
                }
                className="accent-sky-400 w-4 h-4 rounded"
              />
              <span className="text-xs text-slate-300">
                Only show on penile interaction scenes (hide during kissing,
                hugging &amp; idle — matches SKSE default)
              </span>
            </label>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <div className="space-y-1.5">
                <div className="flex justify-between text-xs">
                  <span className="text-slate-300">Visibility Scale</span>
                  <span className="font-mono text-amber-300">
                    {draft.schlong_scale.toFixed(2)}×
                  </span>
                </div>
                <input
                  type="range"
                  min={0.8}
                  max={2.4}
                  step={0.05}
                  value={draft.schlong_scale}
                  onChange={(e) =>
                    setDraft((d) => ({
                      ...d,
                      schlong_scale: parseFloat(e.target.value),
                    }))
                  }
                  className="studio-slider w-full"
                />
                <div className="text-[10.5px] text-slate-500">
                  1.30× default for clean proportions and crisp 128×128 readability.
                </div>
              </div>

              <div className="space-y-1">
                <label className="text-xs text-slate-300">
                  Custom TNG / SOS .nif (optional)
                </label>
                <div className="flex gap-1.5">
                  <input
                    value={draft.schlong_nif ?? ""}
                    placeholder="Auto-detect from mods folder"
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        schlong_nif: e.target.value.trim() || null,
                      }))
                    }
                    className="flex-1 h-8 px-2.5 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-[11px] font-mono text-slate-200 placeholder:text-slate-500 outline-none"
                  />
                  <button
                    onClick={async () => {
                      const f = await api.pickFile("TNG / SOS Schlong NIF", "nif");
                      if (f) setDraft((d) => ({ ...d, schlong_nif: f }));
                    }}
                    className="h-8 px-2.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] text-xs text-slate-200 cursor-pointer"
                  >
                    ...
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}
      </section>

      {/* Output Destination */}
      <section className="space-y-3 pt-4 border-t border-white/[0.07]">
        <div className="text-[11px] uppercase tracking-wider font-semibold text-slate-400">
          Output Destination &amp; Per-Pack Overrides
        </div>

        <div className="rounded-lg bg-[#0a0c12] border border-white/[0.06] px-3 py-2 text-[11px] font-mono text-amber-200/90 break-all">
          {samplePath}
        </div>

        <div className="space-y-1">
          <label className="text-xs text-slate-300 font-medium">
            Standalone Output Folder
          </label>
          <div className="flex gap-2">
            <input
              value={draft.output_root}
              onChange={(e) =>
                setDraft((d) => ({ ...d, output_root: e.target.value }))
              }
              className="flex-1 h-9 px-3 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-xs font-mono text-slate-200 outline-none focus:border-amber-400/50"
            />
            <button
              onClick={() => pickDir("output_root", false)}
              className="h-9 px-3 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-xs text-slate-200 flex items-center gap-1.5 cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5 text-amber-400" />
              Browse
            </button>
          </div>
          <div className="rounded-lg bg-sky-500/[0.07] border border-sky-400/20 px-3 py-2 text-[11px] text-slate-300 leading-relaxed">
            <span className="font-semibold text-sky-200">How to use in-game:</span>{" "}
            Install this output folder directly as a regular mod in MO2/Vortex (or point it at an empty MO2 mod folder) and keep all nested subfolders intact. Do{" "}
            <span className="font-semibold text-slate-100">not</span> copy icons into{" "}
            <code className="font-mono text-sky-200">OIconForge/Auto/</code> — the SKSE plugin automatically finds your icons across every subfolder and never overwrites them when{" "}
            <code className="font-mono text-slate-200">OIconForge.ini</code> changes.
          </div>
        </div>

        <div className="flex flex-col gap-2 pt-1">
          <label className="flex items-center gap-2.5 cursor-pointer">
            <input
              type="checkbox"
              checked={draft.write_into_pack_dir}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  write_into_pack_dir: e.target.checked,
                }))
              }
              className="accent-amber-400 w-4 h-4"
            />
            <span className="text-xs text-slate-300">
              Write `.dds` directly into each source mod pack folder instead of
              the standalone output folder
            </span>
          </label>

          <label className="flex items-center gap-2.5 cursor-pointer">
            <input
              type="checkbox"
              checked={draft.save_overrides_per_pack}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  save_overrides_per_pack: e.target.checked,
                }))
              }
              className="accent-amber-400 w-4 h-4"
            />
            <span className="text-xs text-slate-300">
              Save scene overrides directly into each pack&apos;s{" "}
              <code className="text-amber-300">
                SKSE\Plugins\OIconForge\overrides\&lt;Pack&gt;.json
              </code>{" "}
              (default — uncheck to save into central{" "}
              <code className="text-slate-400">oiconforge_overrides.json</code>)
            </span>
          </label>

          <label className="flex items-center gap-2.5 cursor-pointer">
            <input
              type="checkbox"
              checked={draft.export_png}
              onChange={(e) =>
                setDraft((d) => ({ ...d, export_png: e.target.checked }))
              }
              className="accent-amber-400 w-4 h-4"
            />
            <span className="text-xs text-slate-300">
              Also save side-by-side `.png` preview copies next to each `.dds`
            </span>
          </label>
        </div>
      </section>

      {saveErr && (
        <div className="rounded-xl bg-red-500/12 border border-red-400/30 p-3 text-xs text-red-200">
          {saveErr}
        </div>
      )}

      {/* Footer */}
      <div className="pt-4 border-t border-white/[0.07] flex items-center justify-end gap-2">
        <button
          onClick={onClose}
          className="h-9 px-4 rounded-xl bg-white/[0.05] hover:bg-white/[0.1] text-xs text-slate-300 cursor-pointer"
        >
          Cancel
        </button>
        <button
          onClick={handleSave}
          disabled={saving}
          className="h-9 px-5 rounded-xl bg-gradient-to-b from-[#f6d57a] to-[#d99b2a] text-[#101318] text-xs font-semibold flex items-center gap-2 hover:brightness-110 transition cursor-pointer disabled:opacity-50"
        >
          {saving && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
          <span>Save Settings</span>
        </button>
      </div>
    </ModalShell>
  );
}

/* ========================================================================== */
/* Per-Pack Overrides Splitter & Exporter Modal                               */
/* ========================================================================== */

function cleanPackFileStem(name: string): string {
  const trimmed = name
    .replace(/ Deployed$/i, "")
    .replace(/_Deployed$/i, "")
    .trim();
  const safe = (trimmed || name).replace(/[<>:"/\\|?*]/g, "_").trim();
  return safe || "Pack";
}

export function OverridesExportModal({
  config,
  library,
  overrides,
  onClose,
  onComplete,
}: {
  config: AppConfig;
  library: LibraryDto;
  overrides: OverrideStore;
  onClose: () => void;
  onComplete: (msg: string, res: ExportOverridesResult) => void;
}) {
  const packSummaries = useMemo(() => {
    return library.packs.map((pack, packIdx) => {
      const seen = new Set<string>();
      for (const sc of library.scenes) {
        if (sc.pack_index !== packIdx) continue;
        if (getSceneOverride(overrides, sc)) {
          seen.add(sc.stem.trim().toLowerCase());
        }
      }
      const stem = cleanPackFileStem(pack.name);
      return {
        packIdx,
        name: pack.name,
        rootDir: pack.root_dir,
        fileName: `${stem}.json`,
        overrideCount: seen.size,
      };
    });
  }, [library.packs, library.scenes, overrides]);

  const packsWithOverrides = useMemo(
    () => packSummaries.filter((p) => p.overrideCount > 0),
    [packSummaries],
  );

  const [selectedPackIdxs, setSelectedPackIdxs] = useState<number[]>(() =>
    packsWithOverrides.map((p) => p.packIdx),
  );
  const [inPlace, setInPlace] = useState(true);
  const [pruneCentral, setPruneCentral] = useState(true);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<ExportOverridesResult | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const togglePack = (idx: number) => {
    setSelectedPackIdxs((prev) =>
      prev.includes(idx) ? prev.filter((i) => i !== idx) : [...prev, idx],
    );
  };

  const selectedOverrideTotal = useMemo(
    () =>
      packsWithOverrides
        .filter((p) => selectedPackIdxs.includes(p.packIdx))
        .reduce((acc, p) => acc + p.overrideCount, 0),
    [packsWithOverrides, selectedPackIdxs],
  );

  const handleExport = async () => {
    if (selectedPackIdxs.length === 0) return;
    setBusy(true);
    setErr(null);
    setResult(null);
    try {
      const res = await api.exportOverridesPerPack(
        selectedPackIdxs,
        inPlace,
        pruneCentral,
      );
      const prunePart =
        res.pruned_from_central > 0
          ? `, pruned ${res.pruned_from_central} from central`
          : "";
      const msg = `Exported ${res.total_exported} override(s) across ${res.packs.length} pack(s) (${res.unmatched_count} unmatched kept${prunePart}).`;
      setResult(res);
      onComplete(msg, res);
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <ModalShell
      title="Split & Export Per-Pack Overrides"
      subtitle="Bundle curated camera, pose & badge overrides separately inside each animation pack for SKSE OIconForge.dll"
      icon={<FolderOutput className="w-4 h-4 text-amber-300" />}
      onClose={onClose}
    >
      <div className="rounded-xl bg-amber-400/[0.07] border border-amber-400/25 p-3 text-[11.5px] text-amber-100/90 leading-relaxed">
        <strong>OIconForge.dll</strong> automatically discovers and merges every{" "}
        <code className="text-amber-300">
          SKSE\Plugins\OIconForge\overrides\*.json
        </code>{" "}
        file across all installed mods (loose or BSA-packed) with zero file
        conflicts.
      </div>

      {/* Pack Checklist */}
      <div className="space-y-1.5">
        <div className="flex items-center justify-between">
          <label className="text-xs font-medium text-slate-300">
            Packs with Matched Overrides ({packsWithOverrides.length})
          </label>
          {packsWithOverrides.length > 1 && (
            <button
              type="button"
              onClick={() =>
                setSelectedPackIdxs(
                  selectedPackIdxs.length === packsWithOverrides.length
                    ? []
                    : packsWithOverrides.map((p) => p.packIdx),
                )
              }
              className="text-[11px] text-amber-300 hover:underline cursor-pointer"
            >
              {selectedPackIdxs.length === packsWithOverrides.length
                ? "Deselect All"
                : "Select All"}
            </button>
          )}
        </div>

        {packsWithOverrides.length === 0 ? (
          <div className="rounded-xl bg-[#0d1018] border border-white/[0.07] p-4 text-xs text-slate-400 text-center">
            No saved scene overrides match the currently scanned packs.
          </div>
        ) : (
          <div className="space-y-1.5 max-h-[200px] overflow-y-auto pr-1">
            {packsWithOverrides.map((p) => {
              const checked = selectedPackIdxs.includes(p.packIdx);
              return (
                <label
                  key={p.packIdx}
                  className={`px-3 py-2 rounded-xl border text-xs flex items-center justify-between gap-2 transition cursor-pointer ${
                    checked
                      ? "bg-amber-400/10 border-amber-400/40 text-white"
                      : "bg-[#0d1018] border-white/[0.07] text-slate-400 hover:border-white/[0.15]"
                  }`}
                >
                  <div className="flex items-center gap-2.5 min-w-0">
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => togglePack(p.packIdx)}
                      className="accent-amber-400 w-3.5 h-3.5 shrink-0"
                    />
                    <div className="min-w-0">
                      <div className="font-medium truncate">{p.name}</div>
                      <div className="text-[10.5px] font-mono text-slate-400 truncate">
                        → SKSE\Plugins\OIconForge\overrides\{p.fileName}
                      </div>
                    </div>
                  </div>
                  <span className="font-mono text-[11px] text-amber-300 shrink-0">
                    {p.overrideCount} scenes
                  </span>
                </label>
              );
            })}
          </div>
        )}
      </div>

      {/* Destination Mode */}
      <div className="space-y-2">
        <label className="flex items-start gap-2.5 p-3 rounded-xl bg-[#0d1018] border border-white/[0.07] cursor-pointer">
          <input
            type="radio"
            checked={inPlace}
            onChange={() => {
              setInPlace(true);
              setPruneCentral(true);
            }}
            className="mt-0.5 accent-amber-400"
          />
          <div>
            <div className="text-xs font-semibold text-white">
              Write Directly Into Each Pack Folder (Recommended for Pack Release)
            </div>
            <div className="text-[11px] text-slate-400 mt-0.5">
              Writes{" "}
              <code className="text-amber-300">
                &lt;pack&gt;\SKSE\Plugins\OIconForge\overrides\&lt;Pack&gt;.json
              </code>{" "}
              so each mod ships its own standalone override file.
            </div>
          </div>
        </label>

        <label className="flex items-start gap-2.5 p-3 rounded-xl bg-[#0d1018] border border-white/[0.07] cursor-pointer">
          <input
            type="radio"
            checked={!inPlace}
            onChange={() => {
              setInPlace(false);
              setPruneCentral(false);
            }}
            className="mt-0.5 accent-sky-400"
          />
          <div>
            <div className="text-xs font-semibold text-white">
              Safe Staging Export Copy
            </div>
            <div className="text-[11px] text-slate-400 mt-0.5">
              Writes all split files into{" "}
              <code className="text-slate-300">
                {config.output_root}\Overrides_Export\SKSE\Plugins\OIconForge\overrides\
              </code>{" "}
              without touching source pack folders.
            </div>
          </div>
        </label>

        <label className="flex items-start gap-2.5 p-3 rounded-xl bg-white/[0.025] border border-white/[0.08] cursor-pointer">
          <input
            type="checkbox"
            checked={pruneCentral}
            onChange={(e) => setPruneCentral(e.target.checked)}
            className="mt-0.5 accent-amber-400 w-4 h-4 rounded"
          />
          <div>
            <div className="text-xs font-medium text-slate-200">
              Prune exported keys from central{" "}
              <code className="text-amber-300">oiconforge_overrides.json</code>
            </div>
            <div className="text-[11px] text-slate-400 mt-0.5">
              Keeps per-pack files as the single source of truth without stale
              duplicates (any unmatched keys from other packs stay intact in
              central).
            </div>
          </div>
        </label>
      </div>

      {err && (
        <div className="rounded-xl bg-red-500/12 border border-red-400/30 p-3 text-xs text-red-200">
          {err}
        </div>
      )}

      {result && (
        <div className="rounded-xl bg-emerald-500/12 border border-emerald-400/30 p-3 text-xs text-emerald-200 space-y-1.5">
          <div className="flex items-center gap-2 font-medium">
            <CheckCircle2 className="w-4 h-4 shrink-0" />
            <span>
              Exported {result.total_exported} override(s) across{" "}
              {result.packs.length} pack(s)
              {result.pruned_from_central > 0
                ? ` · pruned ${result.pruned_from_central} from central`
                : ""}
              {result.unmatched_count > 0
                ? ` · ${result.unmatched_count} unmatched kept`
                : ""}
            </span>
          </div>
          <div className="font-mono text-[10.5px] text-emerald-100/80 space-y-0.5 pl-6 max-h-[110px] overflow-y-auto">
            {result.packs.map((p) => (
              <div key={p.file_path} className="truncate" title={p.file_path}>
                {p.file_name} ({p.override_count}) → {p.file_path}
              </div>
            ))}
          </div>
        </div>
      )}

      <div className="pt-3 border-t border-white/[0.07] flex justify-end gap-2">
        <button
          onClick={onClose}
          className="h-9 px-4 rounded-xl bg-white/[0.05] hover:bg-white/[0.1] text-xs text-slate-300 cursor-pointer"
        >
          Close
        </button>
        <button
          onClick={handleExport}
          disabled={busy || selectedPackIdxs.length === 0}
          className="h-9 px-5 rounded-xl bg-gradient-to-b from-[#f6d57a] to-[#d99b2a] text-[#101318] text-xs font-semibold flex items-center gap-2 hover:brightness-110 transition cursor-pointer disabled:opacity-45"
        >
          {busy ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin" />
          ) : (
            <FolderOutput className="w-3.5 h-3.5" />
          )}
          <span>
            {busy
              ? "Exporting..."
              : `Export ${selectedOverrideTotal} Overrides (${selectedPackIdxs.length} Pack${selectedPackIdxs.length === 1 ? "" : "s"})`}
          </span>
        </button>
      </div>
    </ModalShell>
  );
}
