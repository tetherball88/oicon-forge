use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Filter controlling which mods inside an MO2 `mods/` folder are included in a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mo2ModFilter {
    EnabledOnly,
    All,
    DisabledOnly,
}

impl Default for Mo2ModFilter {
    fn default() -> Self {
        Mo2ModFilter::EnabledOnly
    }
}

/// Metadata for a single mod entry parsed from MO2's `profiles/<profile>/modlist.txt`.
#[derive(Debug, Clone)]
pub struct Mo2ModEntry {
    pub name: String,
    pub enabled: bool,
    /// `0` is highest VFS priority (top of `modlist.txt` / bottom of MO2's left pane).
    pub priority_rank: usize,
}

/// Resolved MO2 instance & active profile state for a `mods/` directory.
#[derive(Debug, Clone)]
pub struct Mo2ProfileState {
    pub instance_dir: PathBuf,
    pub mods_dir: PathBuf,
    pub profiles_dir: PathBuf,
    pub available_profiles: Vec<String>,
    /// The `selected_profile` currently configured in `ModOrganizer.ini` (if any).
    pub ini_selected_profile: Option<String>,
    /// The profile whose `modlist.txt` was loaded.
    pub active_profile: String,
    /// Lowercase mod folder name -> entry from `modlist.txt`.
    pub mods_by_lower_name: HashMap<String, Mo2ModEntry>,
}

/// UI-facing summary of the detected MO2 instance, profile, filter, and pack counts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mo2LibraryInfo {
    pub instance_dir: String,
    pub active_profile: String,
    pub ini_selected_profile: Option<String>,
    pub available_profiles: Vec<String>,
    pub filter: Mo2ModFilter,
    pub enabled_pack_count: usize,
    pub disabled_pack_count: usize,
    pub total_pack_count: usize,
}

impl Mo2ProfileState {
    /// Resolve the immediate mod folder name under `self.mods_dir` for any `pack_root` inside it.
    pub fn mod_folder_name<'a>(&self, pack_root: &'a Path) -> Option<String> {
        if let Ok(rel) = pack_root.strip_prefix(&self.mods_dir) {
            if let Some(first) = rel.components().next() {
                return Some(first.as_os_str().to_string_lossy().into_owned());
            }
        }
        pack_root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
    }

    /// Look up a mod directory's `modlist.txt` entry (case-insensitive on Windows).
    pub fn entry_for_dir(&self, mod_dir: &Path) -> Option<&Mo2ModEntry> {
        let name = self.mod_folder_name(mod_dir)?;
        self.mods_by_lower_name.get(&name.to_lowercase())
    }

    /// Returns `true` iff the mod is enabled (`+` or `*`) in the loaded MO2 profile.
    /// Folders present on disk under `mods/` but absent from `modlist.txt` are disabled in MO2.
    pub fn is_mod_enabled(&self, mod_dir: &Path) -> bool {
        self.entry_for_dir(mod_dir)
            .map(|e| e.enabled)
            .unwrap_or(false)
    }

    /// Returns MO2 priority rank (`0` = highest priority), or `usize::MAX` if unlisted.
    pub fn priority_rank(&self, mod_dir: &Path) -> usize {
        self.entry_for_dir(mod_dir)
            .map(|e| e.priority_rank)
            .unwrap_or(usize::MAX)
    }

    /// Check whether `mod_dir` satisfies `filter`.
    pub fn matches_filter(&self, mod_dir: &Path, filter: Mo2ModFilter) -> bool {
        match filter {
            Mo2ModFilter::EnabledOnly => self.is_mod_enabled(mod_dir),
            Mo2ModFilter::DisabledOnly => !self.is_mod_enabled(mod_dir),
            Mo2ModFilter::All => true,
        }
    }

    /// Sort candidate mod directories by MO2 VFS priority (enabled first when `enabled_first`,
    /// then highest priority / lowest `priority_rank` first).
    pub fn sort_by_vfs_priority(&self, dirs: &mut [PathBuf], enabled_first: bool) {
        dirs.sort_by(|a, b| {
            let ea = self.is_mod_enabled(a);
            let eb = self.is_mod_enabled(b);
            let cmp_en = if enabled_first {
                eb.cmp(&ea)
            } else {
                std::cmp::Ordering::Equal
            };
            cmp_en
                .then_with(|| self.priority_rank(a).cmp(&self.priority_rank(b)))
                .then_with(|| {
                    let na = a
                        .file_name()
                        .map(|s| s.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    let nb = b
                        .file_name()
                        .map(|s| s.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    na.cmp(&nb)
                })
        });
    }

    pub fn into_library_info(
        &self,
        filter: Mo2ModFilter,
        enabled_pack_count: usize,
        disabled_pack_count: usize,
    ) -> Mo2LibraryInfo {
        Mo2LibraryInfo {
            instance_dir: self.instance_dir.to_string_lossy().into_owned(),
            active_profile: self.active_profile.clone(),
            ini_selected_profile: self.ini_selected_profile.clone(),
            available_profiles: self.available_profiles.clone(),
            filter,
            enabled_pack_count,
            disabled_pack_count,
            total_pack_count: enabled_pack_count + disabled_pack_count,
        }
    }
}

#[derive(Debug, Default)]
struct ParsedMo2Ini {
    selected_profile: Option<String>,
    game_path: Option<String>,
    base_directory: Option<String>,
    mod_directory: Option<String>,
    profiles_directory: Option<String>,
}

/// Decode a Qt `QSettings` INI value, unwrapping outer quotes and `@ByteArray(...)` syntax.
pub fn decode_qt_ini_value(raw: &str) -> String {
    let mut s = raw.trim();
    let was_quoted = s.len() >= 2 && s.starts_with('"') && s.ends_with('"');
    if was_quoted {
        s = &s[1..s.len() - 1];
    }
    let (inner, is_byte_array) =
        if let Some(rest) = s.strip_prefix("@ByteArray(").and_then(|r| r.strip_suffix(')')) {
            (rest, true)
        } else {
            (s, false)
        };

    if !inner.contains('\\') {
        return inner.to_string();
    }

    // Plain unquoted INI paths (e.g. manually edited `D:\new\mods\test`) must not interpret
    // `\n`, `\t`, `\r`, or `\x` as C/Qt escape sequences.
    if !is_byte_array && !was_quoted {
        return inner.replace("\\\\", "\\");
    }

    let bytes = inner.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                b'"' => {
                    out.push(b'"');
                    i += 2;
                }
                b'n' if is_byte_array => {
                    out.push(b'\n');
                    i += 2;
                }
                b'r' if is_byte_array => {
                    out.push(b'\r');
                    i += 2;
                }
                b't' if is_byte_array => {
                    out.push(b'\t');
                    i += 2;
                }
                b'x' if is_byte_array && i + 3 < bytes.len() => {
                    if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 2]), hex_val(bytes[i + 3])) {
                        out.push((hi << 4) | lo);
                        i += 4;
                        continue;
                    }
                    out.push(bytes[i]);
                    i += 1;
                }
                _ => {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_mo2_ini(ini_path: &Path) -> Option<ParsedMo2Ini> {
    let raw = fs::read_to_string(ini_path).ok()?;
    let content = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let mut out = ParsedMo2Ini::default();
    let mut section = String::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = decode_qt_ini_value(v);
        match (section.as_str(), key.as_str()) {
            ("general", "selected_profile") if !val.is_empty() => {
                out.selected_profile = Some(val);
            }
            ("general", "gamepath") if !val.is_empty() => {
                out.game_path = Some(val);
            }
            ("settings", "base_directory") if !val.is_empty() => {
                out.base_directory = Some(val);
            }
            ("settings", "mod_directory") if !val.is_empty() => {
                out.mod_directory = Some(val);
            }
            ("settings", "profiles_directory") if !val.is_empty() => {
                out.profiles_directory = Some(val);
            }
            _ => {}
        }
    }
    Some(out)
}

fn resolve_mo2_path(raw: &str, base_dir: &Path, game_dir: Option<&Path>) -> PathBuf {
    let base_str = base_dir.to_string_lossy();
    let mut expanded = raw.replace("%BASE_DIR%", &base_str);
    if let Some(gd) = game_dir {
        let game_str = gd.to_string_lossy();
        expanded = expanded.replace("%GAME_DIR%", &game_str);
    }
    let normalized = expanded.replace('/', "\\");
    let p = PathBuf::from(&normalized);
    if p.is_absolute() {
        p
    } else {
        base_dir.join(p)
    }
}

fn normalize_path_key(p: &Path) -> String {
    let canon = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut s = canon.to_string_lossy().replace('/', "\\");
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        s = stripped.to_string();
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

fn list_valid_profiles(profiles_dir: &Path) -> Vec<String> {
    let mut profiles = Vec::new();
    let Ok(rd) = fs::read_dir(profiles_dir) else {
        return profiles;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("modlist.txt").is_file() {
            if let Some(name) = entry.file_name().to_str() {
                profiles.push(name.to_string());
            }
        }
    }
    // Sort real profiles first (alphabetical), putting MO2/Wabbajack `backup_*` profiles at the end.
    profiles.sort_by(|a, b| {
        let al = a.to_lowercase();
        let bl = b.to_lowercase();
        let ab = al.starts_with("backup_");
        let bb = bl.starts_with("backup_");
        ab.cmp(&bb).then_with(|| al.cmp(&bl))
    });
    profiles
}

/// Parse MO2 `modlist.txt` into a lowercase-name map with enabled state and priority rank.
pub fn parse_modlist_txt(modlist_path: &Path) -> Option<HashMap<String, Mo2ModEntry>> {
    let raw = fs::read_to_string(modlist_path).ok()?;
    let content = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let mut map: HashMap<String, Mo2ModEntry> = HashMap::new();
    let mut rank = 0usize;

    for line in content.lines() {
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut chars = trimmed.chars();
        let Some(prefix) = chars.next() else {
            continue;
        };
        let enabled = match prefix {
            '+' | '*' => true,
            '-' => false,
            _ => continue,
        };
        let name = chars.as_str().trim();
        if name.is_empty() || name.ends_with("_separator") {
            continue;
        }
        let lower = name.to_lowercase();
        map.entry(lower).or_insert_with(|| {
            let entry = Mo2ModEntry {
                name: name.to_string(),
                enabled,
                priority_rank: rank,
            };
            rank += 1;
            entry
        });
    }
    Some(map)
}

fn load_mo2_instance(
    instance_dir: PathBuf,
    mods_dir: PathBuf,
    profiles_dir: PathBuf,
    ini_selected_profile: Option<String>,
    preferred_profile: Option<&str>,
) -> Option<Mo2ProfileState> {
    if !profiles_dir.is_dir() {
        return None;
    }
    let available_profiles = list_valid_profiles(&profiles_dir);
    if available_profiles.is_empty() {
        return None;
    }

    let find_matching = |wanted: &str| -> Option<String> {
        let wl = wanted.to_lowercase();
        available_profiles
            .iter()
            .find(|p| p.to_lowercase() == wl)
            .cloned()
    };

    let active_profile = preferred_profile
        .and_then(find_matching)
        .or_else(|| ini_selected_profile.as_deref().and_then(find_matching))
        .or_else(|| find_matching("Default"))
        .unwrap_or_else(|| available_profiles[0].clone());

    let modlist_path = profiles_dir.join(&active_profile).join("modlist.txt");
    let mods_by_lower_name = parse_modlist_txt(&modlist_path)?;

    Some(Mo2ProfileState {
        instance_dir,
        mods_dir,
        profiles_dir,
        available_profiles,
        ini_selected_profile,
        active_profile,
        mods_by_lower_name,
    })
}

/// Detect whether `mods_dir` is a Mod Organizer 2 `mods/` folder (portable or global instance)
/// and load the requested or active profile's `modlist.txt`.
///
/// Returns `None` if `mods_dir` is a single OStim pack folder or not associated with an MO2 instance.
pub fn detect_mo2_for_mods_dir(
    mods_dir: &Path,
    preferred_profile: Option<&str>,
) -> Option<Mo2ProfileState> {
    if !mods_dir.is_dir() {
        return None;
    }
    // Never treat a single OStim pack folder directly as an MO2 `mods/` root.
    if mods_dir
        .join("SKSE")
        .join("Plugins")
        .join("OStim")
        .join("scenes")
        .is_dir()
    {
        return None;
    }

    let mods_key = normalize_path_key(mods_dir);

    // 1. Portable / standard MO2 layout: `<instance>/mods/` next to `ModOrganizer.ini` and `profiles/`.
    if let Some(parent) = mods_dir.parent() {
        let ini_path = parent.join("ModOrganizer.ini");
        let parsed_ini = if ini_path.is_file() {
            parse_mo2_ini(&ini_path)
        } else {
            None
        };

        let game_dir = parsed_ini
            .as_ref()
            .and_then(|i| i.game_path.as_deref())
            .map(PathBuf::from);

        let base_dir = parsed_ini
            .as_ref()
            .and_then(|i| i.base_directory.as_deref())
            .map(|b| resolve_mo2_path(b, parent, game_dir.as_deref()))
            .unwrap_or_else(|| parent.to_path_buf());

        let expected_mods = parsed_ini
            .as_ref()
            .and_then(|i| i.mod_directory.as_deref())
            .map(|m| resolve_mo2_path(m, &base_dir, game_dir.as_deref()))
            .unwrap_or_else(|| base_dir.join("mods"));

        let profiles_dir = parsed_ini
            .as_ref()
            .and_then(|i| i.profiles_directory.as_deref())
            .map(|p| resolve_mo2_path(p, &base_dir, game_dir.as_deref()))
            .unwrap_or_else(|| base_dir.join("profiles"));

        let dir_is_mods_name = mods_dir
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("mods"))
            .unwrap_or(false);

        let matches_portable =
            normalize_path_key(&expected_mods) == mods_key || (dir_is_mods_name && profiles_dir.is_dir());

        if matches_portable && (ini_path.is_file() || profiles_dir.is_dir()) {
            if let Some(state) = load_mo2_instance(
                parent.to_path_buf(),
                mods_dir.to_path_buf(),
                profiles_dir,
                parsed_ini.and_then(|i| i.selected_profile),
                preferred_profile,
            ) {
                return Some(state);
            }
        }
    }

    // 2. Global MO2 instance fallback: `%LOCALAPPDATA%\ModOrganizer\<Instance>\ModOrganizer.ini`.
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let mo2_global_root = PathBuf::from(local_app_data).join("ModOrganizer");
        if let Ok(rd) = fs::read_dir(&mo2_global_root) {
            for entry in rd.flatten() {
                let inst_dir = entry.path();
                if !inst_dir.is_dir() {
                    continue;
                }
                let ini_path = inst_dir.join("ModOrganizer.ini");
                if !ini_path.is_file() {
                    continue;
                }
                let Some(parsed_ini) = parse_mo2_ini(&ini_path) else {
                    continue;
                };
                let game_dir = parsed_ini.game_path.as_deref().map(PathBuf::from);
                let base_dir = parsed_ini
                    .base_directory
                    .as_deref()
                    .map(|b| resolve_mo2_path(b, &inst_dir, game_dir.as_deref()))
                    .unwrap_or_else(|| inst_dir.clone());
                let inst_mods = parsed_ini
                    .mod_directory
                    .as_deref()
                    .map(|m| resolve_mo2_path(m, &base_dir, game_dir.as_deref()))
                    .unwrap_or_else(|| base_dir.join("mods"));
                if normalize_path_key(&inst_mods) == mods_key {
                    let profiles_dir = parsed_ini
                        .profiles_directory
                        .as_deref()
                        .map(|p| resolve_mo2_path(p, &base_dir, game_dir.as_deref()))
                        .unwrap_or_else(|| base_dir.join("profiles"));
                    if let Some(state) = load_mo2_instance(
                        inst_dir,
                        mods_dir.to_path_buf(),
                        profiles_dir,
                        parsed_ini.selected_profile,
                        preferred_profile,
                    ) {
                        return Some(state);
                    }
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_qt_bytearray_and_plain_values() {
        assert_eq!(decode_qt_ini_value("@ByteArray(test)"), "test");
        assert_eq!(decode_qt_ini_value("@ByteArray(Ostim base)"), "Ostim base");
        assert_eq!(
            decode_qt_ini_value("\"@ByteArray(My Profile, v2)\""),
            "My Profile, v2"
        );
        assert_eq!(decode_qt_ini_value("Default"), "Default");
        assert_eq!(
            decode_qt_ini_value(r"@ByteArray(Caf\xc3\xa9)"),
            "Café"
        );
        // Unquoted Windows paths containing \n, \t, \r must not be mangled into control chars
        assert_eq!(
            decode_qt_ini_value(r"D:\new\testing\root\mods"),
            r"D:\new\testing\root\mods"
        );
    }

    #[test]
    fn detects_portable_mo2_instance_and_filters_mods() {
        let base = std::env::temp_dir().join(format!(
            "oiconforge_mo2_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let mods = base.join("mods");
        let prof_default = base.join("profiles").join("Default");
        let prof_test = base.join("profiles").join("Test Profile");
        let prof_backup = base.join("profiles").join("backup_Default_20260414");
        fs::create_dir_all(mods.join("PackEnabled")).unwrap();
        fs::create_dir_all(mods.join("PackDisabled")).unwrap();
        fs::create_dir_all(mods.join("PackUnlisted")).unwrap();
        fs::create_dir_all(&prof_default).unwrap();
        fs::create_dir_all(&prof_test).unwrap();
        fs::create_dir_all(&prof_backup).unwrap();

        fs::write(
            base.join("ModOrganizer.ini"),
            "[General]\nselected_profile=@ByteArray(Test Profile)\n",
        )
        .unwrap();
        fs::write(
            prof_default.join("modlist.txt"),
            "# generated\n-PackEnabled\n+PackDisabled\n",
        )
        .unwrap();
        fs::write(
            prof_test.join("modlist.txt"),
            "\u{feff}# generated\n-Anim_separator\n+PackEnabled\n-PackDisabled\n*DLC: Dawnguard\n",
        )
        .unwrap();
        fs::write(prof_backup.join("modlist.txt"), "+PackEnabled\n").unwrap();

        let state = detect_mo2_for_mods_dir(&mods, None).expect("MO2 detected");
        assert_eq!(state.active_profile, "Test Profile");
        assert_eq!(state.ini_selected_profile.as_deref(), Some("Test Profile"));
        // Real profiles come before backup_*
        assert_eq!(
            state.available_profiles,
            vec!["Default", "Test Profile", "backup_Default_20260414"]
        );
        assert!(state.is_mod_enabled(&mods.join("PackEnabled")));
        assert!(state.is_mod_enabled(&mods.join("packenabled")));
        assert!(!state.is_mod_enabled(&mods.join("PackDisabled")));
        assert!(!state.is_mod_enabled(&mods.join("PackUnlisted")));
        assert!(state.matches_filter(&mods.join("PackEnabled"), Mo2ModFilter::EnabledOnly));
        assert!(!state.matches_filter(&mods.join("PackDisabled"), Mo2ModFilter::EnabledOnly));
        assert!(state.matches_filter(&mods.join("PackDisabled"), Mo2ModFilter::DisabledOnly));
        assert!(state.matches_filter(&mods.join("PackDisabled"), Mo2ModFilter::All));
        assert!(
            state.priority_rank(&mods.join("PackEnabled"))
                < state.priority_rank(&mods.join("PackDisabled"))
        );

        // Switching preferred profile overrides INI selection
        let state_def = detect_mo2_for_mods_dir(&mods, Some("Default")).expect("Default profile");
        assert_eq!(state_def.active_profile, "Default");
        assert!(!state_def.is_mod_enabled(&mods.join("PackEnabled")));
        assert!(state_def.is_mod_enabled(&mods.join("PackDisabled")));

        let _ = fs::remove_dir_all(&base);
    }
}
