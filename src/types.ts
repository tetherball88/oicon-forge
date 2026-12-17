export type MeshTheme =
  | "Ostim"
  | "Neon"
  | "SkyrimGold"
  | "MinimalWhite"
  | "Parchment"
  | "Clay";

export type CustomStyleMode = "SolidOutlined" | "LuminousTubes" | "VectorInk";

export interface CustomStyleSpec {
  id: string;
  name: string;
  mode: CustomStyleMode;
  bg_top: string;
  bg_bottom: string;
  border_color: string | null;
  male_primary: string;
  male_secondary: string;
  female_primary: string;
  female_secondary: string;
  prop_color: string;
  furniture_color: string;
  outline_color: string;
  outline_width: number;
  outline_strength: number;
  shading_strength: number;
  glow_strength: number;
  light_bg: boolean;
}

export function sanitizeStyleSlug(raw: string): string {
  const slug = raw
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  const reserved = new Set([
    "auto",
    "ostim",
    "neon",
    "skyrim-gold",
    "minimal-white",
    "parchment",
    "clay",
    "shaded",
  ]);
  if (!slug) return "custom-style";
  return reserved.has(slug) ? `${slug}-custom` : slug;
}

export const CUSTOM_STYLE_TEMPLATES: Record<string, Omit<CustomStyleSpec, "id" | "name">> = {
  "OStim Classic": {
    mode: "SolidOutlined",
    bg_top: "#2a2b32",
    bg_bottom: "#0d0d11",
    border_color: "#090a0c",
    male_primary: "#68a8ff",
    male_secondary: "#386fd9",
    female_primary: "#e85ac4",
    female_secondary: "#ad2e8e",
    prop_color: "#ebc76b",
    furniture_color: "#857a70",
    outline_color: "#090a0d",
    outline_width: 1.0,
    outline_strength: 0.96,
    shading_strength: 0.28,
    glow_strength: 1.0,
    light_bg: false,
  },
  "Neon Cyber": {
    mode: "LuminousTubes",
    bg_top: "#14151a",
    bg_bottom: "#0c0d12",
    border_color: null,
    male_primary: "#2df5e6",
    male_secondary: "#0099ff",
    female_primary: "#ff4d82",
    female_secondary: "#d91670",
    prop_color: "#ffd966",
    furniture_color: "#8a94a6",
    outline_color: "#090a0d",
    outline_width: 1.0,
    outline_strength: 1.0,
    shading_strength: 0.45,
    glow_strength: 1.05,
    light_bg: false,
  },
  "Skyrim Gold": {
    mode: "LuminousTubes",
    bg_top: "#121317",
    bg_bottom: "#0a0b0e",
    border_color: "#2b2418",
    male_primary: "#b8c9dc",
    male_secondary: "#6e86a3",
    female_primary: "#ebc059",
    female_secondary: "#b87f24",
    prop_color: "#f2c97d",
    furniture_color: "#8f8575",
    outline_color: "#090a0d",
    outline_width: 0.95,
    outline_strength: 0.95,
    shading_strength: 0.45,
    glow_strength: 0.65,
    light_bg: false,
  },
  "Minimal Ink": {
    mode: "VectorInk",
    bg_top: "#15161a",
    bg_bottom: "#111216",
    border_color: null,
    male_primary: "#94a6be",
    male_secondary: "#6c7f99",
    female_primary: "#f2f4f8",
    female_secondary: "#c8ced9",
    prop_color: "#c7c2b3",
    furniture_color: "#7a828f",
    outline_color: "#090a0d",
    outline_width: 1.0,
    outline_strength: 0.95,
    shading_strength: 0.0,
    glow_strength: 0.0,
    light_bg: false,
  },
  "Aged Parchment": {
    mode: "VectorInk",
    bg_top: "#e2d4b0",
    bg_bottom: "#ccb98e",
    border_color: "#6b543a",
    male_primary: "#2c221b",
    male_secondary: "#4a382c",
    female_primary: "#8f2a38",
    female_secondary: "#661b26",
    prop_color: "#574529",
    furniture_color: "#705e45",
    outline_color: "#2c221b",
    outline_width: 1.0,
    outline_strength: 0.95,
    shading_strength: 0.0,
    glow_strength: 0.0,
    light_bg: true,
  },
  "Studio Clay": {
    mode: "SolidOutlined",
    bg_top: "#15161b",
    bg_bottom: "#15161b",
    border_color: null,
    male_primary: "#6e98b8",
    male_secondary: "#4d7494",
    female_primary: "#c87a8c",
    female_secondary: "#9e5668",
    prop_color: "#c7ad85",
    furniture_color: "#7a7570",
    outline_color: "#090a0d",
    outline_width: 0.68,
    outline_strength: 0.72,
    shading_strength: 0.95,
    glow_strength: 0.0,
    light_bg: false,
  },
};

export interface BodyPresetDto {
  mod_name: string;
  nif_path: string;
  enabled: boolean;
  is_mo2_winner: boolean;
  tags: string[];
}

export interface BodyPresetsDto {
  female: BodyPresetDto[];
  male: BodyPresetDto[];
}

export type Mo2ModFilter = "enabled_only" | "all" | "disabled_only";

export interface Mo2LibraryInfo {
  instance_dir: string;
  active_profile: string;
  ini_selected_profile: string | null;
  available_profiles: string[];
  filter: Mo2ModFilter;
  enabled_pack_count: number;
  disabled_pack_count: number;
  total_pack_count: number;
}

export interface ThemeMeta {
  id: MeshTheme;
  slug: string;
  label: string;
  desc: string;
  swatchA: string;
  swatchB: string;
  bg: string;
}

export const ALL_THEMES: ThemeMeta[] = [
  {
    id: "Ostim",
    slug: "ostim",
    label: "OStim Classic",
    desc: "Satin periwinkle & orchid silhouettes with crisp black outlines",
    swatchA: "#68a8ff",
    swatchB: "#e85ac4",
    bg: "#1a1c23",
  },
  {
    id: "Neon",
    slug: "neon",
    label: "Neon",
    desc: "Glowing mint-cyan & hot-pink glass tubes on deep charcoal",
    swatchA: "#2df5e6",
    swatchB: "#ff4d82",
    bg: "#14151a",
  },
  {
    id: "SkyrimGold",
    slug: "skyrim-gold",
    label: "Skyrim Gold",
    desc: "Nordic steel-silver & Imperial gold contours on obsidian",
    swatchA: "#b8c9dc",
    swatchB: "#ebc059",
    bg: "#121317",
  },
  {
    id: "MinimalWhite",
    slug: "minimal-white",
    label: "Minimal White",
    desc: "Clean Untarnished UI alabaster & slate vector lines",
    swatchA: "#94a6be",
    swatchB: "#f2f4f8",
    bg: "#15161a",
  },
  {
    id: "Parchment",
    slug: "parchment",
    label: "Parchment",
    desc: "Sepia & crimson manuscript ink on aged Skyrim parchment",
    swatchA: "#2c221b",
    swatchB: "#8f2a38",
    bg: "#dfd1ae",
  },
  {
    id: "Clay",
    slug: "clay",
    label: "Studio Clay",
    desc: "Muted dusty-blue & rose 3D studio figures, zero neon",
    swatchA: "#6e98b8",
    swatchB: "#c87a8c",
    bg: "#15161b",
  },
];

export const THEME_BY_ID: Record<MeshTheme, ThemeMeta> = Object.fromEntries(
  ALL_THEMES.map((t) => [t.id, t]),
) as Record<MeshTheme, ThemeMeta>;

export interface CameraOverride {
  azimuth_deg: number;
  elevation_deg: number;
  zoom: number;
  pan_x: number;
  pan_y: number;
  /** When true, only azimuth/elevation are locked while zoom & pan track Body Focus / Auto Framing. */
  auto_frame?: boolean;
}

export type IntentBadge =
  | "romantic"
  | "lustful"
  | "platonic"
  | "transactional"
  | "dom"
  | "aggressive";

export type IntentBadgeOverride = "off" | IntentBadge;

export const INTENT_META: Record<
  IntentBadge,
  { label: string; symbol: string; pillClass: string }
> = {
  romantic: {
    label: "Romantic",
    symbol: "♥",
    pillClass: "bg-rose-400/15 border-rose-400/35 text-rose-200",
  },
  lustful: {
    label: "Lustful",
    symbol: "🔥",
    pillClass: "bg-orange-400/15 border-orange-400/35 text-orange-200",
  },
  platonic: {
    label: "Platonic",
    symbol: "🍀",
    pillClass: "bg-emerald-400/15 border-emerald-400/35 text-emerald-200",
  },
  transactional: {
    label: "Transactional",
    symbol: "◈",
    pillClass: "bg-amber-400/15 border-amber-400/35 text-amber-200",
  },
  dom: {
    label: "Dom",
    symbol: "♛",
    pillClass: "bg-purple-400/15 border-purple-400/35 text-purple-200",
  },
  aggressive: {
    label: "Aggressive",
    symbol: "⚡",
    pillClass: "bg-red-500/18 border-red-400/40 text-red-200",
  },
};

export type ActivityBadge =
  | "vaginal"
  | "anal"
  | "doublepen"
  | "blowjob"
  | "deepthroat"
  | "footjob"
  | "grinding"
  | "cumshot"
  | "vampirebite";

export type ActivityBadgeOverride = "off" | ActivityBadge;

export const ACTIVITY_META: Record<
  ActivityBadge,
  { label: string; short: string; pillClass: string }
> = {
  vaginal: {
    label: "Vaginal",
    short: "V",
    pillClass: "bg-pink-400/15 border-pink-400/35 text-pink-200",
  },
  anal: {
    label: "Anal",
    short: "A",
    pillClass: "bg-amber-400/15 border-amber-400/40 text-amber-200",
  },
  doublepen: {
    label: "Double Pen",
    short: "DP",
    pillClass: "bg-fuchsia-400/18 border-fuchsia-400/40 text-fuchsia-200",
  },
  blowjob: {
    label: "Blowjob",
    short: "BJ",
    pillClass: "bg-sky-400/15 border-sky-400/35 text-sky-200",
  },
  deepthroat: {
    label: "Deepthroat",
    short: "DT",
    pillClass: "bg-indigo-400/18 border-indigo-400/40 text-indigo-200",
  },
  footjob: {
    label: "Footjob",
    short: "FJ",
    pillClass: "bg-lime-400/15 border-lime-400/40 text-lime-200",
  },
  grinding: {
    label: "Grinding",
    short: "GR",
    pillClass: "bg-teal-400/15 border-teal-400/35 text-teal-200",
  },
  cumshot: {
    label: "Cumshot",
    short: "💧",
    pillClass: "bg-slate-200/15 border-slate-200/40 text-slate-100",
  },
  vampirebite: {
    label: "Vampire Bite",
    short: "🦇",
    pillClass: "bg-red-500/18 border-red-400/40 text-red-200",
  },
};

export interface SceneOverride {
  time?: number | null;
  camera?: CameraOverride | null;
  sos_bend?: number | null;
  actor_sos_bends?: Record<number, number>;
  show_schlong?: boolean | null;
  show_anim_objects?: boolean | null;
  hidden_anim_objects?: string[];
  show_furniture?: boolean | null;
  show_magic_badge?: boolean | null;
  show_climax_badge?: boolean | null;
  show_pack_badge?: boolean | null;
  intent_badge?: IntentBadgeOverride | null;
  activity_badge?: ActivityBadgeOverride | null;
  secondary_activity_badge?: ActivityBadgeOverride | null;
}

export interface OverrideStore {
  scenes: Record<string, SceneOverride>;
}

/** Pack- and folder-independent OStim scene ID key for overrides (matches backend canonical_override_key). */
export function overrideKeyForScene(scene: Pick<SceneDto, "stem">): string {
  return scene.stem.trim().toLowerCase();
}

export function getSceneOverride(
  overrides: OverrideStore,
  scene: Pick<SceneDto, "key" | "stem">,
): SceneOverride | undefined {
  return overrides.scenes[overrideKeyForScene(scene)] ?? overrides.scenes[scene.key];
}

export interface AppConfig {
  scan_root: string;
  mods_root: string;
  skyrim_data_dir: string | null;
  skeleton_path: string;
  female_body_nif: string | null;
  male_body_nif: string | null;
  schlong_nif: string | null;
  include_schlong: boolean;
  schlong_only_on_interaction: boolean;
  schlong_scale: number;
  include_anim_objects: boolean;
  include_furniture: boolean;
  include_magic_badge: boolean;
  include_climax_badge: boolean;
  include_intent_badge: boolean;
  include_activity_badge: boolean;
  include_pack_badge: boolean;
  auto_body_focus: boolean;
  first_scenes_only: boolean;
  mo2_mod_filter: Mo2ModFilter;
  mo2_profile: string | null;
  output_root: string;
  write_into_pack_dir: boolean;
  save_overrides_per_pack: boolean;
  selected_themes: MeshTheme[];
  custom_styles: CustomStyleSpec[];
  selected_custom_styles: string[];
  icon_size: number;
  default_time: number;
  export_png: boolean;
}

export interface FolderNodeDto {
  name: string;
  rel_path: string;
  subfolders: FolderNodeDto[];
  scene_indices: number[];
}

export interface PackDto {
  name: string;
  root_dir: string;
  hkx_count: number;
  root_folder: FolderNodeDto;
  mo2_enabled: boolean | null;
}

export interface SceneDto {
  index: number;
  key: string;
  pack_index: number;
  pack_name: string;
  stem: string;
  display_name: string;
  rel_dir: string;
  is_first_scene: boolean;
  is_hub: boolean;
  actor_summary: string;
  actor_sexes: string[];
  actor_is_any?: boolean[];
  has_male: boolean;
  default_sos_bend: number;
  actor_default_sos_bends: number[];
  tags: string[];
  has_all_hkx: boolean;
  current_json_icon: string | null;
  forged_themes: MeshTheme[];
  forged_custom_styles?: string[];
  anim_object_names: string[];
  furniture: string | null;
  has_magic_tag: boolean;
  has_schlong_interaction: boolean;
  has_climax_annotation: boolean;
  detected_intent: IntentBadge | null;
  detected_activity: ActivityBadge | null;
  detected_secondary_activity: ActivityBadge | null;
  has_pack_badge: boolean;
  pack_logo_key: string | null;
}

export interface LibraryDto {
  packs: PackDto[];
  scenes: SceneDto[];
  mo2: Mo2LibraryInfo | null;
  synced_config?: AppConfig;
  synced_overrides?: OverrideStore;
  engine_ok?: boolean;
  engine_error?: string | null;
}

export interface ExportedPackOverrides {
  pack_name: string;
  file_name: string;
  file_path: string;
  override_count: number;
}

export interface ExportOverridesResult {
  packs: ExportedPackOverrides[];
  total_exported: number;
  unmatched_count: number;
  pruned_from_central: number;
  output_dir: string;
  in_place: boolean;
}

export interface BootstrapDto {
  config: AppConfig;
  overrides: OverrideStore;
  engine_ok: boolean;
  engine_error: string | null;
  library: LibraryDto;
}

export interface SelectedSceneInfoDto {
  scene_idx: number;
  duration: number;
  clip_error: string | null;
  forged_themes: MeshTheme[];
  forged_custom_styles?: string[];
  icon_refs: Record<string, string>;
  dds_paths: Record<string, string>;
}

export interface BatchProgressDto {
  running: boolean;
  label: string;
  job_kind?: string;
  done: number;
  total: number;
  errors: number;
  finished_msg: string | null;
}

export type StatusFilter = "all" | "missing" | "forged" | "custom";
export type CenterViewMode = "studio" | "grid";
