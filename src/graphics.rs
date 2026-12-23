//! "Best FPS" and "Best looks" for games whose settings files can be changed safely.
//!
//! Only settings that are already in the game's own file are changed, and only to values the game
//! is known to accept. The original file is kept, so everything can be put back.

use crate::core::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preset {
    Fps,
    Looks,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Format {
    Cyberpunk,
    Farming,
    Truck,
    Unreal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    format: Format,
    pub file: PathBuf,
}

/// Where this game keeps its graphics settings, or why there's nothing to change.
pub fn find(g: &Game) -> Result<Settings, String> {
    let key = normalize(&g.name);
    let known = if key.starts_with("cyberpunk2077") {
        Some((Format::Cyberpunk, env_path("LOCALAPPDATA").join(r"CD Projekt Red\Cyberpunk 2077\UserSettings.json")))
    } else if let Some(year) = key.strip_prefix("farmingsimulator").filter(|y| matches!(*y, "22" | "25")) {
        Some((Format::Farming, documents().join(format!(r"My Games\FarmingSimulator20{year}\game.xml"))))
    } else if key.starts_with("americantrucksimulator") {
        Some((Format::Truck, documents().join(r"American Truck Simulator\config.cfg")))
    } else if key.starts_with("eurotrucksimulator2") {
        Some((Format::Truck, documents().join(r"Euro Truck Simulator 2\config.cfg")))
    } else {
        None
    };
    if let Some((format, file)) = known {
        return if file.is_file() {
            Ok(Settings { format, file })
        } else {
            Err(format!("{} hasn't saved any settings on this PC yet. Start it once, close it, and come back here.", g.name))
        };
    }
    match g.dir.as_deref().and_then(unreal) {
        Some(file) => Ok(Settings { format: Format::Unreal, file }),
        None => Err("Presets aren't available for this game yet. Every game saves its graphics differently, and GameDock only changes files it understands.".into()),
    }
}

/// Unreal Engine games share one layout: <game>\<Project>\Binaries\Win64 and a settings file named after the project.
fn unreal(dir: &Path) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let project = entry.file_name();
        if project.eq_ignore_ascii_case("Engine") || !entry.path().join(r"Binaries\Win64").is_dir() {
            continue;
        }
        let saved = env_path("LOCALAPPDATA").join(&project).join(r"Saved\Config");
        for folder in ["Windows", "WindowsNoEditor", "WindowsClient"] {
            let file = saved.join(folder).join("GameUserSettings.ini");
            if fs::read_to_string(&file).is_ok_and(|t| t.contains("[ScalabilityGroups]")) {
                return Some(file);
            }
        }
    }
    None
}

// ---------------------------------------------------------------- applying and undoing

fn backup(data: &Path, game_id: &str) -> PathBuf {
    let name: String = game_id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    data.join("graphics").join(name)
}

pub fn can_undo(data: &Path, game_id: &str) -> bool {
    backup(data, game_id).is_file()
}

/// `strong` means the graphics card has enough memory for ray tracing.
pub fn apply(data: &Path, game_id: &str, s: &Settings, preset: Preset, strong: bool) -> Result<usize, String> {
    let text = fs::read_to_string(&s.file).map_err(|e| format!("Couldn't read the game's settings: {e}"))?;
    let (new, changed) = match s.format {
        Format::Cyberpunk => cyberpunk(&text, preset, strong)?,
        Format::Farming => farming(&text, preset)?,
        Format::Truck => lines(&text, &TRUCK, preset, truck_line)?,
        Format::Unreal => lines(&text, &UNREAL, preset, unreal_line)?,
    };
    if changed == 0 {
        return Ok(0);
    }
    let kept = backup(data, game_id);
    // The first original is the one worth keeping, not an earlier preset.
    if !kept.is_file() {
        let saved = fs::create_dir_all(data.join("graphics")).and_then(|_| write(&kept, &text));
        saved.map_err(|e| format!("Couldn't keep a copy of your settings, so nothing was changed: {e}"))?;
    }
    write(&s.file, &new).map_err(|e| format!("Couldn't change the game's settings: {e}"))?;
    Ok(changed)
}

pub fn undo(data: &Path, game_id: &str, s: &Settings) -> Result<(), String> {
    let kept = backup(data, game_id);
    let text = fs::read_to_string(&kept).map_err(|_| "There are no earlier settings to put back.".to_string())?;
    write(&s.file, &text).map_err(|e| format!("Couldn't put your settings back: {e}"))?;
    let _ = fs::remove_file(kept);
    Ok(())
}

/// Never leaves a half-written file behind.
fn write(file: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = file.as_os_str().to_os_string();
    tmp.push(".gamedock-tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, file)).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

// ---------------------------------------------------------------- Cyberpunk 2077

/// Setting, value for speed, value for looks. The names and allowed values come from the game's own list.
const CYBERPUNK: [(&str, &str, &str); 25] = [
    ("ContactShadows", "false", "true"),
    ("FacialTangentUpdates", "false", "true"),
    ("Anisotropy", "4", "16"),
    ("ShadowMeshQuality", "Low", "High"),
    ("LocalShadowsQuality", "Low", "High"),
    ("CascadedShadowsRange", "Low", "High"),
    ("CascadedShadowsResolution", "Low", "High"),
    ("DistantShadowsResolution", "Low", "High"),
    ("VolumetricFogResolution", "Low", "Ultra"),
    ("VolumetricCloudsQuality", "Medium", "Ultra"),
    ("MaxDynamicDecals", "Low", "Ultra"),
    ("ScreenSpaceReflectionsQuality", "Low", "Ultra"),
    ("SubsurfaceScatteringQuality", "Low", "High"),
    ("AmbientOcclusion", "Low", "High"),
    ("ColorPrecision", "Medium", "High"),
    ("GlobaIlluminationRange", "High", "Ultra"),
    ("MirrorQuality", "Low", "High"),
    ("LODPreset", "Low", "High"),
    ("CrowdDensity", "Low", "High"),
    ("RayTracing", "false", ""),
    ("RayTracedPathTracing", "false", ""),
    ("FilmGrain", "false", ""),
    ("ChromaticAberration", "false", ""),
    ("DepthOfField", "false", "true"),
    ("LensFlares", "false", "true"),
];
/// Added to "looks" when the graphics card can carry it.
const RAYS: [(&str, &str); 5] = [
    ("RayTracing", "true"),
    ("RayTracedReflections", "true"),
    ("RayTracedSunShadows", "true"),
    ("RayTracedLocalShadows", "true"),
    ("RayTracedLighting", "Ultra"),
];

fn cyberpunk(text: &str, preset: Preset, strong: bool) -> Result<(String, usize), String> {
    let odd = || "The game's settings file looks different than expected, so I left it alone.".to_string();
    let mut j: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| odd())?;
    let part = if j["data"].is_array() { "data" } else { "options" };
    let (mut known, mut changed) = (0, 0);
    for option in j[part].as_array_mut().ok_or_else(odd)?.iter_mut().flat_map(|g| g["options"].as_array_mut()).flatten() {
        let Some(name) = option["name"].as_str().map(str::to_string) else { continue };
        let rays = RAYS.iter().find(|r| strong && preset == Preset::Looks && r.0 == name).map(|r| r.1);
        let row = CYBERPUNK.iter().find(|r| r.0 == name).map(|r| if preset == Preset::Fps { r.1 } else { r.2 });
        let Some(want) = rays.or(row).filter(|w| !w.is_empty()) else { continue };
        let before = option.clone();
        if option["type"] == "bool" {
            option["value"] = Value::Bool(want == "true");
        } else {
            let same = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string) == want;
            let Some((i, value)) = option["values"].as_array().and_then(|l| l.iter().position(same).map(|i| (i, l[i].clone()))) else { continue };
            if !option["index"].is_null() {
                option["index"] = i.into();
            }
            if !option["value"].is_null() {
                option["value"] = value;
            }
        }
        known += 1;
        changed += usize::from(*option != before);
    }
    if known < 10 {
        return Err(odd());
    }
    Ok((serde_json::to_string_pretty(&j).map_err(|_| odd())?, changed))
}

// ---------------------------------------------------------------- Farming Simulator

/// The game has one overall quality level and works out the rest itself.
fn farming(text: &str, preset: Preset) -> Result<(String, usize), String> {
    let (open, close) = ("<performanceClass>", "</performanceClass>");
    let found = text.find(open).and_then(|a| text[a..].find(close).map(|b| (a + open.len(), a + b)));
    let (a, b) = found.ok_or("The game's settings file looks different than expected, so I left it alone.")?;
    let want = if preset == Preset::Fps { "low" } else { "very high" };
    let changed = !text[a..b].trim().eq_ignore_ascii_case(want);
    Ok((format!("{}{want}{}", &text[..a], &text[b..]), changed.into()))
}

// ---------------------------------------------------------------- one setting per line

type Row = (&'static str, &'static str, &'static str);

const TRUCK: [Row; 15] = [
    ("g_veg_detail", "0", "2"),
    ("g_grass_density", "0", "2"),
    ("g_reflection", "0", "3"),
    ("g_rain_reflection", "0", "3"),
    ("r_sun_shadow_quality", "1", "4"),
    ("r_sun_shadow_texture_size", "1024", "4096"),
    ("r_mirror_view_distance", "60", "120"),
    ("r_mirror_scale_x", "0.5", "1.0"),
    ("r_mirror_scale_y", "0.5", "1.0"),
    ("r_texture_detail", "1", "0"),
    ("r_anisotropy_factor", "0.25", "1.0"),
    ("r_sunshafts", "0", "1"),
    ("r_dof", "0", "1"),
    ("r_mlaa", "0", "1"),
    // -1 tells the game these are custom settings, not one of its own presets.
    ("g_gfx_quality", "-1", "-1"),
];
const UNREAL: [Row; 9] = [
    ("sg.ViewDistanceQuality", "1", "3"),
    ("sg.AntiAliasingQuality", "1", "3"),
    ("sg.ShadowQuality", "0", "3"),
    ("sg.GlobalIlluminationQuality", "0", "3"),
    ("sg.ReflectionQuality", "0", "3"),
    ("sg.PostProcessQuality", "0", "3"),
    ("sg.EffectsQuality", "0", "3"),
    ("sg.FoliageQuality", "0", "3"),
    ("sg.ShadingQuality", "0", "3"),
];

/// `uset r_dof "1"` gives (r_dof, where the value is).
fn truck_line(line: &str) -> Option<(&str, usize, usize)> {
    let rest = line.strip_prefix("uset ")?;
    let (name, _) = rest.split_once(' ')?;
    let a = line.find('"')? + 1;
    Some((name, a, a + line[a..].find('"')?))
}
fn unreal_line(line: &str) -> Option<(&str, usize, usize)> {
    let (name, value) = line.split_once('=')?;
    Some((name, name.len() + 1, name.len() + 1 + value.len()))
}

fn lines(text: &str, table: &[Row], preset: Preset, read: fn(&str) -> Option<(&str, usize, usize)>) -> Result<(String, usize), String> {
    let (mut out, mut known, mut changed) = (String::with_capacity(text.len()), 0, 0);
    for whole in text.split_inclusive('\n') {
        let line = whole.trim_end_matches(['\r', '\n']);
        let row = read(line).and_then(|(name, a, b)| table.iter().find(|r| r.0 == name).map(|r| (if preset == Preset::Fps { r.1 } else { r.2 }, a, b)));
        match row {
            // Anything that isn't a number means the setting works differently now.
            Some((want, a, b)) if line[a..b].parse::<f64>().is_ok() => {
                known += 1;
                changed += usize::from(line[a..b].parse::<f64>() != want.parse::<f64>());
                out.push_str(&line[..a]);
                out.push_str(want);
                out.push_str(&whole[b..]);
            }
            _ => out.push_str(whole),
        }
    }
    if known < 3 {
        return Err("The game's settings file looks different than expected, so I left it alone.".into());
    }
    Ok((out, changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cyber_file() -> String {
        let mut options: Vec<Value> = CYBERPUNK
            .iter()
            .chain(&[("RayTracedReflections", "false", "true")])
            .map(|(n, a, b)| match *a {
                "false" => json!({ "name": n, "type": "bool", "value": true, "default_value": true }),
                _ => json!({ "name": n, "type": "string_list", "value": "Odd", "index": 9, "values": ["Odd", a, b, "Insane"] }),
            })
            .collect();
        options.push(json!({ "name": "Resolution", "type": "string_list", "value": "2560x1440", "index": 3 }));
        json!({ "version": 1, "data": [{ "group_name": "/graphics/advanced", "options": options }, { "group_name": "/audio", "options": [{ "name": "Volume", "type": "int", "value": 40 }] }] }).to_string()
    }
    fn value(text: &str, name: &str) -> Value {
        let j: Value = serde_json::from_str(text).unwrap();
        j["data"].as_array().unwrap().iter().flat_map(|g| g["options"].as_array().unwrap()).find(|o| o["name"] == name).unwrap().clone()
    }

    #[test]
    fn cyberpunk_changes_only_graphics_it_knows() {
        let (fast, n) = cyberpunk(&cyber_file(), Preset::Fps, false).unwrap();
        assert!(n > 15);
        assert_eq!((value(&fast, "LODPreset")["value"].clone(), value(&fast, "LODPreset")["index"].clone()), (json!("Low"), json!(1)));
        assert_eq!(value(&fast, "RayTracing")["value"], false);
        assert_eq!(value(&fast, "Resolution")["value"], "2560x1440");
        assert_eq!(value(&fast, "Volume")["value"], 40);
        let (nice, _) = cyberpunk(&cyber_file(), Preset::Looks, false).unwrap();
        assert_eq!(value(&nice, "AmbientOcclusion")["value"], "High");
        assert!(cyberpunk("{}", Preset::Fps, false).is_err());
        assert!(cyberpunk("not json", Preset::Fps, false).is_err());
        assert!(cyberpunk(r#"{"data":[{"options":[{"name":"LODPreset","type":"string_list","values":["Low"]}]}]}"#, Preset::Fps, false).is_err());
    }

    /// Checks every value above against the list that ships with the real game, if it's installed.
    #[test]
    #[ignore]
    fn live_cyberpunk_accepts_every_value() {
        let game = crate::scanner::scan(&State::default()).into_iter().find(|g| g.name.starts_with("Cyberpunk 2077")).unwrap();
        let text = fs::read_to_string(game.dir.unwrap().join(r"r6\config\settings\platform\pc\options.json")).unwrap();
        let j: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
        let all: Vec<&Value> = j["options"].as_array().unwrap().iter().filter_map(|g| g["options"].as_array()).flatten().collect();
        for (name, value) in CYBERPUNK.iter().flat_map(|r| [(r.0, r.1), (r.0, r.2)]).chain(RAYS).filter(|r| !r.1.is_empty()) {
            let o = all.iter().find(|o| o["name"] == name).unwrap_or_else(|| panic!("{name} is gone"));
            let fine = if o["type"] == "bool" { value == "true" || value == "false" } else { o["values"].as_array().unwrap().iter().any(|v| v.to_string().trim_matches('"') == value) };
            assert!(fine, "{name} doesn't take {value}");
        }
        for (preset, strong) in [(Preset::Fps, false), (Preset::Looks, false), (Preset::Looks, true)] {
            let (new, n) = cyberpunk(&text, preset, strong).unwrap();
            println!("{preset:?} strong={strong}: {n} settings");
            assert!(n > 10 && cyberpunk(&new, preset, strong).unwrap().1 == 0, "applying twice changes nothing more");
        }
    }

    #[test]
    fn line_files_keep_everything_else() {
        let cfg = "# prism3d variable config data\r\n\r\nuset r_dof \"1\"\r\nuset g_veg_detail \"2\"\r\nuset r_mode \"2560x1440x32x0\"\r\nuset r_sunshafts \"1\"\r\nuset r_mlaa \"on\"\r\nuset g_lang \"en_us\"";
        let (out, n) = lines(cfg, &TRUCK, Preset::Fps, truck_line).unwrap();
        assert_eq!(n, 3);
        assert_eq!(out, cfg.replace("r_dof \"1\"", "r_dof \"0\"").replace("detail \"2\"", "detail \"0\"").replace("shafts \"1\"", "shafts \"0\""));
        let ini = "[ScalabilityGroups]\nsg.ResolutionQuality=100.0\nsg.ShadowQuality=2\nsg.FoliageQuality=3\nsg.EffectsQuality=1\n\n[/Script/X]\nbUseVSync=False\n";
        let (out, n) = lines(ini, &UNREAL, Preset::Looks, unreal_line).unwrap();
        assert_eq!((out.as_str(), n), (ini.replace("ShadowQuality=2", "ShadowQuality=3").replace("EffectsQuality=1", "EffectsQuality=3").as_str(), 2));
        assert!(lines("hello\nworld\n", &TRUCK, Preset::Fps, truck_line).is_err());
        assert!(lines("uset \nuset x\nuset y \"\n=\n", &TRUCK, Preset::Fps, truck_line).is_err());
    }

    #[test]
    fn farming_sets_the_overall_quality() {
        let xml = "<game><graphic><scalability>\n<performanceClass>high</performanceClass>\n</scalability></graphic></game>";
        assert_eq!(farming(xml, Preset::Fps).unwrap(), (xml.replace(">high<", ">low<"), 1));
        assert_eq!(farming(&xml.replace("high", "Very High"), Preset::Looks).unwrap().1, 0);
        assert!(farming("<game></game>", Preset::Fps).is_err());
    }

    #[test]
    fn undo_brings_back_the_first_original() {
        let dir = std::env::temp_dir().join(format!("gamedock-gfx-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let s = Settings { format: Format::Farming, file: dir.join("game.xml") };
        let first = "<performanceClass>high</performanceClass>";
        fs::write(&s.file, first).unwrap();
        assert!(!can_undo(&dir, "steam:1"));
        assert_eq!(apply(&dir, "steam:1", &s, Preset::Fps, false).unwrap(), 1);
        assert_eq!(apply(&dir, "steam:1", &s, Preset::Looks, false).unwrap(), 1);
        assert!(can_undo(&dir, "steam:1") && !can_undo(&dir, "steam:2"));
        undo(&dir, "steam:1", &s).unwrap();
        assert_eq!(fs::read_to_string(&s.file).unwrap(), first);
        assert!(!can_undo(&dir, "steam:1") && undo(&dir, "steam:1", &s).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
