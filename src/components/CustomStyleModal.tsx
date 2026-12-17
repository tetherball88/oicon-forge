import { useEffect, useRef, useState } from "react";
import {
  Check,
  Copy,
  Download,
  FolderOutput,
  Palette,
  Plus,
  Sparkles,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { api, type ThemeFramePayload } from "../api";
import {
  CUSTOM_STYLE_TEMPLATES,
  sanitizeStyleSlug,
  type ActivityBadgeOverride,
  type CameraOverride,
  type CustomStyleMode,
  type CustomStyleSpec,
  type IntentBadgeOverride,
  type SceneDto,
} from "../types";
import { RgbaCanvas } from "./RgbaCanvas";

interface CustomStyleModalProps {
  customStyles: CustomStyleSpec[];
  selectedCustomStyles: string[];
  initialEditId?: string | null;
  previewScene: SceneDto | null;
  timeNorm: number;
  camera: CameraOverride | null;
  actorSosBends: Record<number, number>;
  showSchlong: boolean | null;
  showAnimObjects: boolean | null;
  hiddenAnimObjects: string[];
  showFurniture: boolean | null;
  showMagicBadge: boolean | null;
  showClimaxBadge: boolean | null;
  showPackBadge: boolean | null;
  intentBadge: IntentBadgeOverride | null;
  activityBadge: ActivityBadgeOverride | null;
  secondaryActivityBadge: ActivityBadgeOverride | null;
  engineOk: boolean;
  onClose: () => void;
  onSaveStyles: (
    nextStyles: CustomStyleSpec[],
    nextSelectedIds: string[],
  ) => Promise<void>;
}

const MODE_OPTIONS: { value: CustomStyleMode; label: string; hint: string }[] = [
  {
    value: "SolidOutlined",
    label: "Solid + Outline",
    hint: "Filled gradient silhouettes with 3D shading & crisp outlines (OStim / Clay)",
  },
  {
    value: "LuminousTubes",
    label: "Luminous Neon",
    hint: "Glowing contour tubes with inner/outer bloom (Neon / Skyrim Gold)",
  },
  {
    value: "VectorInk",
    label: "Vector Ink",
    hint: "Clean flat vector / manuscript contour lines (Minimal / Parchment)",
  },
];

function makeUniqueId(baseName: string, existing: CustomStyleSpec[], ignoreId?: string): string {
  const base = sanitizeStyleSlug(baseName);
  const taken = new Set(existing.filter((s) => s.id !== ignoreId).map((s) => s.id));
  if (!taken.has(base)) return base;
  let n = 2;
  while (taken.has(`${base}-${n}`)) n++;
  return `${base}-${n}`;
}

function ColorField({
  label,
  value,
  onChange,
  nullable = false,
}: {
  label: string;
  value: string | null;
  onChange: (next: string | null) => void;
  nullable?: boolean;
}) {
  const hex = value || "#090a0d";
  const enabled = !nullable || (value !== null && value.trim() !== "");
  return (
    <div className="flex items-center justify-between gap-2 py-1">
      <label className="text-[11.5px] text-slate-300 flex items-center gap-1.5">
        {nullable && (
          <input
            type="checkbox"
            checked={enabled}
            onChange={(e) => onChange(e.target.checked ? hex : null)}
            className="accent-amber-400 w-3.5 h-3.5 rounded"
          />
        )}
        <span>{label}</span>
      </label>
      <div className={`flex items-center gap-1.5 ${!enabled ? "opacity-40 pointer-events-none" : ""}`}>
        <input
          type="color"
          value={/^#[0-9a-fA-F]{6}$/.test(hex) ? hex : "#090a0d"}
          onChange={(e) => onChange(e.target.value)}
          className="w-7 h-7 rounded-md bg-transparent border border-white/[0.15] cursor-pointer p-0.5"
        />
        <input
          type="text"
          value={enabled ? hex : "None"}
          onChange={(e) => onChange(e.target.value)}
          className="w-[78px] h-7 px-2 rounded-md bg-[#0b0d13] border border-white/[0.09] text-[11px] font-mono text-slate-200 outline-none focus:border-amber-400/50"
        />
      </div>
    </div>
  );
}

export function CustomStyleModal({
  customStyles,
  selectedCustomStyles,
  initialEditId,
  previewScene,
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
  engineOk,
  onClose,
  onSaveStyles,
}: CustomStyleModalProps) {
  const [styles, setStyles] = useState<CustomStyleSpec[]>(() =>
    customStyles.map((s) => ({ ...s })),
  );
  const [selectedIds, setSelectedIds] = useState<string[]>([
    ...selectedCustomStyles,
  ]);
  const [activeId, setActiveId] = useState<string | null>(() => {
    if (initialEditId && customStyles.some((s) => s.id === initialEditId)) {
      return initialEditId;
    }
    return customStyles[0]?.id ?? null;
  });
  const [previewFrame, setPreviewFrame] = useState<ThemeFramePayload | null>(null);
  const [saving, setSaving] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [skseExport, setSkseExport] = useState<{
    file_path: string;
    style_id: string;
    ini_line: string;
  } | null>(null);
  const [copiedIni, setCopiedIni] = useState(false);
  const reqIdRef = useRef(0);

  const activeStyle = styles.find((s) => s.id === activeId) ?? null;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  // Live preview of the currently edited custom style on the active scene
  useEffect(() => {
    if (!activeStyle || !previewScene || !previewScene.has_all_hkx || !engineOk) {
      setPreviewFrame(null);
      return;
    }
    const myReq = ++reqIdRef.current;
    const timer = window.setTimeout(async () => {
      try {
        const frame = await api.renderCustomStylePreview(
          previewScene.index,
          activeStyle,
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
          false,
        );
        if (reqIdRef.current === myReq) {
          setPreviewFrame(frame);
        }
      } catch {
        if (reqIdRef.current === myReq) {
          setPreviewFrame(null);
        }
      }
    }, 65);
    return () => window.clearTimeout(timer);
  }, [
    activeStyle,
    previewScene?.index,
    previewScene?.has_all_hkx,
    engineOk,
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

  const createFromTemplate = (templateName: string) => {
    const tpl = CUSTOM_STYLE_TEMPLATES[templateName] ?? CUSTOM_STYLE_TEMPLATES["OStim Classic"];
    const name = `Custom ${templateName}`;
    const id = makeUniqueId(name, styles);
    const created: CustomStyleSpec = { id, name, ...tpl };
    setStyles((prev) => [...prev, created]);
    setSelectedIds((prev) => (prev.includes(id) ? prev : [...prev, id]));
    setActiveId(id);
    setStatusMsg(null);
  };

  const updateActive = (patch: Partial<CustomStyleSpec>) => {
    if (!activeId) return;
    setStyles((prev) =>
      prev.map((s) => (s.id === activeId ? { ...s, ...patch } : s)),
    );
  };

  const renameActive = (newName: string) => {
    if (!activeId) return;
    setStyles((prev) =>
      prev.map((s) => (s.id === activeId ? { ...s, name: newName } : s)),
    );
  };

  const updateActiveSlug = (rawSlug: string) => {
    if (!activeId) return;
    const clean = makeUniqueId(rawSlug, styles, activeId);
    setStyles((prev) =>
      prev.map((s) => (s.id === activeId ? { ...s, id: clean } : s)),
    );
    setSelectedIds((prev) => prev.map((id) => (id === activeId ? clean : id)));
    setActiveId(clean);
  };

  const duplicateActive = () => {
    if (!activeStyle) return;
    const name = `${activeStyle.name} Copy`;
    const id = makeUniqueId(name, styles);
    const copy: CustomStyleSpec = { ...activeStyle, id, name };
    setStyles((prev) => [...prev, copy]);
    setSelectedIds((prev) => [...prev, id]);
    setActiveId(id);
  };

  const deleteActive = () => {
    if (!activeId) return;
    const next = styles.filter((s) => s.id !== activeId);
    setStyles(next);
    setSelectedIds((prev) => prev.filter((id) => id !== activeId));
    setActiveId(next[0]?.id ?? null);
  };

  const exportJson = async () => {
    if (!activeStyle) return;
    try {
      await navigator.clipboard.writeText(JSON.stringify(activeStyle, null, 2));
      setStatusMsg("Copied style JSON to clipboard.");
    } catch {
      setStatusMsg("Could not access clipboard.");
    }
  };

  const exportForSkse = async (pickCustomFolder: boolean) => {
    if (!activeStyle) return;
    try {
      let destRoot: string | null = null;
      if (pickCustomFolder) {
        const picked = await api.pickFolder();
        if (!picked) return;
        destRoot = picked;
      }
      const res = await api.exportCustomStyleForSkse(activeStyle, destRoot);
      setSkseExport(res);
      setCopiedIni(false);
      setStatusMsg(`Exported SKSE style file: ${res.file_path}`);
    } catch (e) {
      setStatusMsg(`SKSE export failed: ${e}`);
    }
  };

  const importJson = async () => {
    try {
      const text = await navigator.clipboard.readText();
      const parsed = JSON.parse(text) as Partial<CustomStyleSpec>;
      if (!parsed || typeof parsed !== "object" || !parsed.mode) {
        setStatusMsg("Clipboard does not contain a valid custom style JSON.");
        return;
      }
      const name = (parsed.name || "Imported Style").trim();
      const id = makeUniqueId(parsed.id || name, styles);
      const base = CUSTOM_STYLE_TEMPLATES["OStim Classic"];
      const imported: CustomStyleSpec = {
        ...base,
        ...parsed,
        id,
        name,
      };
      setStyles((prev) => [...prev, imported]);
      setSelectedIds((prev) => (prev.includes(id) ? prev : [...prev, id]));
      setActiveId(id);
      setStatusMsg(`Imported "${name}".`);
    } catch {
      setStatusMsg("Failed to parse custom style JSON from clipboard.");
    }
  };

  const handleSave = async () => {
    setSaving(true);
    setStatusMsg(null);
    try {
      // Ensure every style has a valid unique slug
      const normalized: CustomStyleSpec[] = [];
      const idMap = new Map<string, string>();
      for (const s of styles) {
        const cleanId = makeUniqueId(s.id || s.name, normalized);
        idMap.set(s.id, cleanId);
        normalized.push({
          ...s,
          id: cleanId,
          name: s.name.trim() || cleanId,
        });
      }
      const nextSelected = selectedIds
        .map((id) => idMap.get(id) ?? id)
        .filter((id) => normalized.some((s) => s.id === id));
      await onSaveStyles(normalized, nextSelected);
      onClose();
    } catch (e) {
      setStatusMsg(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[920px] max-h-[90vh] rounded-2xl bg-[#131722] border border-white/[0.11] shadow-[0_30px_80px_rgba(0,0,0,0.8)] flex flex-col overflow-hidden"
      >
        {/* Header */}
        <div className="px-5 py-3.5 border-b border-white/[0.07] flex items-center justify-between gap-3 bg-[#10131c]">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-amber-400/15 border border-amber-400/30 flex items-center justify-center">
              <Palette className="w-4 h-4 text-amber-300" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-white">
                Custom Icon Drawing Styles
              </h2>
              <p className="text-[11px] text-slate-400">
                Design your own palettes, outline thickness, shading &amp; glow — saved and forged just like built-in themes
              </p>
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={importJson}
              title="Import a custom style JSON from clipboard"
              className="h-8 px-2.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] text-slate-200 flex items-center gap-1.5 cursor-pointer"
            >
              <Upload className="w-3.5 h-3.5 text-sky-300" />
              Import JSON
            </button>
            <button
              onClick={onClose}
              className="w-8 h-8 rounded-lg hover:bg-white/[0.08] text-slate-400 hover:text-white flex items-center justify-center transition cursor-pointer"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Body: Left list + Right editor & live preview */}
        <div className="flex-1 min-h-0 flex overflow-hidden">
          {/* Left Sidebar: Saved Custom Styles & Templates */}
          <aside className="w-[230px] shrink-0 border-r border-white/[0.07] bg-[#0e1119] p-3 flex flex-col gap-3 overflow-y-auto">
            <div className="space-y-1.5">
              <div className="text-[10px] uppercase tracking-wider font-semibold text-slate-500 px-1">
                Your Styles ({styles.length})
              </div>
              {styles.length === 0 ? (
                <div className="text-[11px] text-slate-500 px-2 py-3 rounded-lg bg-white/[0.02] border border-dashed border-white/[0.08] text-center">
                  No custom styles yet. Pick a template below to create one.
                </div>
              ) : (
                <div className="space-y-1">
                  {styles.map((s) => {
                    const isAct = s.id === activeId;
                    const isChecked = selectedIds.includes(s.id);
                    return (
                      <div
                        key={s.id}
                        onClick={() => setActiveId(s.id)}
                        className={`px-2 py-1.5 rounded-lg border flex items-center gap-2 cursor-pointer transition ${
                          isAct
                            ? "bg-amber-400/12 border-amber-400/40 text-white"
                            : "bg-white/[0.02] border-transparent text-slate-300 hover:bg-white/[0.05]"
                        }`}
                      >
                        <input
                          type="checkbox"
                          checked={isChecked}
                          onClick={(e) => e.stopPropagation()}
                          onChange={(e) => {
                            setSelectedIds((prev) =>
                              e.target.checked
                                ? [...prev, s.id]
                                : prev.filter((id) => id !== s.id),
                            );
                          }}
                          title="Enable for preview & forging"
                          className="accent-amber-400 w-3.5 h-3.5 rounded shrink-0"
                        />
                        <span
                          className="w-3.5 h-3.5 rounded-full shrink-0 ring-1 ring-black/40"
                          style={{
                            background: `linear-gradient(135deg, ${s.male_primary} 50%, ${s.female_primary} 50%)`,
                          }}
                        />
                        <div className="min-w-0 flex-1">
                          <div className="text-xs font-medium truncate">{s.name}</div>
                          <div className="text-[10px] font-mono text-slate-500 truncate">
                            {s.id}
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            <div className="space-y-1.5 pt-2 border-t border-white/[0.07]">
              <div className="text-[10px] uppercase tracking-wider font-semibold text-slate-500 px-1 flex items-center gap-1">
                <Plus className="w-3 h-3 text-amber-400" />
                New From Template
              </div>
              <div className="grid grid-cols-1 gap-1">
                {Object.entries(CUSTOM_STYLE_TEMPLATES).map(([tName, tpl]) => (
                  <button
                    key={tName}
                    type="button"
                    onClick={() => createFromTemplate(tName)}
                    className="w-full px-2 py-1.5 rounded-lg bg-white/[0.03] hover:bg-white/[0.08] border border-white/[0.06] text-left flex items-center gap-2 text-[11.5px] text-slate-200 transition cursor-pointer"
                  >
                    <span
                      className="w-3 h-3 rounded-full shrink-0 ring-1 ring-black/40"
                      style={{
                        background: `linear-gradient(135deg, ${tpl.male_primary} 50%, ${tpl.female_primary} 50%)`,
                      }}
                    />
                    <span className="truncate">{tName}</span>
                  </button>
                ))}
              </div>
            </div>
          </aside>

          {/* Right Editor */}
          <div className="flex-1 min-w-0 overflow-y-auto p-5">
            {!activeStyle ? (
              <div className="h-full flex flex-col items-center justify-center text-center gap-3 py-12">
                <Sparkles className="w-8 h-8 text-amber-400/70" />
                <div className="text-sm font-medium text-slate-200">
                  Create your first custom drawing style
                </div>
                <p className="text-xs text-slate-400 max-w-sm">
                  Choose any template on the left to customize actor colors, background gradients, outline thickness, 3D shading, or neon bloom.
                </p>
                <button
                  type="button"
                  onClick={() => createFromTemplate("OStim Classic")}
                  className="h-9 px-4 rounded-lg bg-amber-400 hover:bg-amber-300 text-[#11131a] text-xs font-semibold flex items-center gap-1.5 cursor-pointer"
                >
                  <Plus className="w-3.5 h-3.5" />
                  New Custom Style
                </button>
              </div>
            ) : (
              <div className="space-y-4">
                {/* Top row: Live Preview + Name/Mode/Actions */}
                <div className="flex flex-col sm:flex-row gap-4 items-start">
                  {/* Live Preview Box */}
                  <div className="shrink-0 flex flex-col items-center gap-1.5">
                    <div
                      className="w-[156px] h-[156px] rounded-xl overflow-hidden border border-white/[0.12] flex items-center justify-center shadow-lg"
                      style={{ backgroundColor: activeStyle.bg_top }}
                    >
                      {previewFrame ? (
                        <RgbaCanvas
                          width={previewFrame.width}
                          height={previewFrame.height}
                          rgba={previewFrame.rgba}
                          className="w-[156px] h-[156px] block"
                        />
                      ) : (
                        <div className="text-[11px] text-slate-400 text-center px-3">
                          {previewScene
                            ? "Rendering preview..."
                            : "Select a scene in Studio for live preview"}
                        </div>
                      )}
                    </div>
                    <span className="text-[10px] font-mono text-slate-500">
                      OIconForge/{activeStyle.id}/...
                    </span>
                  </div>

                  {/* Identity & Mode */}
                  <div className="flex-1 min-w-0 space-y-3 w-full">
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                      <div className="space-y-1">
                        <label className="text-[11px] text-slate-400">Style Name</label>
                        <input
                          value={activeStyle.name}
                          onChange={(e) => renameActive(e.target.value)}
                          className="w-full h-8 px-2.5 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-xs text-white outline-none focus:border-amber-400/50"
                        />
                      </div>
                      <div className="space-y-1">
                        <label className="text-[11px] text-slate-400">
                          Folder Slug (output subfolder)
                        </label>
                        <input
                          value={activeStyle.id}
                          onChange={(e) => updateActiveSlug(e.target.value)}
                          className="w-full h-8 px-2.5 rounded-lg bg-[#0b0d13] border border-white/[0.09] text-xs font-mono text-amber-200 outline-none focus:border-amber-400/50"
                        />
                      </div>
                    </div>

                    <div className="space-y-1">
                      <label className="text-[11px] text-slate-400">Drawing Mode</label>
                      <div className="grid grid-cols-3 gap-1.5">
                        {MODE_OPTIONS.map((m) => (
                          <button
                            key={m.value}
                            type="button"
                            title={m.hint}
                            onClick={() => updateActive({ mode: m.value })}
                            className={`h-8 px-2 rounded-lg text-[11px] font-medium border transition cursor-pointer ${
                              activeStyle.mode === m.value
                                ? "bg-amber-400/20 border-amber-400/45 text-amber-200"
                                : "bg-[#0b0d13] border-white/[0.08] text-slate-400 hover:text-slate-200"
                            }`}
                          >
                            {m.label}
                          </button>
                        ))}
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5 pt-0.5 flex-wrap">
                      <button
                        type="button"
                        onClick={() => exportForSkse(false)}
                        title="Export SKSE/Plugins/OIconForge/styles/<slug>.json into your Output Folder so OIconForge.dll can auto-forge with this style in-game"
                        className="h-7 px-2.5 rounded-md bg-emerald-500/15 hover:bg-emerald-500/25 border border-emerald-400/35 text-[11px] font-medium text-emerald-200 flex items-center gap-1 cursor-pointer"
                      >
                        <FolderOutput className="w-3 h-3" />
                        Export for SKSE
                      </button>
                      <button
                        type="button"
                        onClick={() => exportForSkse(true)}
                        title="Pick a mod folder (or Skyrim Data/) to export SKSE/Plugins/OIconForge/styles/<slug>.json into"
                        className="h-7 px-2.5 rounded-md bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] text-slate-200 flex items-center gap-1 cursor-pointer"
                      >
                        To Folder...
                      </button>
                      <button
                        type="button"
                        onClick={duplicateActive}
                        className="h-7 px-2.5 rounded-md bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] text-slate-200 flex items-center gap-1 cursor-pointer"
                      >
                        <Copy className="w-3 h-3" />
                        Duplicate
                      </button>
                      <button
                        type="button"
                        onClick={exportJson}
                        className="h-7 px-2.5 rounded-md bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-[11px] text-slate-200 flex items-center gap-1 cursor-pointer"
                      >
                        <Download className="w-3 h-3" />
                        Copy JSON
                      </button>
                      <button
                        type="button"
                        onClick={deleteActive}
                        className="h-7 px-2.5 rounded-md bg-red-500/10 hover:bg-red-500/20 border border-red-400/30 text-[11px] text-red-200 flex items-center gap-1 cursor-pointer ml-auto"
                      >
                        <Trash2 className="w-3 h-3" />
                        Delete
                      </button>
                    </div>
                  </div>
                </div>

                {skseExport && (
                  <div className="rounded-xl bg-emerald-500/[0.08] border border-emerald-400/30 p-3 space-y-1.5 text-[11px]">
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold text-emerald-200">
                        Ready for OIconForge SKSE Plugin
                      </span>
                      <button
                        type="button"
                        onClick={async () => {
                          try {
                            await navigator.clipboard.writeText(skseExport.ini_line);
                            setCopiedIni(true);
                          } catch {}
                        }}
                        className="h-6 px-2 rounded-md bg-emerald-500/20 hover:bg-emerald-500/30 border border-emerald-400/35 text-[10.5px] text-emerald-100 flex items-center gap-1 cursor-pointer"
                      >
                        {copiedIni ? (
                          <Check className="w-3 h-3" />
                        ) : (
                          <Copy className="w-3 h-3" />
                        )}
                        Copy INI Line
                      </button>
                    </div>
                    <div className="font-mono text-[10.5px] text-slate-300 break-all">
                      Saved: {skseExport.file_path}
                    </div>
                    <div className="text-slate-300 leading-relaxed">
                      Enable your Output Folder as a mod in MO2/Vortex and set{" "}
                      <code className="px-1.5 py-0.5 rounded bg-black/40 text-amber-200 font-mono">
                        {skseExport.ini_line}
                      </code>{" "}
                      in <code className="text-slate-200 font-mono">OIconForge.ini</code>. The SKSE plugin will automatically forge all packs in-game using this custom style and your active Skyrim bodies.
                    </div>
                  </div>
                )}

                {/* Colors Grid */}
                <div className="grid grid-cols-1 md:grid-cols-2 gap-x-6 gap-y-1 pt-3 border-t border-white/[0.07]">
                  <div className="space-y-0.5">
                    <div className="text-[10.5px] uppercase tracking-wider font-semibold text-slate-500 mb-1">
                      Actors &amp; Props
                    </div>
                    <ColorField
                      label="Male Primary"
                      value={activeStyle.male_primary}
                      onChange={(v) => v && updateActive({ male_primary: v })}
                    />
                    <ColorField
                      label="Male Secondary / Glow"
                      value={activeStyle.male_secondary}
                      onChange={(v) => v && updateActive({ male_secondary: v })}
                    />
                    <ColorField
                      label="Female Primary"
                      value={activeStyle.female_primary}
                      onChange={(v) => v && updateActive({ female_primary: v })}
                    />
                    <ColorField
                      label="Female Secondary / Glow"
                      value={activeStyle.female_secondary}
                      onChange={(v) => v && updateActive({ female_secondary: v })}
                    />
                    <ColorField
                      label="AnimObject Props"
                      value={activeStyle.prop_color}
                      onChange={(v) => v && updateActive({ prop_color: v })}
                    />
                    <ColorField
                      label="Furniture"
                      value={activeStyle.furniture_color}
                      onChange={(v) => v && updateActive({ furniture_color: v })}
                    />
                  </div>

                  <div className="space-y-0.5">
                    <div className="text-[10.5px] uppercase tracking-wider font-semibold text-slate-500 mb-1">
                      Canvas &amp; Outlines
                    </div>
                    <ColorField
                      label="Background Top"
                      value={activeStyle.bg_top}
                      onChange={(v) => v && updateActive({ bg_top: v })}
                    />
                    <ColorField
                      label="Background Bottom"
                      value={activeStyle.bg_bottom}
                      onChange={(v) => v && updateActive({ bg_bottom: v })}
                    />
                    <ColorField
                      label="Tile Border"
                      value={activeStyle.border_color}
                      nullable
                      onChange={(v) => updateActive({ border_color: v })}
                    />
                    {activeStyle.mode === "SolidOutlined" && (
                      <ColorField
                        label="Outline Color"
                        value={activeStyle.outline_color}
                        onChange={(v) => v && updateActive({ outline_color: v })}
                      />
                    )}
                    <label className="flex items-center gap-2 pt-2 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={activeStyle.light_bg}
                        onChange={(e) =>
                          updateActive({ light_bg: e.target.checked })
                        }
                        className="accent-amber-400 w-3.5 h-3.5 rounded"
                      />
                      <span className="text-[11.5px] text-slate-300">
                        Light background (use dark ink badges)
                      </span>
                    </label>
                  </div>
                </div>

                {/* Sliders */}
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 pt-3 border-t border-white/[0.07]">
                  <div className="space-y-1">
                    <div className="flex justify-between text-[11.5px]">
                      <span className="text-slate-300">Line / Outline Width</span>
                      <span className="font-mono text-amber-300">
                        {activeStyle.outline_width.toFixed(2)}×
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0.4}
                      max={2.0}
                      step={0.05}
                      value={activeStyle.outline_width}
                      onChange={(e) =>
                        updateActive({ outline_width: parseFloat(e.target.value) })
                      }
                      className="w-full accent-amber-400 cursor-pointer"
                    />
                  </div>

                  <div className="space-y-1">
                    <div className="flex justify-between text-[11.5px]">
                      <span className="text-slate-300">Line / Outline Strength</span>
                      <span className="font-mono text-amber-300">
                        {Math.round(activeStyle.outline_strength * 100)}%
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={1}
                      step={0.02}
                      value={activeStyle.outline_strength}
                      onChange={(e) =>
                        updateActive({
                          outline_strength: parseFloat(e.target.value),
                        })
                      }
                      className="w-full accent-amber-400 cursor-pointer"
                    />
                  </div>

                  {activeStyle.mode === "SolidOutlined" && (
                    <div className="space-y-1">
                      <div className="flex justify-between text-[11.5px]">
                        <span className="text-slate-300">
                          3D Shading (0% Flat Cel → 100% Clay)
                        </span>
                        <span className="font-mono text-amber-300">
                          {Math.round(activeStyle.shading_strength * 100)}%
                        </span>
                      </div>
                      <input
                        type="range"
                        min={0}
                        max={1}
                        step={0.05}
                        value={activeStyle.shading_strength}
                        onChange={(e) =>
                          updateActive({
                            shading_strength: parseFloat(e.target.value),
                          })
                        }
                        className="w-full accent-amber-400 cursor-pointer"
                      />
                    </div>
                  )}

                  {activeStyle.mode === "LuminousTubes" && (
                    <div className="space-y-1">
                      <div className="flex justify-between text-[11.5px]">
                        <span className="text-slate-300">Glow / Bloom Intensity</span>
                        <span className="font-mono text-amber-300">
                          {Math.round(activeStyle.glow_strength * 100)}%
                        </span>
                      </div>
                      <input
                        type="range"
                        min={0}
                        max={1.5}
                        step={0.05}
                        value={activeStyle.glow_strength}
                        onChange={(e) =>
                          updateActive({
                            glow_strength: parseFloat(e.target.value),
                          })
                        }
                        className="w-full accent-amber-400 cursor-pointer"
                      />
                    </div>
                  )}
                </div>
              </div>
            )}
          </div>
        </div>

        {/* Footer */}
        <div className="px-5 py-3 border-t border-white/[0.07] bg-[#10131c] flex items-center justify-between gap-3">
          <div className="text-xs text-amber-300 truncate">{statusMsg ?? ""}</div>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={onClose}
              className="h-9 px-3.5 rounded-lg bg-white/[0.05] hover:bg-white/[0.1] border border-white/[0.08] text-xs text-slate-300 cursor-pointer"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={saving}
              onClick={handleSave}
              className="h-9 px-4 rounded-lg bg-amber-400 hover:bg-amber-300 text-[#11131a] text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              {saving ? "Saving..." : "Save Custom Styles"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
