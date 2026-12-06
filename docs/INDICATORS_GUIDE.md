# OIconForge — Corner Indicators Guide

At `128×128` in-game, some animation silhouettes look nearly identical at a glance (for example, Vaginal vs. Anal, Blowjob vs. Deepthroat, Grinding vs. Penetration, or a regular loop vs. a Climax or Vampire Bite).

To make menus readable immediately, **OIconForge** automatically renders small, theme-matched corner indicators onto generated icons. Every indicator group has its own dedicated corner so badges never overlap.

---

## Corner Layout

```text
+-------------------------------------+
| [Top-Left]              [Top-Right] |
|  Mood / Intent           Pack Logo  |
|                                     |
|             3D Pose                 |
|                                     |
| [Left Stacked]      [Right Stacked] |
|  Magic               Secondary Act  |
| [Bottom-Left]        [Bottom-Right] |
|  Climax               Primary Act   |
+-------------------------------------+
```

---

## 1. Top-Left — Mood / Intent

Automatically detected from OStim / OStimNet scene JSON `tags`. When a scene has multiple intent tags, the highest-priority tag is displayed (**Priority:** `Aggressive > Transactional > Dom > Lustful > Romantic > Platonic`).

Toggle in `OIconForge.ini`: `IncludeIntentBadge = true`

| Indicator | Visual | Meaning | Detected Scene Tags |
| :--- | :--- | :--- | :--- |
| **Heart** | Pink / rose heart | **Romantic** | `romantic` |
| **Flame** | Orange / amber flame | **Lustful** | `lustful` |
| **Clover** | Emerald green four-leaf clover | **Platonic** | `platonic` |
| **Coin** | Gold Skyrim Septim coin | **Transactional** | `transactional` |
| **Crown** | Purple / violet 3-peak crown | **Dominant** | `dom`, `femdom`, `maledom` |
| **Bolt** | Red jagged lightning bolt | **Aggressive** | `aggressive` |

---

## 2. Top-Right — Animation Pack Logo

Automatically detects which third-party animation pack a scene belongs to and renders that pack's own main hub/entry `.dds` logo in a compact, theme-matched badge in the top-right corner.

- **Zero Hardcoding:** Resolved automatically from each pack's `modpack` field, hub-entry navigation graph, and installed `.dds` icon assets (loose or BSA-packed) — so both existing packs (Anubs, Billyy, Leito, Nibbles, OARE, OA3PP, Lovemaking Compendium, OSA, Arrok, Sanguine Seductions, Ballroom Dances, Drago's ETP, etc.) and future packs work automatically.
- **Theme Integration:** When `ThemeOStimSymbols = true` and a themed version of the pack logo exists for your active style, the themed logo is used automatically.
- **Clean Omission:** Stock OStim scenes and packs that do not ship a pack logo leave the top-right corner clean.

Toggle in `OIconForge.ini`: `IncludePackBadge = true`

| Indicator | Visual | Meaning | Detection |
| :--- | :--- | :--- | :--- |
| **Pack Emblem / Tile** | Miniaturized pack logo in a theme-matched corner badge | **Owning Animation Pack** | Pack hub/entry `.dds` icon resolved from OStim scene graph |

---

## 3. Bottom-Left (and Stacked Above) — Climax & Magic

Both **Climax** and **Magic** share the bottom-left corner cleanly without overlapping:

- **Climax** sits at the bottom-left slot (`slot 0`), detected directly from the animation's Havok `.hkx` timeline annotations (not just tags or file names).
- **Magic** sits at the bottom-left slot (`slot 0`) when alone, or stacks cleanly directly **above Climax** (`slot 1`) along the left edge when a scene has both — mirroring the Activity stack on the right edge.

Toggles in `OIconForge.ini`: `IncludeClimaxBadge = true`, `IncludeMagicBadge = true`

| Indicator | Visual | Meaning | Detection |
| :--- | :--- | :--- | :--- |
| **Sunburst Pill** | Rose-magenta 8-ray radiant burst pill | **Climax Stage** | `OStimClimax` annotation inside `.hkx` |
| **Sparkles Pill** | Violet 4-point star cluster pill | **Magic / Spellcraft** | Scene or actor JSON `magic` / `magick` tag |

---

## 4. Bottom-Right (and Stacked Above) — Activity Type

Automatically detected from OStim scene JSON `actions[].type`.

Toggle in `OIconForge.ini`: `IncludeActivityBadge = true`

| Indicator | Visual | Meaning | Detected OStim Actions |
| :--- | :--- | :--- | :--- |
| **`V`** | Pink letter pill | **Vaginal** | `vaginalsex`, `vaginaltoying`, `vaginalfisting`, `vaginalfingering`, `cunnilingus`, `lickingvagina`, `vulvallicking` |
| **`A`** | Orange letter pill | **Anal** | `analsex`, `analtoying`, `analfisting`, `analfingering`, `rimjob`, `anilingus` |
| **`DP`** | Magenta / purple letter pill | **Double Penetration** | Simultaneous vaginal + anal penetration actions |
| **`BJ`** | Sky-blue letter pill | **Blowjob / Oral** | `blowjob`, `lickingpenis` |
| **`DT`** | Indigo letter pill | **Deepthroat** | `deepthroat`, `deepthroating`, `facefuck` |
| **`FJ`** | Lime / yellow-green letter pill | **Footjob** | `footjob` |
| **`GR`** | Teal / mint letter pill | **Grinding** | `grindingpenis`, `grindingthigh`, `grindingobject`, `thighjob`, `vulvalrubbing`, `rubbingpenisagainstface` |
| **3 Droplets** | Ice-blue 3-droplet splash pill | **Cumshot / Facial** | `facial`, `cumonchest`, `cumonbutt`, `cumonvulva`, `cumonbody`, `cumonface`, `cuminside`, `ejaculation_on_chest`, `ejaculation_on_face` |
| **Fangs** | Crimson-tipped vampire fangs pill | **Vampire Bite** | `vampirebite` |

### Combo / Multi-Activity Stacking

When a scene combines two distinct activities (for example, **Vaginal + Blowjob** in a threesome/spitroast, or **Vaginal + Vampire Bite**):
- The **primary** activity sits in the **bottom-right** corner (`DP > Anal > Vaginal > Deepthroat > Blowjob > Footjob > Grinding > Cumshot > Vampire Bite`).
- The **secondary** distinct activity stacks cleanly directly **above it** along the right edge (`Vampire Bite > Cumshot > Deepthroat > Blowjob > Footjob > Anal > Vaginal > Grinding`), symmetrically opposite the **Climax / Magic** stack on the bottom-left.

---

## Turning Indicators On/Off or Overriding Per Scene

### Global Settings (`SKSE\Plugins\OIconForge.ini`)
All five indicator toggles can be turned on or off independently under `[Rendering]`:

```ini
[Rendering]
IncludeMagicBadge = true
IncludeClimaxBadge = true
IncludeIntentBadge = true
IncludeActivityBadge = true
IncludePackBadge = true
```

Changing any toggle automatically invalidates the affected cache fingerprint on next Skyrim launch so icons regenerate cleanly with your preference.

### Per-Scene Overrides (OIconForge Studio)
In **OIconForge Studio (`oiconforge.exe`)**, animation authors can force any indicator **Auto**, **Off**, or a specific badge per scene (including the **Pack Logo** badge) and save it into the pack's `SKSE/Plugins/OIconForge/overrides/<Pack>.json` file, which `OIconForge.dll` respects automatically in-game.
