//! Games people make themselves: what a game is, how it is kept and shared, and its rules.
//!
//! A game is only data: levels drawn from a fixed set of pieces. It can't hold programs, so playing
//! one from someone else can't harm a PC. The screens for it are in studio.rs.

use crate::core::{from_base64, to_base64};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

pub const HEIGHT: usize = 14;
pub const WIDTHS: (usize, usize) = (20, 200);
pub const MOST_LEVELS: usize = 20;
/// Every shared game starts with this, so a wrong paste is noticed.
const MARK: &str = "GDG1-";
/// The most a shared game may hold once unpacked.
const LIMIT: u64 = 400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tile {
    Empty,
    Ground,
    Platform,
    Spikes,
    Coin,
    Key,
    Door,
    Spring,
    Heart,
    Check,
    Walker,
    Bat,
    Ghost,
    Start,
    Goal,
    /// Platforms that move from side to side, and up and down. Only in jump games.
    Mover,
    Lift,
    Boss,
}

/// Every piece: how it is written in a saved game, its name, and what it does.
pub const TILES: [(Tile, char, &str, &str); 17] = [
    (Tile::Ground, '#', "Ground", "Solid. Nothing gets through."),
    (Tile::Platform, '=', "Platform", "Jump up through it and stand on top. Hold down to drop."),
    (Tile::Mover, 'm', "Moving platform", "Goes from side to side and takes you along. Draw a few in a row for a longer one."),
    (Tile::Lift, 'l', "Lift", "Goes up and down and takes you along. Draw a few in a row for a longer one."),
    (Tile::Spikes, '^', "Spikes", "Costs a life."),
    (Tile::Coin, 'o', "Coin", "Something to collect."),
    (Tile::Key, 'k', "Key", "Opens one door."),
    (Tile::Door, 'D', "Door", "Closed until you bring a key."),
    (Tile::Spring, 's', "Spring", "Bounces you up high. In an explore game it makes you run faster."),
    (Tile::Heart, 'h', "Heart", "One more life."),
    (Tile::Check, 'c', "Checkpoint", "You come back here after losing a life."),
    (Tile::Walker, 'w', "Walker", "Walks back and forth. Jump on it to beat it."),
    (Tile::Bat, 'b', "Bat", "Flies back and forth."),
    (Tile::Ghost, 'g', "Ghost", "Follows you slowly, even through walls."),
    (Tile::Boss, 'B', "Boss", "Big, and comes after you. Hit it 3 times to open the finish: jump on it, or in an explore game run into it right after a spring."),
    (Tile::Start, 'P', "Start", "Where you begin. Every level has one."),
    (Tile::Goal, 'G', "Finish", "Reach it to win the level."),
];

impl Tile {
    fn from(c: char) -> Tile {
        TILES.iter().find(|t| t.1 == c).map_or(Tile::Empty, |t| t.0)
    }
    /// Whether this piece does something in this kind of game.
    pub fn fits(self, style: Style) -> bool {
        style == Style::Jump || !matches!(self, Tile::Mover | Tile::Lift)
    }
    fn letter(self) -> char {
        TILES.iter().find(|t| t.0 == self).map_or('.', |t| t.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Style {
    /// Seen from the side, with jumping.
    Jump,
    /// Seen from above, walking in every direction.
    Explore,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<String>", into = "Vec<String>")]
pub struct Level {
    pub width: usize,
    tiles: Vec<Tile>,
}

/// Saved as one line of letters per row, so a game can be read and mended by hand.
impl From<Vec<String>> for Level {
    fn from(rows: Vec<String>) -> Level {
        let width = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0).clamp(WIDTHS.0, WIDTHS.1);
        let mut l = Level { width, tiles: vec![Tile::Empty; width * HEIGHT] };
        for (y, row) in rows.iter().take(HEIGHT).enumerate() {
            for (x, c) in row.chars().take(width).enumerate() {
                l.tiles[y * width + x] = Tile::from(c);
            }
        }
        l.one_start();
        l
    }
}
impl From<Level> for Vec<String> {
    fn from(l: Level) -> Vec<String> {
        l.tiles.chunks(l.width).map(|r| r.iter().map(|t| t.letter()).collect::<String>().trim_end_matches('.').to_string()).enumerate().map(|(i, r)| if i == 0 { format!("{r:.<w$}", w = l.width) } else { r }).collect()
    }
}

impl Level {
    pub fn blank(style: Style, width: usize) -> Level {
        let mut l = Level { width, tiles: vec![Tile::Empty; width * HEIGHT] };
        for x in 0..width {
            for y in 0..HEIGHT {
                let edge = match style {
                    Style::Jump => y >= HEIGHT - 2,
                    Style::Explore => x == 0 || y == 0 || x == width - 1 || y == HEIGHT - 1,
                };
                if edge {
                    l.put(x, y, Tile::Ground);
                }
            }
        }
        let floor = if style == Style::Jump { HEIGHT - 3 } else { HEIGHT / 2 };
        l.put(2, floor, Tile::Start);
        l.put(width - 3, floor, Tile::Goal);
        l
    }

    pub fn at(&self, x: usize, y: usize) -> Tile {
        if x < self.width && y < HEIGHT { self.tiles[y * self.width + x] } else { Tile::Empty }
    }

    fn put(&mut self, x: usize, y: usize, t: Tile) {
        self.tiles[y * self.width + x] = t;
    }

    /// Draws one piece. The start can be moved but never lost. Returns whether anything changed.
    pub fn draw(&mut self, x: usize, y: usize, t: Tile) -> bool {
        if x >= self.width || y >= HEIGHT || self.at(x, y) == t || self.at(x, y) == Tile::Start {
            return false;
        }
        if t == Tile::Start {
            self.tiles.iter_mut().filter(|t| **t == Tile::Start).for_each(|t| *t = Tile::Empty);
        }
        self.put(x, y, t);
        true
    }

    /// Makes the level longer or shorter at its right end.
    pub fn resize(&mut self, width: usize) {
        let width = width.clamp(WIDTHS.0, WIDTHS.1);
        let old = self.clone();
        *self = Level { width, tiles: vec![Tile::Empty; width * HEIGHT] };
        for y in 0..HEIGHT {
            for x in 0..width {
                // New room gets the same floor and ceiling as the old end.
                let t = if x < old.width { old.at(x, y) } else if old.at(old.width - 1, y) == Tile::Ground && (y == 0 || y >= HEIGHT - 2) { Tile::Ground } else { Tile::Empty };
                self.put(x, y, t);
            }
        }
        self.one_start();
    }

    fn one_start(&mut self) {
        let mut found = false;
        for t in &mut self.tiles {
            if *t == Tile::Start && std::mem::replace(&mut found, true) {
                *t = Tile::Empty;
            }
        }
        if !found {
            let free = (0..self.width).flat_map(|x| (0..HEIGHT).rev().map(move |y| (x, y))).find(|(x, y)| self.at(*x, *y) == Tile::Empty);
            let (x, y) = free.unwrap_or((1, 1));
            self.put(x, y, Tile::Start);
        }
    }

    fn places(&self) -> impl Iterator<Item = (usize, usize, Tile)> + '_ {
        self.tiles.iter().enumerate().map(|(i, t)| (i % self.width, i / self.width, *t))
    }
    pub fn count(&self, t: Tile) -> usize {
        self.tiles.iter().filter(|x| **x == t).count()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Made {
    /// The name of its file. Not shared.
    #[serde(skip)]
    pub id: String,
    pub name: String,
    pub by: String,
    pub style: Style,
    pub world: u8,
    pub hero: u8,
    /// 0 to 2: slow, normal, fast. The same for how high you jump.
    pub speed: u8,
    pub jump: u8,
    pub lives: u8,
    /// The finish only opens when every coin is collected.
    pub all_coins: bool,
    /// Seconds to finish a level in. 0 means take your time.
    pub limit: u16,
    pub hat: u8,
    pub levels: Vec<Level>,
    /// Came from someone else.
    pub received: bool,
    /// Fastest time through all levels on this PC, in seconds.
    pub best: Option<f32>,
}

impl Default for Made {
    fn default() -> Made {
        Made {
            id: String::new(), name: "My game".into(), by: String::new(), style: Style::Jump, world: 0, hero: 0, speed: 1, jump: 1, lives: 3,
            all_coins: false, limit: 0, hat: 0, levels: vec![], received: false, best: None,
        }
    }
}

pub const WORLDS: usize = 9;
pub const HEROES: usize = 6;
pub const HATS: usize = 6;

impl Made {
    /// Keeps a game from elsewhere within what the app can show and play.
    fn mended(mut self) -> Made {
        let tidy = |s: &str, n: usize| s.chars().filter(|c| !c.is_control()).take(n).collect::<String>().trim().to_string();
        (self.name, self.by) = (tidy(&self.name, 40), tidy(&self.by, 24));
        if self.name.is_empty() {
            self.name = "My game".into();
        }
        (self.world, self.hero) = (self.world.min(WORLDS as u8 - 1), self.hero.min(HEROES as u8 - 1));
        (self.speed, self.jump, self.lives) = (self.speed.min(2), self.jump.min(2), self.lives.clamp(1, 9));
        (self.hat, self.limit) = (self.hat.min(HATS as u8 - 1), self.limit.min(600));
        self.best = self.best.filter(|b| b.is_finite() && *b > 0.0);
        self.levels.truncate(MOST_LEVELS);
        if self.levels.is_empty() {
            self.levels.push(Level::blank(self.style, 40));
        }
        self
    }

    /// The text people send to each other.
    pub fn code(&self) -> String {
        let mut clean = self.clone();
        (clean.best, clean.received) = (None, false);
        let text = serde_json::to_vec(&clean).unwrap_or_default();
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let _ = z.start_file("g", zip::write::SimpleFileOptions::default());
        let _ = z.write_all(&text);
        format!("{MARK}{}", to_base64(&z.finish().map(Cursor::into_inner).unwrap_or_default()))
    }

    pub fn from_code(text: &str) -> Result<Made, String> {
        let bad = "That isn't an OneLobby game. Copy the whole code, from GDG1- to the end.";
        let at = text.find(MARK).ok_or(bad)?;
        // Chats break long lines and people copy quotes along with it.
        let body: String = text[at + MARK.len()..].chars().filter(|c| !c.is_whitespace()).take_while(|c| c.is_ascii_alphanumeric() || "+/=".contains(*c)).collect();
        let bytes = from_base64(&body).ok_or(bad)?;
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "Part of the code is missing. Copy all of it and try again.")?;
        let mut json = String::new();
        archive.by_index(0).map_err(|_| bad)?.take(LIMIT).read_to_string(&mut json).map_err(|_| bad)?;
        let made: Made = serde_json::from_str(&json).map_err(|_| "This game was made with a newer OneLobby, or part of the code is missing.")?;
        Ok(Made { received: true, best: None, ..made.mended() })
    }
}

fn folder(data: &Path) -> PathBuf {
    data.join("made-games")
}

pub fn load(data: &Path) -> Vec<Made> {
    let mut all: Vec<(std::time::SystemTime, Made)> = fs::read_dir(folder(data)).into_iter().flatten().flatten().filter_map(|f| {
        let path = f.path();
        let id = path.file_name()?.to_str()?.strip_suffix(".json")?.to_string();
        let made: Made = serde_json::from_str(&fs::read_to_string(&path).ok()?).ok()?;
        Some((f.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), Made { id, ..made.mended() }))
    }).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    all.into_iter().map(|a| a.1).collect()
}

/// Written beside the old file first, so a crash never leaves half a game.
pub fn save(data: &Path, game: &mut Made) -> Result<(), String> {
    let dir = folder(data);
    let failed = |e: std::io::Error| format!("Couldn't save your game: {e}");
    fs::create_dir_all(&dir).map_err(failed)?;
    if game.id.is_empty() {
        let stem: String = game.name.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).take(20).collect();
        let stem = format!("game-{stem}");
        game.id = (1..).map(|n| format!("{stem}-{n}")).find(|n| !dir.join(format!("{n}.json")).exists()).unwrap_or(stem);
    }
    let (file, fresh) = (dir.join(format!("{}.json", game.id)), dir.join(format!("{}.new", game.id)));
    let text = serde_json::to_string_pretty(game).map_err(|e| e.to_string())?;
    fs::write(&fresh, text).and_then(|_| fs::rename(&fresh, &file)).map_err(failed)
}

pub fn delete(data: &Path, id: &str) -> Result<(), String> {
    fs::remove_file(folder(data).join(format!("{id}.json"))).map_err(|e| format!("Couldn't delete it: {e}"))
}

/// A small finished game to begin with, because an empty screen is a hard start.
pub fn starter(style: Style) -> Made {
    let level = |rows: [&str; HEIGHT]| Level::from(rows.map(String::from).to_vec());
    let levels = match style {
        Style::Jump => vec![level([
            "................................................",
            "",
            "",
            "",
            "",
            "........................................o",
            "",
            ".......................................###",
            ".........ooo.....................oo....###",
            "........=====..............oo..........###",
            "...............oo..........==..........###",
            "..P..................w.c.........^..s..###...G",
            "##############..################################",
            "##############..################################",
        ]), level([
            "............................................",
            "",
            "",
            "",
            "",
            "",
            "....................o.o",
            "",
            "...............o",
            "...........................................#",
            "..............mmm.....####.................#",
            "..P.......................c......B.......G.#",
            "########................####################",
            "########................####################",
        ])],
        Style::Explore => vec![level([
            "##############################",
            "#........#.........#.........#",
            "#........#....o....#....o....#",
            "#..o.....#.........#.........#",
            "#........#...###...#...^.^...#",
            "#............###.............#",
            "#............###.......w.....#",
            "#..P.....#.........#.........#",
            "#........#....b....#....o....#",
            "##########.........#######D###",
            "#........#.........#.........#",
            "#.k................#......G..#",
            "#........#....o....#.........#",
            "##############################",
        ])],
    };
    Made { style, world: if style == Style::Jump { 0 } else { 5 }, levels, ..Default::default() }
}

// -------------------------------------------------------------------------- playing

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moves {
    /// -1 to 1.
    pub x: f32,
    pub y: f32,
    pub jump: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Playing,
    Won,
    Over,
}

/// Something worth showing with a little effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Coin,
    Pick,
    Beat,
    Hurt,
    Bounce,
    Jump,
    /// At the finish without every coin.
    NotYet,
    /// At the finish while a boss is still there.
    BossFirst,
    /// The boss was hit but isn't beaten yet.
    Hit,
}

#[derive(Clone, Debug)]
pub struct Foe {
    pub kind: Tile,
    pub x: f32,
    pub y: f32,
    pub way: f32,
    fall: f32,
    home: (f32, f32),
    /// Only a boss has these: hits left, seconds it is dazed, and seconds until it jumps.
    pub health: u8,
    pub dazed: f32,
    hop: f32,
}

pub const BOSS_HEALTH: u8 = 3;
/// Half the size of a boss.
const BIG: f32 = 0.9;

/// A platform that moves. `x` is its left end and `y` its top.
#[derive(Clone, Debug)]
pub struct Ride {
    pub x: f32,
    pub y: f32,
    pub long: usize,
    pub up: bool,
    way: f32,
    home: (f32, f32),
}

#[derive(Clone, Debug)]
pub struct Run {
    pub level: Level,
    style: Style,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub facing: f32,
    pub grounded: bool,
    speed: f32,
    leap: f32,
    pub lives: u8,
    pub coins: usize,
    pub total: usize,
    pub keys: usize,
    all_coins: bool,
    /// Seconds allowed for this level. 0 means there is no limit.
    pub limit: f32,
    pub foes: Vec<Foe>,
    pub rides: Vec<Ride>,
    /// The moving platform under the player.
    riding: Option<usize>,
    back: (f32, f32),
    pub state: State,
    pub time: f32,
    /// Can't be hurt for this long, right after coming back.
    pub safe: f32,
    boost: f32,
    coyote: f32,
    wish: f32,
    held: bool,
    jumped: bool,
    pub events: Vec<(Event, f32, f32)>,
}

/// The rules run in steps of this length, so a game plays the same on every PC.
pub const STEP: f32 = 1.0 / 120.0;
const GRAVITY: f32 = 42.0;
const HALF: f32 = 0.34;
const GAP: f32 = 0.001;

/// The speed needed to rise this many tiles.
fn rise(tiles: f32) -> f32 {
    -(2.0 * GRAVITY * tiles).sqrt()
}

impl Run {
    pub fn new(game: &Made, level: usize, lives: u8) -> Run {
        let level = game.levels[level.min(game.levels.len() - 1)].clone();
        let middle = |x: usize, y: usize| (x as f32 + 0.5, y as f32 + 0.5);
        let start = level.places().find(|p| p.2 == Tile::Start).map_or((1.5, 1.5), |p| middle(p.0, p.1));
        let mut r = Run {
            style: game.style, x: start.0, y: start.1, vx: 0.0, vy: 0.0, facing: 1.0, grounded: false,
            speed: [5.0, 7.0, 9.5][game.speed.min(2) as usize], leap: rise([2.4, 3.4, 4.6][game.jump.min(2) as usize]),
            lives, coins: 0, total: level.count(Tile::Coin), keys: 0, all_coins: game.all_coins, limit: game.limit as f32, foes: vec![], rides: vec![], riding: None, back: start, state: State::Playing,
            time: 0.0, safe: 0.0, boost: 0.0, coyote: 0.0, wish: 0.0, held: true, jumped: false, events: vec![], level,
        };
        for (x, y, t) in r.level.clone().places() {
            if matches!(t, Tile::Walker | Tile::Bat | Tile::Ghost | Tile::Boss) {
                let (fx, mut fy) = middle(x, y);
                if t == Tile::Boss && game.style == Style::Jump {
                    // Its feet are on the square it was drawn on.
                    fy = y as f32 + 1.0 - BIG - GAP;
                }
                r.foes.push(Foe { kind: t, x: fx, y: fy, way: -1.0, fall: 0.0, home: (fx, fy), health: BOSS_HEALTH, dazed: 0.0, hop: 2.0 });
                r.level.put(x, y, Tile::Empty);
            } else if matches!(t, Tile::Mover | Tile::Lift) {
                let up = t == Tile::Lift;
                // Pieces drawn side by side are one long platform. They arrive row by row, left to right.
                let joins = |m: &Ride| m.up == up && m.y == y as f32 && m.x + m.long as f32 == x as f32;
                match r.rides.last_mut().filter(|m| joins(m)) {
                    _ if game.style != Style::Jump => {}
                    Some(m) => m.long += 1,
                    None => r.rides.push(Ride { x: x as f32, y: y as f32, long: 1, up, way: 1.0, home: (x as f32, y as f32) }),
                }
                r.level.put(x, y, Tile::Empty);
            } else if t == Tile::Start {
                r.level.put(x, y, Tile::Empty);
            }
        }
        r
    }

    fn tall(&self) -> f32 {
        if self.style == Style::Jump { 0.44 } else { HALF }
    }

    fn solid(&self, x: i32, y: i32) -> bool {
        if x < 0 || x >= self.level.width as i32 {
            return true;
        }
        if y < 0 || y >= HEIGHT as i32 {
            // In a jump game you can leap above the picture and fall out of the bottom.
            return self.style == Style::Explore;
        }
        matches!(self.level.at(x as usize, y as usize), Tile::Ground | Tile::Door)
    }

    fn blocked(&self, x: f32, y: f32, hx: f32, hy: f32) -> bool {
        cells(x, y, hx, hy).any(|(cx, cy)| self.solid(cx, cy))
    }

    /// Opens a door that is being walked into, together with the doors attached to it.
    fn open_doors(&mut self, x: f32, y: f32) {
        let hy = self.tall();
        let door = |r: &Run, (cx, cy): (i32, i32)| cx >= 0 && cy >= 0 && r.level.at(cx as usize, cy as usize) == Tile::Door;
        while self.keys > 0 {
            let Some(first) = cells(x, y, HALF, hy).find(|c| door(self, *c)) else { return };
            self.keys -= 1;
            self.events.push((Event::Pick, first.0 as f32 + 0.5, first.1 as f32 + 0.5));
            let mut next = vec![first];
            while let Some((cx, cy)) = next.pop() {
                if door(self, (cx, cy)) {
                    self.level.put(cx as usize, cy as usize, Tile::Empty);
                    next.extend([(cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)]);
                }
            }
        }
    }

    pub fn step(&mut self, m: Moves) {
        if self.state != State::Playing {
            return;
        }
        self.time += STEP;
        if self.limit > 0.0 && self.time >= self.limit {
            self.state = State::Over;
            return;
        }
        self.move_rides();
        for t in [&mut self.safe, &mut self.boost, &mut self.coyote, &mut self.wish] {
            *t = (*t - STEP).max(0.0);
        }
        let speed = if self.boost > 0.0 { self.speed * 1.8 } else { self.speed };
        let (mut wx, mut wy) = (m.x.clamp(-1.0, 1.0), m.y.clamp(-1.0, 1.0));
        if wx.abs() > 0.1 {
            self.facing = wx.signum();
        }
        if self.style == Style::Explore {
            // Walking slantwise isn't faster.
            let long = wx.hypot(wy).max(1.0);
            (wx, wy) = (wx / long, wy / long);
            self.vx = toward(self.vx, wx * speed, 80.0 * STEP);
            self.vy = toward(self.vy, wy * speed, 80.0 * STEP);
        } else {
            self.vx = toward(self.vx, wx * speed, if self.grounded { 75.0 } else { 50.0 } * STEP);
            if m.jump && !self.held {
                self.wish = 0.12;
            }
            // A jump still counts just after leaving a ledge, or just before landing.
            if self.wish > 0.0 && self.coyote > 0.0 {
                (self.vy, self.wish, self.coyote, self.jumped) = (self.leap, 0.0, 0.0, true);
                self.events.push((Event::Jump, self.x, self.y + self.tall()));
            }
            // Letting go early makes a smaller jump.
            let pull = if self.jumped && self.vy < 0.0 && !m.jump { GRAVITY * 2.4 } else { GRAVITY };
            self.vy = (self.vy + pull * STEP).min(19.0);
        }
        self.held = m.jump;
        self.travel(m.y > 0.5);
        self.touch();
        self.move_foes();
        if self.state == State::Playing && self.y > HEIGHT as f32 + 1.5 {
            self.safe = 0.0;
            self.hurt();
        }
    }

    /// Whether time ran out, so the end can say so.
    pub fn too_late(&self) -> bool {
        self.state == State::Over && self.limit > 0.0 && self.time >= self.limit
    }

    fn move_rides(&mut self) {
        for i in 0..self.rides.len() {
            let m = &self.rides[i];
            let (dx, dy) = if m.up { (0.0, -m.way * 2.0 * STEP) } else { (m.way * 2.4 * STEP, 0.0) };
            let half = m.long as f32 / 2.0;
            let far = (m.x + dx - m.home.0).abs().max((m.y + dy - m.home.1).abs()) > 3.0;
            if far || self.blocked(m.x + dx + half, m.y + dy + 0.15, half - 0.02, 0.13) {
                self.rides[i].way = -self.rides[i].way;
                continue;
            }
            (self.rides[i].x, self.rides[i].y) = (self.rides[i].x + dx, self.rides[i].y + dy);
            // Takes the player along, unless a wall or ceiling is in the way.
            if self.riding == Some(i) && !self.blocked(self.x + dx, self.y + dy, HALF, self.tall()) {
                (self.x, self.y) = (self.x + dx, self.y + dy);
            }
        }
    }

    fn travel(&mut self, drop: bool) {
        let hy = self.tall();
        let to = self.x + self.vx * STEP;
        self.open_doors(to, self.y);
        if self.blocked(to, self.y, HALF, hy) {
            self.x = if self.vx > 0.0 { (to + HALF).floor() - HALF - GAP } else { (to - HALF).floor() + 1.0 + HALF + GAP };
            self.vx = 0.0;
        } else {
            self.x = to;
        }
        let was = self.y + hy;
        let to = self.y + self.vy * STEP;
        self.open_doors(self.x, to);
        (self.grounded, self.riding) = (false, None);
        if self.blocked(self.x, to, HALF, hy) {
            if self.vy > 0.0 {
                self.y = (to + hy).floor() - hy - GAP;
                self.grounded = self.style == Style::Jump;
            } else {
                self.y = (to - hy).floor() + 1.0 + hy + GAP;
            }
            self.vy = 0.0;
        } else {
            let top = (to + hy).floor();
            let over = |r: &Run| cells(r.x, top + 0.5, HALF, 0.1).any(|(x, y)| x >= 0 && y >= 0 && r.level.at(x as usize, y as usize) == Tile::Platform);
            if self.style == Style::Jump && self.vy >= 0.0 && !drop && was <= top + GAP && over(self) {
                (self.y, self.vy, self.grounded) = (top - hy - GAP, 0.0, true);
            } else if let Some(i) = self.rides.iter().position(|m| {
                // A little slack, because the platform itself moved this step.
                self.vy >= 0.0 && !drop && was <= m.y + 0.03 && to + hy >= m.y - GAP * 2.0 && self.x + HALF > m.x && self.x - HALF < m.x + m.long as f32
            }).filter(|i| !self.blocked(self.x, self.rides[*i].y - hy - GAP, HALF, hy)) {
                (self.y, self.vy, self.grounded, self.riding) = (self.rides[i].y - hy - GAP, 0.0, true, Some(i));
            } else {
                self.y = to;
            }
        }
        if self.grounded {
            (self.coyote, self.jumped) = (0.09, false);
        }
    }

    /// Everything that happens by touching a piece.
    fn touch(&mut self) {
        let hy = self.tall();
        for (cx, cy) in cells(self.x, self.y, HALF - 0.06, hy - 0.06).collect::<Vec<_>>() {
            if cx < 0 || cy < 0 {
                continue;
            }
            let (x, y) = (cx as usize, cy as usize);
            let (mx, my) = (cx as f32 + 0.5, cy as f32 + 0.5);
            let take = |r: &mut Run, e: Event| {
                r.level.put(x, y, Tile::Empty);
                r.events.push((e, mx, my));
            };
            match self.level.at(x, y) {
                Tile::Coin => {
                    self.coins += 1;
                    take(self, Event::Coin);
                }
                Tile::Key => {
                    self.keys += 1;
                    take(self, Event::Pick);
                }
                Tile::Heart => {
                    self.lives = (self.lives + 1).min(9);
                    take(self, Event::Pick);
                }
                Tile::Check if self.back != (mx, my) => {
                    self.back = (mx, my);
                    self.events.push((Event::Pick, mx, my));
                }
                Tile::Spring if self.style == Style::Explore => self.boost = 1.5,
                Tile::Spring if self.vy > 0.0 => {
                    (self.vy, self.jumped) = (rise(6.4), false);
                    self.events.push((Event::Bounce, mx, my));
                }
                // A little forgiving: only the points hurt.
                Tile::Spikes if (self.x - mx).abs() < HALF + 0.28 && self.y + hy > my - 0.15 => self.hurt(),
                Tile::Goal if self.foes.iter().any(|f| f.kind == Tile::Boss) => {
                    if self.events.iter().all(|e| e.0 != Event::BossFirst) {
                        self.events.push((Event::BossFirst, mx, my));
                    }
                }
                Tile::Goal if self.all_coins && self.coins < self.total => {
                    if self.events.iter().all(|e| e.0 != Event::NotYet) {
                        self.events.push((Event::NotYet, mx, my));
                    }
                }
                Tile::Goal => self.state = State::Won,
                _ => {}
            }
            if self.state != State::Playing {
                return;
            }
        }
    }

    fn move_foes(&mut self) {
        let jump = self.style == Style::Jump;
        let mut foes = std::mem::take(&mut self.foes);
        foes.retain_mut(|f| {
            match f.kind {
                Tile::Walker => {
                    let to = f.x + f.way * 2.2 * STEP;
                    if jump {
                        f.fall = (f.fall + GRAVITY * STEP).min(15.0);
                        let down = f.y + f.fall * STEP;
                        let on = self.blocked(f.x, down, HALF, 0.4) || cells(f.x, down.floor() + 1.1, 0.1, 0.05).any(|(x, y)| x >= 0 && y >= 0 && down + 0.4 >= y as f32 && self.level.at(x as usize, y as usize) == Tile::Platform);
                        if on {
                            (f.y, f.fall) = ((down + 0.4).floor() - 0.4 - GAP, 0.0);
                        } else {
                            f.y = down;
                        }
                        // Turns around at walls and at the edge of a ledge.
                        let (ax, ay) = ((to + f.way * HALF).floor() as i32, (f.y + 0.6).floor() as i32);
                        let floor = self.solid(ax, ay) || (ax >= 0 && ay >= 0 && self.level.at(ax as usize, ay as usize) == Tile::Platform);
                        if self.blocked(to, f.y, HALF, 0.38) || (on && !floor) { f.way = -f.way } else { f.x = to }
                    } else if self.blocked(to, f.y, HALF, HALF) {
                        f.way = -f.way;
                    } else {
                        f.x = to;
                    }
                }
                Tile::Bat => {
                    // From above it flies up and down, so the two kinds differ there too.
                    let (dx, dy) = if jump { (f.way * 3.0 * STEP, 0.0) } else { (0.0, f.way * 3.0 * STEP) };
                    let far = (f.x + dx - f.home.0).abs().max((f.y + dy - f.home.1).abs()) > 4.0;
                    if far || self.blocked(f.x + dx, f.y + dy, 0.3, 0.25) {
                        f.way = -f.way;
                    } else {
                        (f.x, f.y) = (f.x + dx, f.y + dy);
                    }
                }
                Tile::Boss => self.move_boss(f),
                _ => {
                    let (dx, dy) = (self.x - f.x, self.y - f.y);
                    let away = dx.hypot(dy);
                    if away < 9.0 && away > 0.05 {
                        (f.x, f.y) = (f.x + dx / away * 1.7 * STEP, f.y + dy / away * 1.7 * STEP);
                        f.way = if dx < 0.0 { -1.0 } else { 1.0 };
                    }
                }
            }
            f.y < HEIGHT as f32 + 2.0
        });
        let hy = self.tall();
        let mut hurt = false;
        foes.retain_mut(|f| {
            if f.kind == Tile::Boss {
                if f.dazed > 0.0 || (f.x - self.x).abs() > HALF + BIG - 0.16 || (f.y - self.y).abs() > hy + BIG - 0.1 {
                    return true;
                }
                let hit = if jump { self.vy > 0.0 && self.y + hy < f.y - 0.3 } else { self.boost > 0.0 };
                if !hit {
                    hurt = true;
                    return true;
                }
                if jump {
                    (self.vy, self.jumped) = (rise(3.0), false);
                }
                (self.boost, self.safe) = (0.0, self.safe.max(0.9));
                (f.health, f.dazed, f.hop) = (f.health - 1, 1.3, 2.0);
                self.events.push((if f.health == 0 { Event::Beat } else { Event::Hit }, f.x, f.y));
                return f.health > 0;
            }
            if (f.x - self.x).abs() > HALF + 0.24 || (f.y - self.y).abs() > hy + 0.26 {
                return true;
            }
            // Coming down on its head. Ghosts have nothing to land on.
            if jump && f.kind != Tile::Ghost && self.vy > 0.0 && self.y + hy < f.y + 0.12 {
                (self.vy, self.jumped) = (rise(1.8), false);
                self.events.push((Event::Beat, f.x, f.y));
                return false;
            }
            hurt = true;
            true
        });
        self.foes = foes;
        if hurt {
            self.hurt();
        }
    }

    /// Comes after the player, faster each time it is hit.
    fn move_boss(&self, f: &mut Foe) {
        f.dazed = (f.dazed - STEP).max(0.0);
        let speed = (1.7 + 0.6 * (BOSS_HEALTH - f.health) as f32) * STEP;
        let (dx, dy) = (self.x - f.x, self.y - f.y);
        let awake = f.dazed == 0.0 && dx.hypot(dy) < 13.0;
        if dx.abs() > 0.3 {
            f.way = dx.signum();
        }
        if self.style == Style::Explore {
            let long = dx.hypot(dy);
            if awake && long > 0.05 {
                for (x, y) in [(dx / long * speed, 0.0), (0.0, dy / long * speed)] {
                    if !self.blocked(f.x + x, f.y + y, BIG - 0.05, BIG - 0.05) {
                        (f.x, f.y) = (f.x + x, f.y + y);
                    }
                }
            }
            return;
        }
        f.fall = (f.fall + GRAVITY * STEP).min(15.0);
        let to = f.y + f.fall * STEP;
        // A little narrower than it looks, so it fits where it was drawn.
        let wide = BIG - 0.1;
        let level = |x: f32, y: f32| cells(x, y, wide, 0.02).any(|(x, y)| self.solid(x, y) || (x >= 0 && y >= 0 && self.level.at(x as usize, y as usize) == Tile::Platform));
        if self.blocked(f.x, to, wide, BIG) || (f.fall >= 0.0 && f.y + BIG <= (to + BIG).floor() && level(f.x, to + BIG)) {
            if f.fall > 0.0 {
                let y = (to + BIG).floor() - BIG - GAP;
                if y <= to && to - y < 0.5 {
                    f.y = y;
                }
                f.hop -= STEP;
                let step = f.x + f.way * speed;
                // Stays on its ledge.
                let front = cells(step + f.way * wide, f.y + BIG + 0.1, 0.02, 0.02).any(|(x, y)| self.solid(x, y) || (x >= 0 && y >= 0 && self.level.at(x as usize, y as usize) == Tile::Platform));
                if awake && dx.abs() > 0.3 && front && !self.blocked(step, f.y, wide, BIG - 0.02) {
                    f.x = step;
                }
                if awake && f.hop <= 0.0 {
                    (f.fall, f.hop) = (rise(1.6), 2.4);
                    return;
                }
            }
            f.fall = 0.0;
        } else {
            f.y = to;
        }
    }

    fn hurt(&mut self) {
        if self.safe > 0.0 {
            return;
        }
        self.events.push((Event::Hurt, self.x, self.y));
        self.lives = self.lives.saturating_sub(1);
        if self.lives == 0 {
            self.state = State::Over;
            return;
        }
        (self.x, self.y, self.vx, self.vy, self.safe, self.boost) = (self.back.0, self.back.1, 0.0, 0.0, 1.2, 0.0);
        for f in &mut self.foes {
            (f.x, f.y, f.fall, f.hop) = (f.home.0, f.home.1, 0.0, 2.0);
        }
    }
}

fn toward(now: f32, want: f32, most: f32) -> f32 {
    now + (want - now).clamp(-most, most)
}

/// The squares a box touches.
fn cells(x: f32, y: f32, hx: f32, hy: f32) -> impl Iterator<Item = (i32, i32)> {
    let (left, right) = ((x - hx).floor() as i32, (x + hx).floor() as i32);
    let (top, bottom) = ((y - hy).floor() as i32, (y + hy).floor() as i32);
    (top..=bottom).flat_map(move |cy| (left..=right).map(move |cx| (cx, cy)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    fn game(style: Style, rows: &[&str]) -> Made {
        let mut all: Vec<String> = rows.iter().map(|r| r.to_string()).collect();
        while all.len() < HEIGHT {
            all.insert(0, String::new());
        }
        Made { style, levels: vec![Level::from(all)], ..Default::default() }
    }
    fn play(r: &mut Run, seconds: f32, m: Moves) {
        for _ in 0..(seconds / STEP) as usize {
            r.step(m);
        }
    }
    const RIGHT: Moves = Moves { x: 1.0, y: 0.0, jump: false };
    const STILL: Moves = Moves { x: 0.0, y: 0.0, jump: false };

    /// Looks for any way to win, trying the buttons a person has.
    fn can_be_won(g: &Made, level: usize) -> bool {
        let ways: &[(f32, f32)] = if g.style == Style::Jump { &[(1.0, 0.0), (0.0, 0.0), (-1.0, 0.0)] } else { &[(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] };
        let jumps: &[bool] = if g.style == Style::Jump { &[false, true] } else { &[false] };
        let (mut line, mut seen) = (VecDeque::from([Run::new(g, level, 1)]), HashSet::new());
        while let Some(r) = line.pop_front() {
            for (x, y) in ways {
                for jump in jumps {
                    let mut n = r.clone();
                    n.events.clear();
                    for i in 0..14 {
                        // Lets go for a moment first, so a held button counts as a new press.
                        n.step(Moves { x: *x, y: *y, jump: *jump && (i > 0 || !n.grounded) });
                    }
                    match n.state {
                        State::Won => return true,
                        State::Over => continue,
                        State::Playing => {}
                    }
                    let foes: i32 = n.foes.iter().map(|f| f.x as i32 + f.health as i32 * 1000).sum::<i32>() + n.rides.iter().map(|m| ((m.x + m.y) as i32 * 2 + (m.way > 0.0) as i32) * 7).sum::<i32>();
                    if seen.len() < 150_000 && seen.insert(((n.x * 2.0) as i32, (n.y * 2.0) as i32, (n.vy / 5.0) as i32, n.keys, n.coins, foes)) {
                        line.push_back(n);
                    }
                }
            }
        }
        false
    }

    #[test]
    fn the_starter_games_can_be_won() {
        for style in [Style::Jump, Style::Explore] {
            let g = starter(style);
            for (n, l) in g.levels.iter().enumerate() {
                // A long level is checked in two parts: up to the checkpoint, and on from there.
                let Some((x, y, _)) = l.places().find(|p| p.2 == Tile::Check).filter(|_| n > 0) else {
                    assert!(can_be_won(&g, n), "{style:?} level {}", n + 1);
                    continue;
                };
                let (mut to, mut on) = (l.clone(), l.clone());
                to.tiles.iter_mut().filter(|t| matches!(t, Tile::Boss | Tile::Goal)).for_each(|t| *t = Tile::Empty);
                // Coins only give the search more to remember.
                [&mut to, &mut on].into_iter().flat_map(|l| &mut l.tiles).filter(|t| **t == Tile::Coin).for_each(|t| *t = Tile::Empty);
                to.put(x, y, Tile::Goal);
                on.draw(x, y, Tile::Start);
                for (part, level) in [("to", to), ("from", on)] {
                    assert!(can_be_won(&Made { levels: vec![level], ..g.clone() }, 0), "{style:?} level {} {part} the checkpoint", n + 1);
                }
            }
            assert_eq!(g.levels[0].count(Tile::Start), 1);
        }
        for style in [Style::Jump, Style::Explore] {
            assert!(can_be_won(&Made { style, levels: vec![Level::blank(style, 24)], ..Default::default() }, 0), "a new empty level");
        }
        assert!(!can_be_won(&game(Style::Explore, &["####################", "P..#......G", "####################"]), 0), "a walled-in player can't win");
    }

    #[test]
    fn walking_jumping_and_falling() {
        let g = game(Style::Jump, &["", "P...#", "######", "######"]);
        let mut r = Run::new(&g, 0, 3);
        play(&mut r, 0.5, STILL);
        assert!(r.grounded && (r.y - 11.56).abs() < 0.01, "stands on the ground: {}", r.y);
        play(&mut r, 1.0, RIGHT);
        assert!(r.x < 4.0 - HALF + 0.01 && r.x > 3.5, "stops at the wall: {}", r.x);
        let (mut top, floor) = (r.y, r.y);
        for _ in 0..120 {
            r.step(Moves { jump: true, ..STILL });
            top = top.min(r.y);
        }
        assert!((3.0..3.6).contains(&(floor - top)), "a normal jump is a little over 3 high: {}", floor - top);
        assert!(r.grounded, "holding the button doesn't jump again");
        r.step(STILL);
        let mut small = r.y;
        for i in 0..120 {
            r.step(Moves { jump: i < 6, ..STILL });
            small = small.min(r.y);
        }
        assert!(floor - small < 2.2, "a tap is a small jump: {}", floor - small);
        // Out over the edge and down.
        let mut r = Run::new(&game(Style::Jump, &["P", "###", "###"]), 0, 3);
        let mut steps = 0;
        while r.lives == 3 && steps < 400 {
            r.step(RIGHT);
            steps += 1;
        }
        assert!(r.lives == 2 && (r.x, r.y) == (0.5, 11.5) && r.safe > 1.0, "back at the start, and safe for a moment");
        play(&mut r, 9.0, RIGHT);
        assert_eq!((r.lives, r.state), (0, State::Over));
    }

    #[test]
    fn platforms_springs_and_ledges() {
        let g = game(Style::Jump, &["", "==", "", "P", "###", "###"]);
        let mut r = Run::new(&g, 0, 3);
        play(&mut r, 0.3, STILL);
        play(&mut r, 1.2, Moves { jump: true, ..STILL });
        assert!((r.y - 8.56).abs() < 0.01, "jumped up through it and stands on top: {}", r.y);
        play(&mut r, 0.6, Moves { y: 1.0, ..STILL });
        assert!((r.y - 11.56).abs() < 0.01, "down drops through: {}", r.y);
        let mut r = Run::new(&game(Style::Jump, &["P", "", "", "s", "##", "##"]), 0, 3);
        let mut top = 99.0f32;
        for i in 0..240 {
            r.step(STILL);
            if i > 60 { top = top.min(r.y) }
        }
        assert!(top < 6.5, "a spring throws you high: {top}");
    }

    #[test]
    fn keys_doors_coins_and_the_finish() {
        let mut g = game(Style::Jump, &["##########", "...D", "...D......G", "P.kD.o", "###########", "###########"]);
        let mut r = Run::new(&g, 0, 3);
        play(&mut r, 1.5, RIGHT);
        assert!((r.keys, r.coins) == (0, 1) && r.x > 5.0, "the key opened the whole door: {} {} {}", r.keys, r.coins, r.x);
        g.levels[0].draw(2, 11, Tile::Empty);
        let mut r = Run::new(&g, 0, 3);
        play(&mut r, 1.5, RIGHT);
        assert!(r.x < 3.0, "closed without a key");

        let mut g = game(Style::Explore, &["#######", "#P.G.o#", "#######"]);
        let mut r = Run::new(&g, 0, 3);
        play(&mut r, 1.0, RIGHT);
        assert_eq!(r.state, State::Won);
        g.all_coins = true;
        let mut r = Run::new(&g, 0, 3);
        play(&mut r, 0.45, RIGHT);
        assert_eq!((r.state, r.events.iter().filter(|e| e.0 == Event::NotYet).count()), (State::Playing, 1));
        play(&mut r, 1.0, RIGHT);
        play(&mut r, 1.0, Moves { x: -1.0, ..STILL });
        assert_eq!(r.state, State::Won);
    }

    #[test]
    fn enemies_hurt_and_can_be_beaten() {
        let mut r = Run::new(&game(Style::Jump, &["P......w..#", "###########", "###########"]), 0, 3);
        play(&mut r, 5.0, STILL);
        assert!(r.lives < 3, "a walker costs a life");
        let mut r = Run::new(&game(Style::Jump, &["P", "", "", "", "w", "#", "#"]), 0, 3);
        play(&mut r, 1.0, STILL);
        assert_eq!((r.lives, r.foes.len()), (3, 0), "landing on it beats it");
        // Walkers stay on their ledge.
        let mut r = Run::new(&game(Style::Jump, &["......w", ".....###", "", "", "P", "##", "##"]), 0, 3);
        play(&mut r, 8.0, STILL);
        assert!(r.foes.len() == 1 && (r.foes[0].y - 7.6).abs() < 0.05 && (4.9..8.1).contains(&r.foes[0].x), "{:?}", r.foes);
        let mut r = Run::new(&game(Style::Explore, &["P..#..g"]), 0, 1);
        play(&mut r, 6.0, STILL);
        assert_eq!(r.state, State::Over, "a ghost comes through walls");
        for (tile, back) in [("^", 0.5), ("c..^", 2.5)] {
            let mut r = Run::new(&game(Style::Explore, &[&format!("P.{tile}")]), 0, 3);
            for _ in 0..200 {
                if r.lives == 3 { r.step(RIGHT) }
            }
            assert_eq!((r.lives, r.x), (2, back), "{tile}");
        }
    }

    #[test]
    fn moving_platforms_take_you_along() {
        let mut r = Run::new(&game(Style::Jump, &["", "....P", "....mmm", "", "", ""]), 0, 1);
        assert!(r.rides.len() == 1 && r.rides[0].long == 3 && r.level.count(Tile::Mover) == 0);
        let (mut left, mut right) = (99.0f32, 0.0f32);
        for i in 0..1200 {
            r.step(STILL);
            assert!(r.state == State::Playing, "fell off after {i} steps");
            if i > 60 {
                assert!(r.grounded, "stands still on it, step {i}");
                (left, right) = (left.min(r.x), right.max(r.x));
            }
        }
        assert!(right - left > 5.0, "carried from side to side: {left} to {right}");
        let mut r = Run::new(&game(Style::Jump, &["", "", "", "", "....P", "....l", "", "", "", ""]), 0, 1);
        let (mut top, mut low) = (99.0f32, 0.0f32);
        for i in 0..1200 {
            r.step(STILL);
            if i > 60 {
                assert!(r.grounded && r.state == State::Playing, "step {i}");
                (top, low) = (top.min(r.y), low.max(r.y));
            }
        }
        assert!(low - top > 5.0, "carried up and down: {top} to {low}");
        // A ceiling stops the lift instead of pushing anyone into it.
        let mut r = Run::new(&game(Style::Jump, &["...###", "", "", "....P", "....l", "", "", "", ""]), 0, 1);
        for _ in 0..1200 {
            r.step(STILL);
            assert!(!r.blocked(r.x, r.y, HALF - 0.01, r.tall() - 0.01), "pushed into the ceiling");
        }
        // You can jump up through one, and drop off it.
        let mut r = Run::new(&game(Style::Jump, &["", "llllll", "", "P", "######", "######"]), 0, 1);
        r.rides[0].way = 0.0;
        play(&mut r, 0.3, STILL);
        play(&mut r, 1.2, Moves { jump: true, ..STILL });
        assert!(r.riding == Some(0) && r.y < 9.0, "{}", r.y);
        play(&mut r, 0.6, Moves { y: 1.0, ..STILL });
        assert!((r.y - 11.56).abs() < 0.01, "{}", r.y);
        assert!(can_be_won(&game(Style::Jump, &["", "P...........G", "##..mm.....##", "##.........##"]), 0), "the only way over is the platform");
        assert!(!can_be_won(&game(Style::Jump, &["", "P...........G", "##.........##", "##.........##"]), 0));
        assert!(Run::new(&game(Style::Explore, &["P.mm.l"]), 0, 1).rides.is_empty());
    }

    #[test]
    fn a_boss_guards_the_finish() {
        let g = game(Style::Jump, &["P", "", "", "B......G", "#########", "#########"]);
        let mut r = Run::new(&g, 0, 3);
        r.x = r.foes[0].x;
        play(&mut r, 0.7, STILL);
        assert!((r.foes[0].health, r.lives) == (2, 3) && r.foes[0].dazed > 0.0, "{:?}", r.foes);
        let mut r = Run::new(&game(Style::Jump, &["P..B..#", "#######", "#######"]), 0, 3);
        play(&mut r, 4.0, STILL);
        assert!(r.lives < 3, "it comes and gets you");
        let g = game(Style::Jump, &["#P.G", "####", "####"]);
        let mut r = Run::new(&g, 0, 3);
        r.foes.push(Foe { kind: Tile::Boss, x: 15.0, y: 3.0, way: 1.0, fall: 0.0, home: (15.0, 3.0), health: 1, dazed: 99.0, hop: 9.0 });
        play(&mut r, 0.2, RIGHT);
        for _ in 0..30 { r.step(RIGHT) }
        assert_eq!(r.state, State::Playing, "closed while the boss is there");
        r.foes.clear();
        play(&mut r, 0.6, Moves { x: -1.0, ..STILL });
        play(&mut r, 0.6, RIGHT);
        assert_eq!(r.state, State::Won);
        assert!(can_be_won(&game(Style::Jump, &["", "", "", "P.......B...G#", "##############", "##############"]), 0));
        // It stays on its own ledge.
        let mut r = Run::new(&game(Style::Jump, &["", "........B", "......#####", "", "P", "##", "##"]), 0, 3);
        play(&mut r, 12.0, STILL);
        assert!(r.foes.len() == 1 && r.foes[0].y < 9.0, "{:?}", r.foes);
        // From above, running into it counts only with a spring's speed.
        let mut r = Run::new(&game(Style::Explore, &["", "P.s.B..", ""]), 0, 3);
        play(&mut r, 0.8, RIGHT);
        assert!(r.foes[0].health == 2 && r.lives == 3, "{:?} {}", r.foes, r.lives);
        let mut r = Run::new(&game(Style::Explore, &["", "P...B..", ""]), 0, 3);
        play(&mut r, 0.8, RIGHT);
        assert!(r.foes[0].health == 3 && r.lives == 2);
    }

    #[test]
    fn a_time_limit_ends_the_level() {
        let g = Made { limit: 2, ..starter(Style::Jump) };
        let mut r = Run::new(&g, 0, 3);
        play(&mut r, 1.9, STILL);
        assert!(r.state == State::Playing && !r.too_late());
        play(&mut r, 0.2, STILL);
        assert!(r.state == State::Over && r.too_late() && r.lives == 3);
    }

    #[test]
    fn nobody_gets_through_walls_or_out_of_the_map() {
        // Mashes the buttons in an odd but repeatable way.
        for (style, level) in [(Style::Jump, 0), (Style::Jump, 1), (Style::Explore, 0)] {
            let mut g = starter(style);
            (g.speed, g.jump) = (2, 2);
            let (mut r, mut seed) = (Run::new(&g, level, 9), 7u32);
            let mut m = STILL;
            for i in 0..60_000 {
                if i % 9 == 0 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let pick = |n: u32| ((seed >> n) % 3) as f32 - 1.0;
                    m = Moves { x: pick(8), y: pick(14), jump: seed >> 20 & 1 == 1 };
                }
                r.lives = 9;
                r.step(m);
                if r.state == State::Won {
                    r = Run::new(&g, level, 9);
                }
                assert!(r.x.is_finite() && (0.0..=r.level.width as f32).contains(&r.x), "{style:?} {}", r.x);
                assert!(!r.blocked(r.x, r.y, HALF - 0.01, r.tall() - 0.01), "{style:?} inside a wall at {} {}", r.x, r.y);
            }
        }
    }

    #[test]
    fn drawing_keeps_one_start() {
        let mut l = Level::blank(Style::Jump, 24);
        assert!(l.draw(5, 5, Tile::Start) && l.count(Tile::Start) == 1 && l.at(5, 5) == Tile::Start);
        assert!(!l.draw(5, 5, Tile::Empty), "it can't be erased");
        assert!(!l.draw(99, 5, Tile::Coin) && !l.draw(3, 99, Tile::Coin));
        assert!(l.draw(20, 5, Tile::Start));
        l.resize(5);
        assert_eq!((l.width, l.count(Tile::Start)), (20, 1), "a start that was cut off comes back");
        l.resize(30);
        assert_eq!((l.at(29, 13), l.at(29, 5)), (Tile::Ground, Tile::Empty));
        let full = Level::from(vec!["#".repeat(20); HEIGHT]);
        assert_eq!(full.count(Tile::Start), 1);
    }

    #[test]
    fn sharing_brings_the_same_game_across() {
        for style in [Style::Jump, Style::Explore] {
            let g = Made { name: "Jörg's \"cave\" 🎮".into(), by: "Me".into(), best: Some(3.0), id: "x".into(), all_coins: true, limit: 60, hat: 2, ..starter(style) };
            let code = g.code();
            assert!(code.len() < 1900, "fits in one chat message: {}", code.len());
            let back = Made::from_code(&format!("play this!\n{}\n{} \n", &code[..70], &code[70..])).unwrap();
            assert_eq!(back, Made { best: None, id: String::new(), received: true, ..g });
        }
        let code = starter(Style::Jump).code();
        for wrong in ["", "hello", "GDG1-", "GDG1-????", &code[..code.len() / 2], &code[5..]] {
            assert!(Made::from_code(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn odd_games_from_others_are_mended() {
        let pack = |json: &str| {
            let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
            z.start_file("g", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(json.as_bytes()).unwrap();
            format!("{MARK}{}", to_base64(&z.finish().unwrap().into_inner()))
        };
        let long = "P".repeat(5000);
        let json = serde_json::json!({ "name": format!("a\u{7}\n{long}"), "world": 200, "hero": 99, "speed": 9, "jump": 9, "hat": 77, "limit": 60000, "lives": 0, "best": 1.0, "levels": vec![vec!["P".repeat(300); 20]; 25] }).to_string();
        let g = Made::from_code(&pack(&json)).unwrap();
        assert_eq!((g.name.chars().count(), g.levels.len(), g.levels[0].width, g.lives, g.speed), (40, 20, 200, 1, 2));
        assert_eq!((g.levels[0].count(Tile::Start), g.best, g.hat, g.limit), (1, None, 5, 600));
        play(&mut Run::new(&g, 99, g.lives), 0.2, RIGHT);
        let g = Made::from_code(&pack("{}")).unwrap();
        assert_eq!((g.levels.len(), g.name.as_str()), (1, "My game"));
        assert!(Made::from_code(&pack(&format!("{{\"name\":\"{}\"}}", "x".repeat(LIMIT as usize)))).is_err(), "too big");
    }

    #[test]
    fn games_are_kept() {
        let dir = std::env::temp_dir().join(format!("gamedock-made-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(load(&dir).is_empty());
        let (mut a, mut b) = (starter(Style::Jump), starter(Style::Explore));
        a.name = "../../Evil: name?".into();
        save(&dir, &mut a).unwrap();
        save(&dir, &mut b).unwrap();
        let mut c = b.clone();
        c.id.clear();
        save(&dir, &mut c).unwrap();
        assert!(a.id == "game-evilname-1" && b.id != c.id, "{} {} {}", a.id, b.id, c.id);
        a.lives = 7;
        save(&dir, &mut a).unwrap();
        fs::write(folder(&dir).join("broken.json"), "{").unwrap();
        let all = load(&dir);
        assert_eq!((all.len(), all.iter().find(|g| g.id == a.id)), (3, Some(&a)));
        delete(&dir, &a.id).unwrap();
        assert_eq!(load(&dir).len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
}
