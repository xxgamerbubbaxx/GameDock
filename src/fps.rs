//! FPS estimates and advice on settings, based on published measurements.
//!
//! Game numbers: GameGPU's tests, as "lowest and average" at 1080p, 1440p and 4K on the highest
//! quality. Card strength: Tom's Hardware's GPU ranking, with older cards placed by GameGPU's
//! Cyberpunk test. Games nobody measured get advice, but never a made-up number.

use crate::core::normalize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Screen {
    Hd,
    Qhd,
    Uhd,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quality {
    Low,
    Medium,
    High,
    Ultra,
}
pub const QUALITIES: [Quality; 4] = [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra];

#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    /// What busy scenes drop to.
    pub low: u32,
    pub average: u32,
    /// This very card was measured, not worked out from others.
    pub measured: bool,
    /// The processor holds the game back more than the graphics card.
    pub cpu_bound: bool,
    pub cpu_known: bool,
    /// Likely higher than shown: only the highest settings were tested, so lower ones are a careful guess.
    pub at_least: bool,
    /// That test also had ray tracing on.
    pub rays: bool,
    /// The game or the test stops at this many.
    pub capped: bool,
}

type Pair = (f32, f32);

struct Tested {
    /// Starts of normalized names.
    names: &'static [&'static str],
    /// Card, then lowest and average at each resolution, on the highest quality.
    cards: &'static [(&'static str, [Pair; 3])],
    /// Average with each processor and the fastest card.
    cpus: [f32; 5],
    cap: f32,
    rays: bool,
    /// How much faster Low, Medium and High are than the highest quality.
    steps: [f32; 3],
    /// DLSS or FSR on Quality, where it was measured.
    upscaling: Option<[f32; 3]>,
    pub source: &'static str,
}

/// Measured on Cyberpunk at every quality level; used more carefully for the others.
const MEASURED_STEPS: [f32; 3] = [1.81, 1.47, 1.17];
const CAREFUL_STEPS: [f32; 3] = [1.55, 1.32, 1.12];

const TESTED: [Tested; 5] = [
    Tested {
        names: &["cyberpunk2077"],
        cards: &[
            ("RTX 2060 SUPER", [(45.0, 49.0), (30.0, 33.0), (15.0, 16.0)]),
            ("RX 6600", [(43.0, 46.0), (27.0, 29.0), (12.0, 13.0)]),
            ("RTX 3060", [(51.0, 54.0), (31.0, 36.0), (15.0, 17.0)]),
            ("RTX 4060 TI", [(69.0, 76.0), (46.0, 50.0), (22.0, 24.0)]),
            ("RTX 3070", [(70.0, 77.0), (47.0, 53.0), (22.0, 24.0)]),
            ("RTX 4070", [(97.0, 106.0), (64.0, 70.0), (30.0, 33.0)]),
            ("RX 7800 XT", [(96.0, 110.0), (64.0, 74.0), (33.0, 35.0)]),
            ("RTX 4090", [(138.0, 173.0), (120.0, 136.0), (64.0, 72.0)]),
        ],
        cpus: [63.0, 86.0, 103.0, 130.0, 173.0],
        cap: 0.0,
        rays: false,
        steps: MEASURED_STEPS,
        upscaling: Some([1.4, 1.46, 1.67]),
        source: "GameGPU, Cyberpunk 2077: Phantom Liberty",
    },
    Tested {
        names: &["farmingsimulator25"],
        cards: &[
            ("RTX 2060 SUPER", [(36.0, 41.0), (31.0, 34.0), (21.0, 23.0)]),
            ("RX 6600", [(40.0, 45.0), (31.0, 36.0), (20.0, 23.0)]),
            ("RTX 3060", [(41.0, 45.0), (32.0, 37.0), (21.0, 24.0)]),
            ("RTX 3070", [(61.0, 69.0), (49.0, 56.0), (34.0, 37.0)]),
            ("RTX 4070", [(89.0, 102.0), (74.0, 85.0), (48.0, 53.0)]),
            ("RX 7800 XT", [(90.0, 100.0), (74.0, 85.0), (48.0, 57.0)]),
            ("RTX 4090", [(155.0, 172.0), (155.0, 168.0), (106.0, 121.0)]),
        ],
        cpus: [63.0, 71.0, 91.0, 110.0, 172.0],
        cap: 0.0,
        rays: false,
        steps: CAREFUL_STEPS,
        upscaling: None,
        source: "GameGPU, Farming Simulator 25",
    },
    Tested {
        names: &["grandtheftautovenhanced"],
        cards: &[
            ("RX 6600", [(24.0, 30.0), (15.0, 20.0), (8.0, 10.0)]),
            ("RTX 2060 SUPER", [(32.0, 39.0), (22.0, 26.0), (10.0, 13.0)]),
            ("RTX 3060", [(37.0, 50.0), (25.0, 35.0), (12.0, 18.0)]),
            ("RTX 3070", [(54.0, 69.0), (37.0, 49.0), (19.0, 27.0)]),
            ("RX 7800 XT", [(59.0, 71.0), (40.0, 51.0), (20.0, 27.0)]),
            ("RTX 4070", [(81.0, 106.0), (61.0, 80.0), (29.0, 39.0)]),
            ("RTX 4090", [(120.0, 120.0), (120.0, 120.0), (70.0, 92.0)]),
            ("RTX 5090", [(120.0, 120.0), (120.0, 120.0), (98.0, 117.0)]),
        ],
        cpus: [59.0, 75.0, 85.0, 108.0, 120.0],
        cap: 120.0,
        rays: true,
        steps: CAREFUL_STEPS,
        upscaling: None,
        source: "GameGPU, Grand Theft Auto V Enhanced",
    },
    Tested {
        names: &["callofdutyblackops6", "callofdutyblackops7", "callofdutywarzone"],
        cards: &[
            ("RTX 2060 SUPER", [(36.0, 40.0), (25.0, 28.0), (11.0, 14.0)]),
            ("RX 6600", [(50.0, 61.0), (36.0, 42.0), (18.0, 21.0)]),
            ("RTX 3060", [(63.0, 74.0), (32.0, 40.0), (20.0, 25.0)]),
            ("RTX 3070", [(72.0, 85.0), (52.0, 60.0), (29.0, 36.0)]),
            ("RTX 4070", [(109.0, 122.0), (71.0, 83.0), (41.0, 47.0)]),
            ("RX 7800 XT", [(127.0, 143.0), (96.0, 107.0), (59.0, 70.0)]),
            ("RTX 4090", [(190.0, 216.0), (150.0, 167.0), (99.0, 110.0)]),
        ],
        cpus: [88.0, 127.0, 148.0, 170.0, 216.0],
        cap: 0.0,
        rays: false,
        steps: CAREFUL_STEPS,
        upscaling: None,
        source: "GameGPU, Call of Duty: Black Ops 6",
    },
    Tested {
        names: &["thecrewmotorfest"],
        cards: &[
            ("RX 6600", [(52.0, 59.0), (36.0, 40.0), (20.0, 22.0)]),
            ("RTX 2060 SUPER", [(54.0, 60.0), (40.0, 45.0), (24.0, 27.0)]),
            ("RTX 3060", [(60.0, 60.0), (44.0, 50.0), (27.0, 31.0)]),
            ("RTX 3070", [(60.0, 60.0), (60.0, 60.0), (38.0, 44.0)]),
            ("RTX 4060 TI", [(60.0, 60.0), (60.0, 60.0), (39.0, 45.0)]),
            ("RTX 4070", [(60.0, 60.0), (60.0, 60.0), (47.0, 55.0)]),
            ("RTX 4090", [(60.0, 60.0), (60.0, 60.0), (60.0, 60.0)]),
        ],
        cpus: [57.0, 60.0, 60.0, 60.0, 60.0],
        cap: 60.0,
        rays: false,
        steps: CAREFUL_STEPS,
        upscaling: None,
        source: "GameGPU, The Crew Motorfest",
    },
];

/// Strength at 1080p, where an RTX 3060 is 100. Longer names come before the names they contain.
const CARDS: [(&str, f32); 66] = [
    ("RTX 5090", 331.0), ("RTX 5080", 271.0), ("RTX 5070 TI", 252.0), ("RTX 5070", 216.0), ("RTX 5060 TI", 167.0), ("RTX 5060", 144.0), ("RTX 5050", 113.0),
    ("RTX 4090", 298.0), ("RTX 4080 SUPER", 258.0), ("RTX 4080", 256.0), ("RTX 4070 TI SUPER", 229.0), ("RTX 4070 TI", 220.0), ("RTX 4070 SUPER", 206.0), ("RTX 4070", 181.0),
    ("RTX 4060 TI", 143.0), ("RTX 4060", 116.0),
    ("RTX 3090 TI", 214.0), ("RTX 3090", 200.0), ("RTX 3080 TI", 194.0), ("RTX 3080", 181.0), ("RTX 3070 TI", 154.0), ("RTX 3070", 142.0), ("RTX 3060 TI", 121.0), ("RTX 3060", 100.0), ("RTX 3050", 73.0),
    ("RTX 2080 TI", 160.0), ("RTX 2080 SUPER", 116.0), ("RTX 2080", 114.0), ("RTX 2070 SUPER", 107.0), ("RTX 2070", 95.0), ("RTX 2060 SUPER", 91.0), ("RTX 2060", 80.0),
    ("GTX 1660 TI", 68.0), ("GTX 1660 SUPER", 65.0), ("GTX 1660", 59.0), ("GTX 1060", 42.0),
    ("RX 9070 XT", 255.0), ("RX 9070 GRE", 196.0), ("RX 9070", 229.0), ("RX 9060 XT", 155.0),
    ("RX 7900 XTX", 263.0), ("RX 7900 XT", 236.0), ("RX 7800 XT", 192.0), ("RX 7700 XT", 167.0), ("RX 7600 XT", 140.0), ("RX 7600", 114.0),
    ("RX 6950 XT", 200.0), ("RX 6900 XT", 190.0), ("RX 6800 XT", 182.0), ("RX 6800", 162.0), ("RX 6750 XT", 135.0), ("RX 6700 XT", 129.0), ("RX 6650 XT", 104.0), ("RX 6600 XT", 102.0), ("RX 6600", 84.0),
    ("RX 5700 XT", 92.0), ("RX 5700", 82.0), ("RX 5600 XT", 71.0),
    ("ARC B580", 116.0), ("ARC B570", 103.0), ("ARC(TM) B580", 116.0), ("ARC(TM) B570", 103.0),
    // The same chips under a second name.
    ("RTX 3080 12GB", 185.0), ("RX 7900 GRE", 204.0), ("RTX 5060TI", 167.0), ("RTX 3060TI", 121.0),
];

/// Processors in five groups that share a column in the game tests, weakest first.
const CPUS: [&[&str]; 5] = [
    &["RYZEN 3 3100", "I3-10100", "RYZEN 5 2600", "RYZEN 5 1600", "I5-9400", "I7-7700", "I5-8400", "RYZEN 7 2700"],
    &["RYZEN 5 3600", "RYZEN 7 3700", "RYZEN 7 3800", "RYZEN 9 3900", "I5-10400", "I5-10600", "I7-9700", "I9-9900", "RYZEN 5 5500", "I7-8700"],
    &["RYZEN 5 5600", "RYZEN 7 5700", "RYZEN 7 5800X", "RYZEN 9 5900", "RYZEN 9 5950", "I5-11", "I7-11", "I9-11", "I5-12400", "I7-10700", "I9-10", "I3-12", "I3-13", "RYZEN 5 7500"],
    &["RYZEN 5 7600", "RYZEN 7 7700", "RYZEN 9 7900", "RYZEN 9 7950", "I5-12600", "I7-12", "I9-12", "I5-13", "I5-14", "RYZEN 5 9600", "RYZEN 7 9700", "RYZEN 9 9900", "RYZEN 9 9950"],
    &["7800X3D", "9800X3D", "7900X3D", "7950X3D", "9900X3D", "9950X3D", "I7-13", "I7-14", "I9-13", "I9-14"],
];

fn card_of(gpu: &str) -> Option<(&'static str, f32)> {
    let gpu = gpu.to_uppercase();
    // Laptop chips share names with much faster desktop cards.
    if gpu.contains("LAPTOP") || gpu.contains("MOBILE") || gpu.contains("MAX-Q") {
        return None;
    }
    let whole = |name: &str| gpu.find(name).is_some_and(|i| gpu[i + name.len()..].chars().next().is_none_or(|c| !c.is_ascii_alphanumeric()));
    CARDS.iter().filter(|c| whole(c.0)).max_by_key(|c| c.0.len()).copied()
}

fn cpu_group(cpu: &str) -> Option<usize> {
    let cpu = cpu.to_uppercase();
    // X3D chips also contain the plain number, so look from the strongest down.
    (0..CPUS.len()).rev().find(|g| CPUS[*g].iter().any(|n| cpu.contains(n)))
}

fn tested(game: &str) -> Option<&'static Tested> {
    let key = normalize(game);
    // Steam calls the shared Call of Duty app just that. It runs on the same engine as Black Ops 6.
    let key = if key == "callofduty" { "callofdutyblackops6".to_string() } else { key };
    TESTED.iter().find(|t| t.names.iter().any(|n| key.starts_with(n)))
}

pub fn source(game: &str) -> Option<&'static str> {
    tested(game).map(|t| t.source)
}
pub fn can_upscale(game: &str) -> bool {
    tested(game).is_some_and(|t| t.upscaling.is_some())
}
pub fn knows_card(gpu: &str) -> bool {
    card_of(gpu).is_some()
}

/// None when the game or the card was never measured.
pub fn estimate(game: &str, gpu: &str, cpu: &str, screen: Screen, quality: Quality, upscale: bool) -> Option<Estimate> {
    let t = tested(game)?;
    let (card, power) = card_of(gpu)?;
    let at = screen as usize;
    let exact = t.cards.iter().find(|c| c.0 == card).map(|c| c.1[at]);
    let (mut low, mut average) = exact.unwrap_or_else(|| between(t, card, power, at));
    let step = match quality {
        Quality::Low => t.steps[0],
        Quality::Medium => t.steps[1],
        Quality::High => t.steps[2],
        Quality::Ultra => 1.0,
    };
    let boost = step * t.upscaling.filter(|_| upscale).map_or(1.0, |u| u[at]);
    (low, average) = (low * boost, average * boost);
    let group = cpu_group(cpu);
    let mut cpu_bound = false;
    if let Some(limit) = group.map(|g| t.cpus[g]).filter(|l| *l < average) {
        cpu_bound = true;
        (low, average) = (low.min(limit * 0.83), limit);
    }
    let capped = t.cap > 0.0 && average >= t.cap - 0.5;
    if t.cap > 0.0 {
        (low, average) = (low.min(t.cap), average.min(t.cap));
    }
    Some(Estimate {
        low: low.min(average).round() as u32,
        average: average.round() as u32,
        measured: exact.is_some() && (quality == Quality::Ultra || t.steps == MEASURED_STEPS),
        cpu_bound,
        cpu_known: group.is_some(),
        at_least: quality != Quality::Ultra && t.steps != MEASURED_STEPS && !cpu_bound && !capped,
        rays: t.rays,
        capped,
    })
}

/// Reads a card's speed off the line between the nearest slower and faster cards that were tested.
fn between(t: &Tested, card: &str, power: f32, at: usize) -> Pair {
    let green = card.contains("TX");
    let brand = |name: &str| name.contains("TX") == green;
    let mut known: Vec<(f32, Pair)> = t.cards.iter().filter(|c| brand(c.0)).filter_map(|c| Some((card_of(c.0)?.1, c.1[at]))).collect();
    known.sort_by(|a, b| a.0.total_cmp(&b.0));
    let under = known.iter().rev().find(|k| k.0 <= power);
    let over = known.iter().find(|k| k.0 > power);
    match (under, over) {
        (Some(a), Some(b)) => {
            let part = (power - a.0) / (b.0 - a.0);
            (a.1.0 + (b.1.0 - a.1.0) * part, a.1.1 + (b.1.1 - a.1.1) * part)
        }
        // Outside what was tested, speed follows strength.
        (Some(a), None) | (None, Some(a)) => (a.1.0 * power / a.0, a.1.1 * power / a.0),
        (None, None) => (0.0, 0.0),
    }
}

/// The highest quality that keeps a smooth average, with upscaling if that's what it takes.
pub fn best(game: &str, gpu: &str, cpu: &str, screen: Screen, wish: u32) -> Option<(Quality, bool, Estimate)> {
    let ways: &[bool] = if can_upscale(game) { &[false, true] } else { &[false] };
    let mut all = Vec::new();
    for q in QUALITIES.into_iter().rev() {
        for up in ways {
            all.push((q, *up, estimate(game, gpu, cpu, screen, q, *up)?));
        }
    }
    let good = all.iter().find(|a| a.2.average >= wish).cloned();
    // Nothing is smooth enough: offer the fastest, and the page says so.
    good.or_else(|| all.into_iter().max_by_key(|a| a.2.average))
}

// ---------------------------------------------------------------- advice

/// Settings worth changing first in this game. True when they are about this game in particular.
pub fn tips(game: &str, gpu_memory: u64) -> (bool, Vec<String>) {
    let key = normalize(game);
    let gb = (gpu_memory as f64 / 1_073_741_824.0).round() as u64;
    let textures = match gb {
        0 => "Textures: as high as your graphics card's memory allows. If the game stutters, go one step lower.".to_string(),
        1..=5 => format!("Textures: Low or Medium. Your card has {gb} GB of memory, and running out causes stutter."),
        6..=7 => format!("Textures: Medium. Your card has {gb} GB of memory, and running out causes stutter."),
        _ => format!("Textures: High. Your card has {gb} GB of memory, and textures cost almost no FPS while they fit."),
    };
    let rays = if gb >= 10 { "Ray tracing: try it, but it can cut your FPS in half. Turn it off first if the game feels slow." } else { "Ray tracing: off. It's too heavy for this graphics card." };
    let own: Vec<&str> = if key.starts_with("cyberpunk2077") {
        vec![
            rays,
            "Screen Space Reflections: Low. It's one of the most expensive settings and hard to notice while playing.",
            "Volumetric Fog and Volumetric Clouds: Medium.",
            "Cascaded Shadows and Local Shadows: Medium.",
            "DLSS or FSR: Quality. In tests it gave about 40% more FPS at 1080p, and more at higher resolutions.",
            "Crowd Density: Medium or Low if your processor is the limit.",
        ]
    } else if key.starts_with("grandtheftautov") {
        vec![
            rays,
            "Grass Quality: High instead of Ultra. It's heavy outside the city.",
            "MSAA: off. Use DLSS, FSR or the built-in smoothing instead.",
            "Shadows and Reflections: High.",
            "Population settings: lower them if your processor is the limit.",
        ]
    } else if key.starts_with("farmingsimulator") {
        vec![
            "Shadow Quality: Medium. Shadows cost a lot in big open fields.",
            "Foliage and view distance: lower these first on large maps.",
            "Volumetric effects: Low or Medium.",
            "DLSS, FSR or XeSS: Quality, if you're under 60 FPS.",
            "Big maps with many machines and mods lean on the processor, so expect less there.",
        ]
    } else if key.starts_with("americantrucksimulator") || key.starts_with("eurotrucksimulator2") {
        vec![
            "Scaling: 100% to 200%. 400% looks sharp but draws the picture four times as large.",
            "Mirror Quality and Mirror Distance: Medium. Every mirror draws the world again.",
            "Shadow Quality: Medium.",
            "Vegetation Detail and Grass Density: Medium.",
            "Traffic: lower it if cities feel slow.",
        ]
    } else if key.starts_with("callofduty") {
        vec![
            "Upscaling: DLSS or FSR on Quality.",
            "Shadow Quality, Volumetric Quality and Screen Space Reflections: Low. It also makes other players easier to see.",
            "Weather and water effects: Low.",
            "NVIDIA Reflex: On, or On + Boost, for a quicker response.",
            "Change these inside the game. GameDock doesn't touch its files, because that can get you banned.",
        ]
    } else if key.starts_with("thecrew") {
        vec![
            "Preset: High at 1080p. Ubisoft names the RTX 2060 for 60 FPS there.",
            "Volumetric effects and Shadows: Medium if you drop under 60 FPS.",
            "Change these inside the game. It checks its own files, so GameDock doesn't touch them.",
        ]
    } else {
        let general = [
            rays, "Shadows: Medium. They usually cost the most and are hard to notice while playing.", "Volumetric effects, fog and clouds: Medium or Low.",
            "Anti-aliasing: TAA, or DLSS or FSR if the game has them. Avoid MSAA.", "Motion blur and film grain: off if you want a clearer picture.",
        ];
        return (false, [textures].into_iter().chain(general.map(str::to_string)).collect());
    };
    (true, [textures].into_iter().chain(own.into_iter().map(str::to_string)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const MINE: (&str, &str) = ("NVIDIA GeForce RTX 2060", "AMD Ryzen 5 5600X");

    #[test]
    fn cards_and_processors_are_recognised() {
        for (name, card) in [
            ("NVIDIA GeForce RTX 2060", "RTX 2060"), ("NVIDIA GeForce RTX 2060 SUPER", "RTX 2060 SUPER"), ("NVIDIA GeForce RTX 4070 Ti SUPER", "RTX 4070 TI SUPER"), ("AMD Radeon RX 6600 XT", "RX 6600 XT"),
            ("AMD Radeon RX 6600", "RX 6600"), ("NVIDIA GeForce GTX 1660 Ti", "GTX 1660 TI"), ("Intel(R) Arc(TM) B580 Graphics", "ARC(TM) B580"),
        ] {
            assert_eq!(card_of(name).unwrap().0, card);
        }
        for odd in ["NVIDIA GeForce RTX 2060 Laptop GPU", "Intel(R) UHD Graphics 630", "", "NVIDIA GeForce GT 710", "NVIDIA GeForce RTX 20601"] {
            assert!(card_of(odd).is_none(), "{odd}");
        }
        assert_eq!(cpu_group("AMD Ryzen 5 5600X"), Some(2));
        assert_eq!(cpu_group("AMD Ryzen 7 7800X3D"), Some(4));
        assert_eq!(cpu_group("Intel Core i7-13700K"), Some(4));
        assert_eq!(cpu_group("Intel Core i5-10400F"), Some(1));
        assert_eq!(cpu_group("Pentium"), None);
    }

    #[test]
    fn estimates_match_the_measurements() {
        let e = |game, q, s| estimate(game, MINE.0, MINE.1, s, q, false).unwrap();
        let near = |q| estimate("Cyberpunk 2077", "NVIDIA GeForce RTX 2060 SUPER", MINE.1, Screen::Hd, q, false).unwrap();
        assert!(near(Quality::Ultra).measured && near(Quality::Ultra).average == 49 && near(Quality::Ultra).low == 45);
        // The RTX 2060 was 12% slower than the SUPER in the test that had both.
        let mine = e("Cyberpunk 2077", Quality::Ultra, Screen::Hd);
        assert!(!mine.measured && mine.average == 43, "{mine:?}");
        // That test: Ultra 53, High 62, Medium 78, Low 96. The steps between them should be the same.
        for (q, step) in [(Quality::High, 62.0 / 53.0), (Quality::Medium, 78.0 / 53.0), (Quality::Low, 96.0 / 53.0)] {
            assert!((e("Cyberpunk 2077", q, Screen::Hd).average as f32 / 43.0 - step).abs() < 0.04, "{q:?}");
        }
        let fs = e("Farming Simulator 25", Quality::Ultra, Screen::Hd);
        assert!(!fs.measured && fs.average < 41 && fs.average > 30, "a bit under the 2060 SUPER's 41: {fs:?}");
        assert!(e("Grand Theft Auto V Enhanced", Quality::High, Screen::Hd).at_least);
        assert!(e("The Crew Motorfest", Quality::Low, Screen::Hd).capped);
        assert!(e("Call of Duty", Quality::Low, Screen::Hd).at_least && !e("Call of Duty", Quality::Ultra, Screen::Hd).at_least);
        assert!(!e("Cyberpunk 2077", Quality::Low, Screen::Hd).at_least, "every level was tested");
        let fast = estimate("Farming Simulator 25", "NVIDIA GeForce RTX 4090", MINE.1, Screen::Hd, Quality::Ultra, false).unwrap();
        assert!(fast.cpu_bound && fast.average == 91, "held back by the processor: {fast:?}");
        for unknown in ["American Truck Simulator", "Granny 3", "Grand Theft Auto V", "Call of Duty: Black Ops Cold War", "Call of Duty: Modern Warfare"] {
            assert!(estimate(unknown, MINE.0, MINE.1, Screen::Hd, Quality::Low, false).is_none(), "{unknown} was never measured");
        }
    }

    #[test]
    fn numbers_always_make_sense() {
        for t in &TESTED {
            let game = t.names[0];
            for (card, _) in CARDS {
                for s in [Screen::Hd, Screen::Qhd, Screen::Uhd] {
                    let mut last = u32::MAX;
                    for q in QUALITIES {
                        let e = estimate(game, card, "", s, q, false).unwrap();
                        assert!(e.low <= e.average && e.average > 0 && e.average <= last && e.average < 700, "{game} {card} {s:?} {q:?} {e:?}");
                        last = e.average;
                    }
                }
                let at = |s| estimate(game, card, "", s, Quality::Ultra, false).unwrap().average;
                assert!(at(Screen::Hd) >= at(Screen::Qhd) && at(Screen::Qhd) >= at(Screen::Uhd), "{game} {card}");
            }
        }
    }

    #[test]
    fn the_best_setting_is_the_highest_smooth_one() {
        let (q, up, e) = best("Cyberpunk 2077", MINE.0, MINE.1, Screen::Hd, 60).unwrap();
        assert!(q == Quality::Ultra && up && (60..64).contains(&e.average), "{q:?} {up} {e:?}");
        let (q, _, e) = best("Cyberpunk 2077", MINE.0, MINE.1, Screen::Uhd, 60).unwrap();
        assert!(q == Quality::Low && e.average < 60, "4K is too much: {e:?}");
        assert!(tips("Cyberpunk 2077", 6 << 30).0 && !tips("Granny 3", 6 << 30).0);
        assert!(tips("Granny 3", 6 << 30).1[0].contains("6 GB"));
    }
}
