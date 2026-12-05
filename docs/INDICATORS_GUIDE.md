# OIconForge — Corner Indicators Guide

At `128×128` in-game, some animation silhouettes look nearly identical at a glance (for example, Vaginal vs. Anal, Blowjob vs. Deepthroat, Grinding vs. Penetration, or a regular loop vs. a Climax or Vampire Bite).

To make menus readable immediately, **OIconForge** automatically renders small, theme-matched corner indicators onto generated icons. Every indicator group has its own dedicated corner so badges never overlap.

---

## Corner Layout

```text
+-------------------------------------+
| [Top-Left]              [Top-Right] |
|  Mood / Intent               Magic  |
|                                     |
|             3D Pose                 |
|                                     |
|                   [Right Stacked]   |
|                    Secondary Act    |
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

## 2. Top-Right — Magic / Spellcraft

Automatically detected when a scene carries a `magic` tag.

Toggle in `OIconForge.ini`: `IncludeMagicBadge = true`

| Indicator | Visual | Meaning | Detection |
| :--- | :--- | :--- | :--- |
| **Sparkles** | Violet 4-point star cluster | **Magic / Spellcraft** | Scene JSON `magic` tag |

---

## 3. Bottom-Left — Climax

Automatically detected directly from the animation's Havok `.hkx` timeline annotations (not just tags or file names).

Toggle in `OIconForge.ini`: `IncludeClimaxBadge = true`

| Indicator | Visual | Meaning | Detection |
| :--- | :--- | :--- | :--- |
| **Sunburst Pill** | Rose-magenta 8-ray radiant burst pill | **Climax Stage** | `OStimClimax` annotation inside `.hkx` |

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
- The **secondary** distinct activity stacks cleanly directly **above it** along the right edge (`Vampire Bite > Cumshot > Deepthroat > Blowjob > Footjob > Anal > Vaginal > Grinding`), keeping the bottom-left corner free for the **Climax** badge.

---

## Turning Indicators On/Off or Overriding Per Scene

### Global Settings (`SKSE\Plugins\OIconForge.ini`)
All four indicator groups can be toggled independently under `[Rendering]`:

```ini
[Rendering]
IncludeMagicBadge = true
IncludeClimaxBadge = true
IncludeIntentBadge = true
IncludeActivityBadge = true
```

Changing any toggle automatically invalidates the affected cache fingerprint on next Skyrim launch so icons regenerate cleanly with your preference.

### Per-Scene Overrides (OIconForge Studio)
In **OIconForge Studio (`oiconforge.exe`)**, animation authors can force any indicator **Auto**, **Off**, or a specific badge per scene and save it into the pack's `SKSE/Plugins/OIconForge/overrides/<Pack>.json` file, which `OIconForge.dll` respects automatically in-game.
