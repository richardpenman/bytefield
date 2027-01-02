//! The menu: the original's screens made again by hand in `bevy_ui`, from what its
//! menu files (`menu.rfa`, MemeFile 2.0) say: where each thing is on an 800×600 screen, the
//! buttons' pictures (normal, under the mouse, pressed) and the lexicon's keys of the texts, in the
//! chosen language. What it does is ours: the main bar, single player → the campaign or an instant battle, multiplayer →
//! create game (mod, level, game type, team, bots) and start, which loads the round as the command line does.

use std::path::{Path, PathBuf};

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::ui::widget::NodeImageMode;
use bytefield_formats::lexicon::Lexicon;
use bytefield_vfs::Vfs;

use crate::assets::Cache;
use crate::settings::{LANGUAGES, Settings};

/// The original's menu screen, in its own pixels: everything is placed on it and scaled to the window.
const W: f32 = 800.0;
const H: f32 = 600.0;
/// The game types the bench plays (the others start as conquest: not offered)
const MODES: &[(&str, &str)] = &[("conquest", "CONQUEST"), ("coop", "COOP")];
/// Rows of the levels' list that fit (its area is 260 px high, `CreateGameMenu`)
const LEVEL_ROWS: usize = 17;
/// The rows of the mods' list (`CustomGameMenu`'s list box)
const MOD_ROWS: usize = 6;
const ROW: f32 = 13.0;
const MAX_BOTS: u32 = 64;
/// The controls' rows on the page, and how far apart.
/// The controls' page (`CommonControlsPage1`): 12 rows, 25 apart.
const CONTROL_ROWS: usize = 12;
const CONTROL_PITCH: f32 = 25.0;

/// The texts' colours: beige, a little darker in the lists.
const BUTTON_TEXT: Color = Color::srgb(0.93, 0.89, 0.75);
const LIST_TEXT: Color = Color::srgb(0.82, 0.80, 0.70);
const LIST_PICKED: Color = Color::srgba(0.45, 0.40, 0.25, 0.55);
/// The mods' page's headings (NAME and VERSION, INFO): a bar in a black frame. TODO: the original's `ColorEffect` holds its colour
/// in fields not read yet; this grey is by eye.
const HEADER_FILL: Color = Color::srgb(0.30, 0.29, 0.25);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Main,
    /// single player: the campaign and the instant battles (`campaign.rs`)
    Singleplayer,
    Campaign,
    Skirmish,
    /// after a single player's battle, how it went (`Menu::outcome`)
    Debriefing,
    /// after the campaign's last battle: who won it
    CampaignOver,
    Multiplayer,
    CreateGame,
    /// the mods (`CustomGameMenu`): one is picked and activated, and the menu is that mod's
    CustomGame,
    /// join a server by its address
    Join,
    Options,
    /// the options' graphics (`graphics::VIDEO`), and the experimental ones
    Video,
    Effects,
    /// the keys (`controls.rs`), a map at a time
    Controls,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Go(Page),
    /// the same from the options' second bar (its button is pressed on its page only)
    Tab(Page),
    Exit,
    Mod(i32),
    /// a row of the mods' list (its place in the menu's `mods`), and the list's scroll
    PickMod(usize),
    ModScroll(i32),
    /// the picked mod becomes the menu's (`CUSTOM_GAME_ACTIVATE`)
    Activate,
    Level(usize),
    Scroll(i32),
    Mode(usize),
    Team,
    /// forget the campaign and begin another
    NewCampaign,
    /// the debriefing's: the same battle again, the campaign's next, or back to where it was chosen
    Replay,
    Next,
    Done,
    Bots(i32),
    FriendlyFire(i32),
    Difficulty(i32),
    /// the bots' skills where a game is created, a step harder or easier
    Skill(i32),
    Start,
    Volume(i32),
    Lang(i32),
    /// all the packs on or off
    Hd,
    /// one pack on or off (its place in `content.cfg`)
    Pack(usize),
    /// a graphics setting one step (`graphics::Row`)
    Gfx(crate::graphics::Row, i32),
    /// the folder typed on the options' page, added (Enter)
    AddFolder,
    Join,
    /// leave the round, back to the menu
    Disconnect,
    /// ask first (`CONFIRMATION_QUIT`, `CONFIRMATION_DISCONNECT_GAME`)
    Ask(Ask),
    /// the question's NO
    No,
    /// the controls' map to show
    ControlsMap(crate::controls::Map),
    /// the map's next or previous page
    ControlsPage(i32),
    /// the map's mouse sensitivity, in tenths
    ControlsMouse(u8),
    /// the map's keyboard sensitivity, in tenths
    ControlsKeyboard(u8),
    ControlsInvert,
    /// to the file (the original's SAVE: until then they last for the session)
    ControlsSave,
    /// wait for the key of this row's first or second column
    Define(usize, usize),
    /// this map's keys as they come
    ControlsDefault,
}

/// What the confirmation asks about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ask {
    Exit,
    Disconnect,
    NewCampaign,
}

/// A level of the mod: its directory's name and the game types it has (of `MODES`).
struct LevelInfo {
    name: String,
    modes: Vec<usize>,
    /// it has a single player's setup for each side
    single: bool,
}

#[derive(Resource)]
pub struct Menu {
    game: PathBuf,
    mods: Vec<String>,
    /// what each mod's init.con says of it (the mods' page)
    mod_info: Vec<bytefield_con::session::ModInit>,
    mod_index: usize,
    /// the row picked on the mods' page, and its list's first row
    mod_pick: usize,
    mod_scroll: usize,
    vfs: Vfs,
    /// the mod's and bf1942's
    lexicon: [Lexicon; 2],
    textures: Cache,
    levels: Vec<LevelInfo>,
    level: usize,
    scroll: usize,
    mode: usize,
    team: u32,
    bots: u32,
    /// FRIENDLY FIRE, %
    friendly_fire: u32,
    /// a single player's
    difficulty: crate::campaign::Difficulty,
    bot_skill: crate::campaign::Difficulty,
    /// the single player campaign, as the settings have it
    campaign: crate::campaign::Progress,
    /// the battle the debriefing is of
    pub outcome: Option<crate::campaign::Outcome>,
    page: Page,
    dirty: bool,
    /// the question over the screen: only its YES and NO answer
    asking: Option<Ask>,
    /// frames left before loading (the "loading" text shows first)
    loading: Option<u32>,
    /// in a browser, the level read while the loading screen shows and its bots' ground being made ([`PRELOAD`])
    preload: Option<Box<bytefield_sim::World>>,
    /// the level could not be read for [`Menu::preload`]: `launch` reads it again and says why
    preload_failed: bool,
    /// the time the last frame's piece of [`Menu::preload`] took, s
    preload_work: f32,
    /// when [`Menu::preload`]'s level was read, and the seconds since then last said in the log
    preload_since: Option<(bevy::platform::time::Instant, u32)>,
    /// a check's steps: press start this many frames after opening
    auto_start: Option<u32>,
    frames: u32,
    /// over a round (Esc): the round goes on behind
    pub in_game: bool,
    /// the server's address being typed (`Join`)
    address: String,
    /// why the last join failed
    error: Option<String>,
    /// a step's act, done as a click
    pending: Option<Act>,
    /// the button under the mouse (a new one sounds)
    hovered: Option<Act>,
    /// the controls' page: its map, its first row, the key waited for (row, column), and who lost its key to the last one
    controls_map: crate::controls::Map,
    controls_page: usize,
    /// the page says that SAVE has saved
    controls_saved: bool,
    define: Option<(usize, usize)>,
    conflict: Option<&'static str>,
    /// the press that gave a key is not also a click
    swallow: bool,
    /// a pack's or a mod's folder being typed on the options' page, and what adding the last one said (its line, or why not)
    folder: String,
    folder_said: Option<Result<String, String>>,
}

/// In a browser, the level is read and its bots' ground made (the navigation mesh and the cover points,
/// [`bytefield_sim::World::prepare_bots`]) while the loading screen shows, a piece each frame, its bar filling: made in
/// `launch` at once, they stopped the page, frozen, for as long as they took (Omaha in headless Chrome: 17 s), and a
/// browser can tell the person the page is not answering. On the desktop they come from the cache next to the game's tree
/// or are built on several threads, in `launch`.
const PRELOAD: bool = cfg!(target_arch = "wasm32");

/// The loading bar's fill, as wide as the share of the load done ([`PRELOAD`]).
#[derive(Component)]
struct LoadFill;

/// The level [`Menu::preload`] read, for `launch`.
#[derive(Resource)]
pub struct Preloaded {
    pub mod_name: String,
    pub level: String,
    pub mode: String,
    pub world: Option<Box<bytefield_sim::World>>,
}

/// What the menu chose, for `main` to load.
#[derive(Resource)]
pub struct Chosen {
    pub mod_name: String,
    pub level: String,
    pub mode: String,
    pub team: u32,
    pub bots: usize,
    /// FRIENDLY FIRE, %
    pub friendly_fire: u32,
    /// of a single player's battle
    pub difficulty: Option<crate::campaign::Difficulty>,
    /// any other round's bots' skills
    pub bot_skill: Option<crate::campaign::Difficulty>,
    /// join this server instead (`host[:port]`)
    pub connect: Option<String>,
}

/// The round being played: where it came from (the menu over it is of its mod), and the server
/// run here for it (`--host`), stopped with the round.
#[derive(Resource)]
pub struct Round {
    pub game: PathBuf,
    pub mod_name: String,
    /// whether it runs, and its thread (waited for: the port is free after)
    /// its `World`, leaked for the simulation (`'static`): freed after the teardown (`main::free_world`)
    pub world: usize,
    pub hosting: Option<(std::sync::Arc<std::sync::atomic::AtomicBool>, std::sync::Mutex<Option<std::thread::JoinHandle<()>>>)>,
}

/// A check's steps through the menus (`--steps "60:esc;90:options;120:volume+"`): at each frame of
/// the app, an act as if its button were pressed. `esc` is the key; `type=x` types on the join
/// page; `shot` takes the screenshot (`--screenshot`) and the app ends when it is written.
#[derive(Resource, Default)]
pub struct Steps {
    pub list: Vec<(u32, String)>,
    pub frames: u32,
    esc: bool,
    pub shot: bool,
}

impl Steps {
    pub fn parse(s: &str) -> Result<Steps, String> {
        let mut list = Vec::new();
        for part in s.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (f, act) = part.split_once(':').ok_or(format!("--steps: no ':' in {part:?}"))?;
            list.push((f.trim().parse().map_err(|_| format!("--steps: bad frame {f:?}"))?, act.trim().to_string()));
        }
        Ok(Steps { list, ..default() })
    }
}

fn step_act(name: &str) -> Option<Act> {
    Some(match name {
        "main" => Act::Go(Page::Main),
        "multiplayer" => Act::Go(Page::Multiplayer),
        "singleplayer" => Act::Go(Page::Singleplayer),
        "campaign" => Act::Go(Page::Campaign),
        "skirmish" => Act::Go(Page::Skirmish),
        "new-campaign" => Act::NewCampaign,
        "replay" => Act::Replay,
        "difficulty+" => Act::Difficulty(1),
        "difficulty-" => Act::Difficulty(-1),
        "skill+" => Act::Skill(1),
        "skill-" => Act::Skill(-1),
        "next" => Act::Next,
        "done" => Act::Done,
        "campaign-over" => Act::Go(Page::CampaignOver),
        "create" => Act::Go(Page::CreateGame),
        "custom" => Act::Go(Page::CustomGame),
        "mod+" => Act::PickMod(usize::MAX),
        "activate" => Act::Activate,
        "join-page" => Act::Go(Page::Join),
        "options" => Act::Go(Page::Options),
        "start" => Act::Start,
        "join" => Act::Join,
        "disconnect" => Act::Disconnect,
        "exit" => Act::Exit,
        "ask-exit" => Act::Ask(Ask::Exit),
        "ask-disconnect" => Act::Ask(Ask::Disconnect),
        "no" => Act::No,
        "team" => Act::Team,
        "hd" => Act::Hd,
        n if n.starts_with("pack") && n[4..].parse::<usize>().is_ok() => Act::Pack(n[4..].parse().unwrap()),
        "graphics" => Act::Gfx(crate::graphics::Row::Profile, 1),
        "video" => Act::Go(Page::Video),
        "effects" => Act::Go(Page::Effects),
        "controls" => Act::Go(Page::Controls),
        "controls-common" => Act::ControlsMap(crate::controls::Map::Common),
        "controls-land" => Act::ControlsMap(crate::controls::Map::Land),
        "controls-air" => Act::ControlsMap(crate::controls::Map::Air),
        "controls-infantry" => Act::ControlsMap(crate::controls::Map::Infantry),
        "controls-right" => Act::ControlsPage(1),
        "controls-left" => Act::ControlsPage(-1),
        "controls-save" => Act::ControlsSave,
        "controls-default" => Act::ControlsDefault,
        "define" => Act::Define(1, 0),
        "volume+" => Act::Volume(1),
        "volume-" => Act::Volume(-1),
        "lang+" => Act::Lang(1),
        "lang-" => Act::Lang(-1),
        "level+" => Act::Level(usize::MAX),
        // a graphics row by its key: `bloom+`, `aa-`…
        _ => {
            let (key, d) = name.strip_suffix('+').map(|k| (k, 1)).or_else(|| name.strip_suffix('-').map(|k| (k, -1)))?;
            Act::Gfx(crate::graphics::Row::all().find(|r| r.key() == key)?, d)
        }
    })
}

/// Runs the steps due at this frame.
fn run_steps(mut steps: ResMut<Steps>, menu: Option<ResMut<Menu>>) {
    steps.frames += 1;
    let f = steps.frames;
    let due: Vec<String> = steps.list.iter().filter(|(at, _)| *at == f).map(|(_, a)| a.clone()).collect();
    let mut menu = menu;
    for a in due {
        match a.as_str() {
            "esc" => steps.esc = true,
            "shot" => steps.shot = true,
            // (to try the crash's ticket, `tickets.rs`)
            "panic" => panic!("--steps panic"),
            t if t.starts_with("type=") => {
                if let Some(m) = menu.as_mut() {
                    m.address = t[5..].to_string();
                    m.dirty = true;
                }
            }
            // (typed on the options' page and Enter: `folder=~/packs/hd`)
            t if t.starts_with("folder=") => {
                if let Some(m) = menu.as_mut() {
                    m.folder = t[7..].to_string();
                    m.pending = Some(Act::AddFolder);
                }
            }
            other => match (step_act(other), menu.as_mut()) {
                (Some(act), Some(m)) => m.pending = Some(act),
                _ => warn!("--steps: {other:?} at frame {f}: no such act, or no menu"),
            },
        }
    }
}

/// The loading screen's «press escape to cancel» (measured on the original's).
const CANCEL_TEXT: Color = Color::srgb(0.84, 0.725, 0.643);

/// Asks `main` to take the round down (back to the menu).
#[derive(Resource)]
pub struct Teardown;

#[derive(Component)]
pub struct Root;
/// What a round's teardown leaves (the menu's own)
#[derive(Component)]
pub struct Keep;
/// A round has just loaded from the menu. The level loads within one frame, deaf to the keys: an Esc pressed meanwhile arrives in the
/// first frames after it, and is the loading screen's «press escape to cancel», not the menu over the round.
#[derive(Resource)]
pub struct JustLoaded {
    frames: u32,
    page: Page,
}

impl JustLoaded {
    /// `page`: the menu it was started from, where cancelling goes back to (in the original: CREATE GAME).
    pub fn new(page: Page) -> Self {
        Self { frames: 3, page }
    }
}

/// The menu's own camera (there is no level's yet)
#[derive(Component)]
struct MenuCamera;
/// The picture of a button whose area is its parent's
#[derive(Component)]
struct Picture {
    act: Act,
    pictures: Option<[Handle<Image>; 3]>,
}
#[derive(Component)]
struct Button {
    act: Act,
    pictures: Option<[Handle<Image>; 3]>,
}

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Steps>()
            .add_systems(First, run_steps)
            // (each on its own: Esc takes the Menu away in the sync points of this chain, which panicked its next system)
            // (under the start's movies the menu takes no input, and `play` comes after it: the press that ends them is
            // not also a click on the menu)
            .add_systems(Update, {
                let no_movie = || not(resource_exists::<crate::movie::Movies>);
                (dropped, define_key.run_if(no_movie()), build, buttons.run_if(no_movie()), wheel.run_if(no_movie()), typing.run_if(no_movie()), scale, load).chain().distributive_run_if(resource_exists::<Menu>).before(crate::movie::play)
            })
            .add_systems(Update, escape.before(crate::play::chat_box).before(define_key).run_if(resource_exists::<crate::play::Game>));
    }
}

/// The text of `key` in the chosen language: the mod's, else bf1942's (a mod's lexicon may lack
/// some), else the key itself.
fn text(lex: &[Lexicon; 2], key: &str) -> String {
    lex.iter().find_map(|l| l.get(key, &crate::settings::language())).unwrap_or(key).to_string()
}

/// The mods of the install and of the folders kept apart,
/// leaving out those that need one that is not there.
fn mods(game: &std::path::Path) -> (Vec<String>, Vec<bytefield_con::session::ModInit>) {
    let all = bytefield_content::detect::mods(game, &bytefield_con::session::mods_dirs());
    for m in all.iter().filter(|m| !m.playable()) {
        warn!("mod {} left out: needs {}", m.folder, m.missing.join(", "));
    }
    all.into_iter().filter(|m| m.playable()).map(|m| (m.folder, m.init)).unzip()
}

/// The levels of a mod's files: each `bf1942/levels/<name>/init.con`, with its game types.
fn levels(vfs: &Vfs) -> Vec<LevelInfo> {
    let mut out: Vec<LevelInfo> = Vec::new();
    for path in vfs.list() {
        let p: Vec<&str> = path.split('/').collect();
        if p.len() == 4 && p[0].eq_ignore_ascii_case("bf1942") && p[1].eq_ignore_ascii_case("levels") && p[3].eq_ignore_ascii_case("init.con") {
            let modes = MODES.iter().enumerate().filter(|(_, (m, _))| vfs.exists(&format!("bf1942/levels/{}/GameTypes/{m}.con", p[2]))).map(|(i, _)| i).collect();
            let single = [1, 2].iter().all(|&t| vfs.exists(&format!("bf1942/levels/{}/{}.con", p[2], crate::campaign::mode(t))));
            out.push(LevelInfo { name: p[2].to_string(), modes, single });
        }
    }
    out.retain(|l| !l.modes.is_empty() || l.single);
    out
}

impl Menu {
    /// The menu of the install at `game`, for the mod `mod_name` (its menu, texts and levels).
    /// With no `mod_name` (empty): the last one played, else bf1942. The level, team and bots are
    /// the last ones chosen too (`settings`).
    pub fn new(game: PathBuf, mod_name: &str, page: Page, auto_start: Option<u32>, settings: &Settings) -> Result<Menu, String> {
        let (mods, mod_info) = mods(&game);
        let find = |n: &str| mods.iter().position(|m| m.eq_ignore_ascii_case(n));
        let mod_index = if mod_name.is_empty() { find(&settings.last_mod).or_else(|| find("bf1942")) } else { find(mod_name) }.ok_or(format!("no mod {mod_name}"))?;
        let mut m = Menu {
            game,
            mods,
            mod_info,
            mod_index,
            mod_pick: mod_index,
            mod_scroll: mod_index.saturating_sub(MOD_ROWS - 1),
            vfs: Vfs::new(),
            lexicon: Default::default(),
            textures: Cache::default(),
            levels: Vec::new(),
            level: 0,
            scroll: 0,
            mode: 0,
            team: settings.team,
            bots: settings.bots,
            friendly_fire: settings.friendly_fire,
            difficulty: settings.difficulty,
            bot_skill: settings.bot_skill,
            campaign: settings.campaign.clone(),
            outcome: None,
            page,
            dirty: true,
            asking: None,
            loading: None,
            preload: None,
            preload_failed: false,
            preload_work: 0.0,
            preload_since: None,
            auto_start,
            frames: 0,
            in_game: false,
            address: settings.last_server.clone(),
            error: None,
            pending: None,
            hovered: None,
            controls_map: crate::controls::Map::Common,
            controls_page: 0,
            controls_saved: false,
            define: None,
            conflict: None,
            swallow: false,
            folder: String::new(),
            folder_said: None,
        };
        let base = bytefield_con::session::resolve_ci(&m.game, "Mods/bf1942/lexiconAll.dat").and_then(|p| bytefield_vfs::fs::read(p).ok());
        m.lexicon[1] = base.and_then(|b| Lexicon::parse(&b)).unwrap_or_default();
        m.mount()?;
        if let Some(l) = m.levels.iter().position(|l| l.name.eq_ignore_ascii_case(&settings.last_level)) {
            m.level = l;
            m.scroll = l.saturating_sub(LEVEL_ROWS / 2);
            m.mode = m.modes().iter().position(|&i| MODES[i].0 == settings.last_mode).unwrap_or(0);
        }
        m.opened();
        Ok(m)
    }

    /// The mod's files, mounted.
    /// A round chosen, its picture on the screen.
    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn vfs(&self) -> &Vfs {
        &self.vfs
    }

    fn mount(&mut self) -> Result<(), String> {
        let (_, vfs) = bytefield_con::session::mount(&self.game, &self.mods[self.mod_index])?;
        self.lexicon[0] = vfs.read("lexiconAll.dat").ok().and_then(|b| Lexicon::parse(&b)).unwrap_or_default();
        self.levels = levels(&vfs);
        self.vfs = vfs;
        self.textures = Cache::default();
        self.level = self.levels.iter().position(|l| l.name.eq_ignore_ascii_case("El_Alamein")).unwrap_or(0);
        self.scroll = self.level.saturating_sub(LEVEL_ROWS / 2);
        self.mode = 0;
        Ok(())
    }

    pub fn game(&self) -> &Path {
        &self.game
    }

    /// The debriefing is shown: it has its own music.
    pub fn debriefing(&self) -> bool {
        matches!(self.page, Page::Debriefing | Page::CampaignOver)
    }

    pub fn mod_name(&self) -> &str {
        &self.mods[self.mod_index]
    }

    /// Build the screen again (its background began to play).
    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    /// A picture of the menu as its files name it (`Menu/knapp_N.tga`: `menu/Texture/…`, a `.dds` or `.tga`).
    fn picture(&mut self, name: &str, images: &mut Assets<Image>) -> Option<Handle<Image>> {
        let stem = name.rsplit_once('.').map_or(name, |s| s.0);
        let path = if stem.starts_with("../") { stem.trim_start_matches("../").to_string() } else { format!("menu/Texture/{stem}") };
        self.textures.texture(&self.vfs, &path, images)
    }

    /// Whether `act` opened the page shown (its button stays pressed)
    fn page_of(&self, act: Act) -> bool {
        match act {
            Act::Go(Page::Singleplayer) => matches!(self.page, Page::Singleplayer | Page::Campaign | Page::Skirmish),
            Act::Go(Page::Multiplayer) => matches!(self.page, Page::Multiplayer | Page::CreateGame | Page::Join),
            Act::Go(Page::Options) => matches!(self.page, Page::Options | Page::Video | Page::Effects | Page::Controls),
            Act::ControlsMap(map) => self.controls_map == map,
            Act::Go(p) | Act::Tab(p) => self.page == p,
            _ => false,
        }
    }

    /// Opened after a join that failed: says why.
    pub fn failed(&mut self, why: String) {
        self.error = Some(why);
        self.page = Page::Join;
    }

    fn modes(&self) -> &[usize] {
        self.levels.get(self.level).map_or(&[], |l| &l.modes)
    }

    /// The page is a single player's battle about to be chosen.
    fn single(&self) -> bool {
        matches!(self.page, Page::Campaign | Page::Skirmish)
    }

    /// The levels the page lists, by their places in `levels`: all, those for a single player, or the campaign's as far as it has come.
    fn listed(&self) -> Vec<usize> {
        match self.page {
            Page::Campaign => crate::campaign::BATTLES.iter().take(self.campaign.open()).filter_map(|b| self.levels.iter().position(|l| l.single && l.name.eq_ignore_ascii_case(b))).collect(),
            Page::Skirmish => (0..self.levels.len()).filter(|&i| self.levels[i].single).collect(),
            _ => (0..self.levels.len()).filter(|&i| !self.levels[i].modes.is_empty()).collect(),
        }
    }

    /// A page with a list of levels has opened (or its list is another): one of its own is picked, the campaign's next battle on that page.
    fn opened(&mut self) {
        if !matches!(self.page, Page::CreateGame | Page::Campaign | Page::Skirmish) {
            return;
        }
        let listed = self.listed();
        if self.page == Page::Campaign || !listed.contains(&self.level) {
            let to = if self.page == Page::Campaign { listed.last() } else { listed.first() };
            self.level = to.copied().unwrap_or(0);
            self.mode = 0;
        }
        let at = listed.iter().position(|&i| i == self.level).unwrap_or(0);
        self.scroll = scroll_to(self.scroll.min(listed.len().saturating_sub(LEVEL_ROWS)), at, LEVEL_ROWS);
    }

    /// The side to play on: a campaign begun keeps its own.
    fn side(&self) -> u32 {
        if self.page == Page::Campaign && self.campaign.begun() { self.campaign.team } else { self.team }
    }

    /// The game mode of what is chosen.
    fn chosen_mode(&self) -> &'static str {
        if self.single() { crate::campaign::mode(self.side()) } else { self.modes().get(self.mode).map_or("conquest", |&i| MODES[i].0) }
    }
}

/// Frames the loading screen shows before the level loads (and stops everything: `launch`). `BYTEFIELD_LOAD_FRAMES`, to capture it.
fn load_frames() -> u32 {
    // (in a browser 2 were not enough: the menu had gone and the loading screen was not drawn yet, so the page stayed an
    // empty grey for the minutes a level takes there; found by a screenshot at the second frame, in a headless Chrome)
    let default = if cfg!(target_arch = "wasm32") { 20 } else { 2 };
    std::env::var("BYTEFIELD_LOAD_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(default)
}

/// Where a level's `setLoadPicture` is in the archives, without its extension. Its name goes from `menu/Texture` (`Load/Desert.tga`; Liberation_of_Caen's XPack levels: `../../bf1942/levels/…`), or is in the level's own `Menu/Texture` (GC's `Load/hoth.tga`).
pub fn load_picture_path(vfs: &Vfs, level: &str, name: &str) -> Option<String> {
    let stem = name.rsplit_once('.').map_or(name, |s| s.0);
    [format!("menu/Texture/{stem}"), format!("bf1942/levels/{level}/menu/texture/{stem}")]
        .into_iter()
        .map(|p| bytefield_vfs::normalize(&p))
        .find(|p| ["dds", "tga"].iter().any(|e| vfs.exists(&format!("{p}.{e}"))))
}

/// The node of a rectangle of the original's screen, relative to its parent.
fn rect(x: f32, y: f32, w: f32, h: f32) -> Node {
    Node { position_type: PositionType::Absolute, left: Val::Px(x), top: Val::Px(y), width: Val::Px(w), height: Val::Px(h), ..default() }
}

fn font(px: f32) -> TextFont {
    TextFont { font_size: FontSize::Px(px), ..default() }
}

/// The menu without its mod's `Movies/background.bik`: the original's plain grey.
const MENU_NO_BACKGROUND: Color = Color::srgb_u8(76, 72, 74);

fn picture(h: Option<Handle<Image>>) -> impl Bundle {
    h.map(|image| ImageNode { image, image_mode: NodeImageMode::Stretch, ..default() }).unwrap_or_default()
}

/// Rebuilds the screen when what it shows changed.
fn build(mut commands: Commands, mut menu: ResMut<Menu>, settings: Res<Settings>, roots: Query<Entity, With<Root>>, cameras: Query<(), With<MenuCamera>>, mut images: ResMut<Assets<Image>>, backdrop: Res<crate::movie::Backdrop>, mut fonts: ResMut<crate::bmfont::BmFonts>) {
    if cameras.is_empty() {
        // (over the round's, when there is one)
        commands.spawn((Camera2d, Camera { order: 10, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() }, crate::graphics::srgb_compositing(), MenuCamera, Keep));
    }
    if !menu.dirty {
        return;
    }
    menu.dirty = false;
    for e in &roots {
        commands.entity(e).despawn();
    }
    let m = &mut *menu;
    let [multiplay, options, exit, disconnect, create, join, start, general, video, effects, custom, activate] =
        ["MENU_MULTIPLAY", "MENU_OPTIONS", "MENU_EXIT", "MENU_DISCONNECT", "MENU_CREATE_GAME", "MENU_JOIN", "MENU_START", "GFX_GENERAL", "MENU_VIDEO", "GFX_EXPERIMENTAL", "MENU_CUSTOM_GAME", "CUSTOM_GAME_ACTIVATE"]
            .map(|k| crate::lang::ours(k).map(String::from).unwrap_or_else(|| text(&m.lexicon, k)).trim().trim_end_matches(':').to_string());
    // (`Movies/background.bik` playing, else its still)
    let bg = backdrop.image().or_else(|| (!backdrop.absent()).then(|| m.picture("Menu/Background.tga", &mut images)).flatten());
    let knapp = [m.picture("Menu/knapp_N.tga", &mut images), m.picture("Menu/knapp_MO.tga", &mut images), m.picture("Menu/knapp_MC.tga", &mut images)];
    let knapp2 = [m.picture("Menu/knapp2_N.tga", &mut images), knapp[1].clone(), knapp[2].clone()];
    let knapp3 = [m.picture("Menu/knapp3_N.tga", &mut images), m.picture("Menu/knapp3_MO.tga", &mut images), m.picture("Menu/knapp3_N.tga", &mut images)];
    let pics = |p: &[Option<Handle<Image>>; 3]| p.iter().cloned().collect::<Option<Vec<_>>>().map(|v| [v[0].clone(), v[1].clone(), v[2].clone()]);
    let loading = m.loading.is_some();
    // (`LoadMenu`: the level's `setLoadPicture` at full size; `Load/Pacific.tga` is the node's default. Joining, the level is not known yet)
    let load = loading.then(|| {
        let name = (m.page != Page::Join).then(|| m.levels.get(m.level)).flatten().map(|l| l.name.clone());
        // TODO: GC_Alaris_Prime names a Bink here (`../../mods/GCMOD/Movies/AlarisLS.bik`), GC_Anchorhead a file its archive does not have: both get the default.
        let path = name.as_ref().and_then(|l| load_picture_path(&m.vfs, l, &crate::briefing::level_menu_arg(&m.vfs, l, "game.setLoadPicture")?));
        let bar = [m.picture("Briefing/menu_loading", &mut images), m.picture("loading_full_256x16", &mut images)];
        let picture = match path {
            Some(p) => m.textures.texture(&m.vfs, &p, &mut images),
            None => m.picture("Load/Pacific", &mut images),
        };
        (picture, bar, name.map_or(String::new(), |l| text(&m.lexicon, &l).trim().to_string()))
    });
    let say = |lex: &[Lexicon; 2], k: &str| text(lex, k).trim().to_string();
    let loading_title = text(&m.lexicon, "BRIEFING_LOADING").trim().to_string();
    let cancel_title = text(&m.lexicon, "LOADING_PRESS_ESCAPE_TO_CANCEL").trim().to_string();

    // the whole window, black, over the game's HUD; the screen in it, centred (`scale` sizes it)
    let mut root = commands.spawn((Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, BackgroundColor(Color::BLACK), GlobalZIndex(100), Root, Keep));
    root.with_children(|r| {
        r.spawn((Node { width: Val::Px(W), height: Val::Px(H), overflow: Overflow::clip(), ..default() }, BackgroundColor(if backdrop.absent() { MENU_NO_BACKGROUND } else { Color::NONE }), picture(bg))).with_children(|s| {
            // the main bar (`MainMenuNavigation`): buttons of 97×18 text on 128-wide pictures
            // (the pictures are 128×128, the bar at their top: shown through a 128×32 window)
            let button = |s: &mut ChildSpawnerCommands, x: f32, y: f32, label: String, act: Act, pic: &[Option<Handle<Image>>; 3], on: bool| {
                s.spawn((Node { overflow: Overflow::clip(), ..rect(x, y, 128.0, 32.0) }, Button { act, pictures: None })).with_children(|b| {
                    b.spawn((rect(0.0, 0.0, 128.0, 128.0), picture(pic[if on { 2 } else { 0 }].clone()), Picture { act, pictures: pics(pic) }));
                    // (a long one smaller, on one line: Spanish's «JUEGO MODIFICADO»)
                    let px = if label.chars().count() > 13 { 9.0 } else { 11.0 };
                    b.spawn(Node { justify_content: JustifyContent::Center, ..rect(8.0, 9.0, 97.0, 18.0) }).with_child((Text::new(label), font(px), TextColor(BUTTON_TEXT), TextLayout { linebreak: LineBreak::NoWrap, ..default() }));
                });
            };
            let page = m.page;
            let multi = matches!(page, Page::Multiplayer | Page::CreateGame | Page::Join);
            let single = matches!(page, Page::Singleplayer | Page::Campaign | Page::Skirmish);
            let opts = matches!(page, Page::Options | Page::Video | Page::Effects | Page::Controls);
            // (the debriefing is a screen of its own, without the bar: `LoadMenu`)
            let bar = !m.debriefing();
            if bar {
                button(s, 4.0, 4.0, say(&m.lexicon, "MENU_SINGLEPLAY"), Act::Go(Page::Singleplayer), &knapp, single);
                button(s, 112.0, 4.0, multiplay, Act::Go(Page::Multiplayer), &knapp, multi);
                button(s, 220.0, 4.0, options, Act::Go(Page::Options), &knapp, opts);
                button(s, 436.0, 4.0, exit, Act::Ask(Ask::Exit), &knapp, false);
            }
            if page == Page::CampaignOver {
                campaign_over(s, m, &mut images);
                let (bx, by) = DEBRIEFING_BAR;
                button(s, bx + 200.0, by + 7.0, say(&m.lexicon, "DEBRIEFING_DONE"), Act::Go(Page::Campaign), &knapp3, false);
            } else if !bar {
                debriefing(s, m, &mut images, &mut fonts);
                let (bx, by) = DEBRIEFING_BAR;
                let mut acts = vec![(10.0, "DEBRIEFING_DONE", Act::Done), (200.0, "DEBRIEFING_REPLAY", Act::Replay)];
                // (an instant battle has no next one; after the campaign's last comes who won it)
                if m.outcome.as_ref().is_some_and(|o| o.battle.is_some()) {
                    acts.push((390.0, "DEBRIEFING_CONTINUE", if m.campaign.over() { Act::Go(Page::CampaignOver) } else { Act::Next }));
                }
                for (x, key, act) in acts {
                    button(s, bx + x, by + 7.0, say(&m.lexicon, key), act, &knapp3, false);
                }
            } else if m.in_game {
                // (`ExitMenu`: MENU_DISCONNECT)
                button(s, 328.0, 4.0, disconnect, Act::Ask(Ask::Disconnect), &knapp, false);
            } else {
                // after OPTIONS, as in the original's bar (`MainNavigationCustomGame`); not over a round, whose mod is the server's
                button(s, 328.0, 4.0, custom, Act::Go(Page::CustomGame), &knapp, page == Page::CustomGame);
            }
            if multi {
                // the second bar (`MultiplayerNavigation`, 108 apart)
                button(s, 112.0, 30.0, create, Act::Go(Page::CreateGame), &knapp2, page == Page::CreateGame);
                button(s, 220.0, 30.0, join.clone(), Act::Go(Page::Join), &knapp2, page == Page::Join);
            }
            if single {
                // the second bar (`SingleplayerNavigation`); CAMPAIGN only with the campaign's levels (a mod may have none)
                if m.levels.iter().any(|l| l.single && crate::campaign::battle(&l.name).is_some()) {
                    button(s, 4.0, 30.0, say(&m.lexicon, "MENU_CAMPAIGN"), Act::Go(Page::Campaign), &knapp2, page == Page::Campaign);
                }
                button(s, 112.0, 30.0, say(&m.lexicon, "MENU_SKIRMISH"), Act::Go(Page::Skirmish), &knapp2, page == Page::Skirmish);
            }
            if page == Page::CreateGame || m.single() {
                create_game(s, m, &mut images);
                // `CreateGameNavigation` (500, 535), `CampaignNavigation`, whose button is CONTINUE with a campaign begun
                let begun = page == Page::Campaign && m.campaign.begun();
                if begun {
                    button(s, 552.0, 545.0, say(&m.lexicon, "SINGLEPLAYER_NEW_CAMPAIGN"), Act::Ask(Ask::NewCampaign), &knapp3, false);
                }
                let go = if begun { say(&m.lexicon, "DEBRIEFING_CONTINUE") } else { start };
                button(s, 660.0, 545.0, go, Act::Start, &knapp3, false);
            }
            if page == Page::CustomGame {
                custom_game(s, m, &mut images);
                // `CustomGameNavigation` (500, 535): ACTIVATE at 62, VISIT WEB PAGE at 170 (where CREATE GAME has START). The
                // web page is left out: it would open a browser on whatever a mod's init.con says.
                button(s, 552.0, 545.0, activate, Act::Activate, &knapp3, false);
            }
            if page == Page::Join {
                join_page(s, m, &mut images);
                button(s, 660.0, 545.0, join, Act::Join, &knapp3, false);
            }
            if opts {
                // ours, like the multiplayer's second bar: the general options, then the graphics
                button(s, 112.0, 30.0, general, Act::Tab(Page::Options), &knapp2, page == Page::Options);
                button(s, 220.0, 30.0, video, Act::Go(Page::Video), &knapp2, page == Page::Video);
                button(s, 328.0, 30.0, effects, Act::Go(Page::Effects), &knapp2, page == Page::Effects);
                button(s, 436.0, 30.0, text(&m.lexicon, "MENU_CONTROLS").trim().to_string(), Act::Go(Page::Controls), &knapp2, page == Page::Controls);
            }
            if page == Page::Controls {
                // (`ControlsNavigation`: under the page's own button, as the original's third bar)
                button(s, 328.0, 56.0, text(&m.lexicon, "MENU_DEFAULT").trim().to_string(), Act::ControlsDefault, &knapp3, false);
                button(s, 436.0, 56.0, text(&m.lexicon, "MENU_SAVE").trim().to_string(), Act::ControlsSave, &knapp3, false);
            }
            match page {
                Page::Options => options_page(s, m, &settings, &mut images),
                Page::Video => graphics_page(s, m, &settings, &mut images, crate::graphics::VIDEO),
                Page::Effects => graphics_page(s, m, &settings, &mut images, crate::graphics::EFFECTS),
                Page::Controls => controls_page(s, m, &mut images),
                _ => {}
            }
            if let Some(ask) = m.asking {
                // the original's: the screen dimmed, a box in the middle
                let (question, yes) = match ask {
                    Ask::Exit => ("CONFIRMATION_QUIT", Act::Exit),
                    Ask::Disconnect => ("CONFIRMATION_DISCONNECT_GAME", Act::Disconnect),
                    Ask::NewCampaign => ("SINGLEPLAYER_NEW_CAMPAIGN", Act::NewCampaign),
                };
                let say = |k: &str| text(&m.lexicon, k).trim().to_string();
                s.spawn((rect(0.0, 0.0, W, H), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45))));
                s.spawn((rect(280.0, 200.0, 278.0, 112.0), BackgroundColor(Color::srgb(0.45, 0.44, 0.41)))).with_children(|b| {
                    b.spawn((rect(9.0, 8.0, 260.0, 18.0), Text::new(say("CONFIRMATION_HEADING")), font(11.0), TextColor(BUTTON_TEXT)));
                    b.spawn((Node { justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..rect(5.0, 27.0, 268.0, 80.0) }, BackgroundColor(Color::srgb(0.16, 0.16, 0.16)))).with_children(|d| {
                        d.spawn((Node { margin: UiRect::bottom(Val::Px(30.0)), ..default() }, Text::new(say(question)), font(11.0), TextColor(BUTTON_TEXT), TextLayout { justify: Justify::Center, ..default() }));
                    });
                });
                button(s, 285.0, 271.0, say("CONFIRMATION_YES"), yes, &knapp, false);
                button(s, 423.0, 271.0, say("CONFIRMATION_NO"), Act::No, &knapp, false);
            }
            if let Some((pic, [panel, fill], level)) = load {
                // (the bar stands full: the level loads in one frame, `launch`, 0,5 s from the disk cache, with nothing drawn until it ends. The user, 4-nov: it stays so)
                s.spawn((rect(0.0, 0.0, W, H), BackgroundColor(Color::BLACK), picture(pic)));
                s.spawn((rect(260.0, 465.0, 512.0, 64.0), picture(panel))).with_children(|p| {
                    let mut title = crate::bmfont::BmText::new("Trebuchet MS8", Color::BLACK, 1.0, 268.0, Justify::Left, false);
                    title.text = format!("{loading_title} {level}").trim().to_string();
                    p.spawn((rect(10.0, 6.0, 268.0, 16.0), title));
                    p.spawn((rect(17.0, 33.0, 260.0, 18.0), BackgroundColor(Color::srgb(0.5468, 0.5468, 0.5468))));
                    p.spawn((rect(18.0, 34.0, 257.0, 16.0), BackgroundColor(Color::BLACK)));
                    // (empty to begin with where it fills as the level loads)
                    p.spawn((rect(19.0, 35.0, if PRELOAD { 0.0 } else { 256.0 }, 14.0), picture(fill), LoadFill));
                });
                let mut cancel = crate::bmfont::BmText::new("standard6", CANCEL_TEXT, 1.0, 400.0, Justify::Center, false);
                cancel.text = cancel_title;
                s.spawn((rect(200.0, 533.5, 400.0, 12.0), cancel));
            }
        });
    });
}

/// A panel like create game's settings: a title and rows of `label  < value >`.
fn panel(s: &mut ChildSpawnerCommands, m: &mut Menu, images: &mut Assets<Image>, title: String, rows: Vec<(String, String, Act, Act)>, note: Option<String>) {
    let xl = m.picture("Menu/menu_creategameXL_512x512.tga", images);
    let left = [m.picture("Menu/buttons/menu_rubr_pilV_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilV_MO_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilV_MO_16x32.tga", images)];
    let right = [m.picture("Menu/buttons/menu_rubr_pilH_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilH_MO_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilH_MO_16x32.tga", images)];
    let pics = |p: &[Option<Handle<Image>>; 3]| p.iter().cloned().collect::<Option<Vec<_>>>().map(|v| [v[0].clone(), v[1].clone(), v[2].clone()]);
    let n_rows = rows.len();
    // (more than ten rows closer together, inside the frame's dark part)
    let pitch = (270.0 / n_rows.saturating_sub(1).max(1) as f32).min(30.0);
    s.spawn(Node { overflow: Overflow::clip(), ..rect(10.0, 100.0, 780.0, 440.0) }).with_children(|f| {
        f.spawn((rect(15.0, 25.0, 512.0, 512.0), picture(xl))).with_children(|p| {
            p.spawn(rect(17.0, 8.0, 300.0, 20.0)).with_child((Text::new(title), font(12.0), TextColor(BUTTON_TEXT)));
            for (k, (label, value, less, more)) in rows.into_iter().enumerate() {
                let y = 45.0 + pitch * k as f32;
                p.spawn(rect(17.0, y + 4.0, 170.0, 20.0)).with_child((Text::new(label), font(11.0), TextColor(LIST_TEXT)));
                if less != more || matches!(less, Act::Team | Act::Hd | Act::Pack(_)) {
                    p.spawn((rect(190.0, y - 4.0, 16.0, 32.0), picture(left[0].clone()), Button { act: less, pictures: pics(&left) }));
                    p.spawn((rect(320.0, y - 4.0, 16.0, 32.0), picture(right[0].clone()), Button { act: more, pictures: pics(&right) }));
                }
                p.spawn(Node { justify_content: JustifyContent::Center, ..rect(208.0, y + 4.0, 110.0, 20.0) }).with_child((Text::new(value), font(11.0), TextColor(LIST_TEXT)));
            }
            if let Some(n) = note {
                p.spawn(rect(17.0, (45.0 + pitch * n_rows as f32).max(200.0), 330.0, 60.0)).with_child((Text::new(n), font(11.0), TextColor(Color::srgb(0.95, 0.55, 0.4))));
            }
        });
    });
}

/// A folder dropped on the menu's window: a pack, a mod or a folder of mods, added as
/// `bytefield-content add` does and saved; the mods' list and the options' pack rows follow at once.
fn dropped(mut drops: MessageReader<bevy::window::FileDragAndDrop>, mut menu: ResMut<Menu>, mut settings: ResMut<Settings>) {
    for d in drops.read() {
        let bevy::window::FileDragAndDrop::DroppedFile { path_buf, .. } = d else { continue };
        add_folder(&mut menu, &mut settings, path_buf);
    }
}

/// A folder added, dropped or typed: saved, and the mods' list and the pack rows follow.
fn add_folder(m: &mut Menu, settings: &mut Settings, dir: &std::path::Path) {
    let said = settings.content.add_dir(dir);
    m.dirty = true;
    match &said {
        Ok(line) => info!("added {line}"),
        Err(e) => warn!("{e}"),
    }
    let ok = said.is_ok();
    m.folder_said = Some(said);
    if !ok {
        return;
    }
    m.folder.clear();
    settings.save();
    settings.apply_content(None, None);
    let current = m.mods[m.mod_index].clone();
    (m.mods, m.mod_info) = mods(&m.game);
    m.mod_index = m.mods.iter().position(|x| *x == current).unwrap_or(0);
    m.mod_pick = m.mod_index;
    if let Err(e) = m.mount() {
        warn!("{e}");
    }
}

/// A typed folder as a path: `~` is the home folder.
fn typed_path(typed: &str) -> PathBuf {
    let t = typed.trim();
    match (t.strip_prefix('~'), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => PathBuf::from(home).join(rest.trim_start_matches('/')),
        _ => PathBuf::from(t),
    }
}

/// The end of a long typed text, as much as the value's box holds.
fn tail(s: &str, chars: usize) -> String {
    let n = s.chars().count();
    if n <= chars { s.to_string() } else { format!("…{}", s.chars().skip(n + 1 - chars).collect::<String>()) }
}

/// Packs that get a row each on the options' page; more, one row for all.
const MAX_PACK_ROWS: usize = 5;

/// The options we have (the original's are spread over `GeneralOptionsMenu`, `ControlsMenu` and
/// `SoundMenu`): the master volume, the texts' language, and the view's (`graphics::GENERAL`). The mouse's are on the controls' page, a map each.
fn options_page(s: &mut ChildSpawnerCommands, m: &mut Menu, settings: &Settings, images: &mut Assets<Image>) {
    let t = |k: &str| text(&m.lexicon, k);
    let rows = vec![
        (t("SOUND_OPTIONS_MASTER_VOLUME"), format!("{}%", (settings.volume * 100.0).round()), Act::Volume(-1), Act::Volume(1)),
        (crate::lang::ours("LANGUAGE").unwrap_or("LANGUAGE").to_string(), native(&crate::settings::language()).to_string(), Act::Lang(-1), Act::Lang(1)),
    ];
    let mut rows = rows;
    // (ours, from the next round on: the graphics packs if any, one row each while they fit)
    // (a folder dropped on the window, or typed here and Enter, is added as `bytefield-content add` does: [`add_folder`])
    // (not in a browser: the page has the one folder the player chose)
    if cfg!(not(target_arch = "wasm32")) {
        rows.push((crate::lang::ours("ADD_FOLDER").unwrap_or("ADD FOLDER").to_string(), format!("{}_", tail(&m.folder, 16)), Act::AddFolder, Act::AddFolder));
    }
    let packs = &settings.content.packs;
    let yes_no = |on: bool| if on { t("CONFIRMATION_YES") } else { t("CONFIRMATION_NO") };
    if std::env::var_os("BYTEFIELD_HD").is_some() || packs.len() > MAX_PACK_ROWS {
        rows.push((crate::lang::ours("HD_PACKS").unwrap_or("HD PACKS").to_string(), yes_no(settings.packs_on()), Act::Hd, Act::Hd));
    } else {
        for (i, p) in packs.iter().enumerate() {
            rows.push((p.name.to_uppercase(), yes_no(p.on), Act::Pack(i), Act::Pack(i)));
        }
    }
    // (the view's distance, the field of view and the vsync: `graphics::GENERAL`)
    let tg = |k: &str| crate::lang::ours(k).map(String::from).unwrap_or_else(|| text(&m.lexicon, k)).trim().trim_end_matches(':').trim().to_string();
    for &r in crate::graphics::GENERAL.iter().filter(|r| r.shown()) {
        rows.push((tg(r.label()), r.value(settings, &tg), Act::Gfx(r, -1), Act::Gfx(r, 1)));
    }
    let title = t("MENU_OPTIONS");
    // (ours: version, licence and the trademark notice, as an «About»; above it, what the last folder added said)
    let about = crate::lang::about();
    let note = match &m.folder_said {
        Some(Ok(line)) => match line.split_once(": ") {
            Some((what, path)) => format!("{what}: {}\n\n{about}", tail(path, 40)),
            None => format!("{line}\n\n{about}"),
        },
        Some(Err(e)) => format!("{}: {e}\n\n{about}", crate::lang::ours("FOLDER_NOT_ADDED").unwrap_or("NOT ADDED")),
        None => about,
    };
    panel(s, m, images, title, rows, Some(note));
}

/// The graphics settings of a page: the original's names where its video menu has
/// them. Those marked `*` wait for the next round.
fn graphics_page(s: &mut ChildSpawnerCommands, m: &mut Menu, settings: &Settings, images: &mut Assets<Image>, page: &[crate::graphics::Row]) {
    let t = |k: &str| crate::lang::ours(k).map(String::from).unwrap_or_else(|| text(&m.lexicon, k)).trim().trim_end_matches(':').trim().to_string();
    let rows = page
        .iter()
        .filter(|r| r.shown())
        .map(|&r| {
            let label = t(r.label()) + if r.next_round() { " *" } else { "" };
            (label, r.value(settings, &t), Act::Gfx(r, -1), Act::Gfx(r, 1))
        })
        .collect();
    let title = t(if page == crate::graphics::VIDEO { "MENU_VIDEO" } else { "GFX_EXPERIMENTAL" });
    let note = page.iter().any(|r| r.next_round()).then(|| t("GFX_NOTE"));
    panel(s, m, images, title, rows, note);
}

/// The original's page (`CommonControlsMenu`, `CommonControlsPage1`…): the tabs on the big
/// panel, 12 rows a page with a key and a second key, and on the small panel the map's mouse. A click waits for the key
/// ([`define_key`]). The two panels are where its menus say, and what lies on them is measured on its capture.
fn controls_page(s: &mut ChildSpawnerCommands, m: &mut Menu, images: &mut Assets<Image>) {
    use crate::controls::Map;
    let map = m.controls_map;
    let say = |m: &Menu, k: &str| text(&m.lexicon, k).trim().to_string();
    let tab = 1 + Map::ALL.iter().position(|x| *x == map).unwrap_or(0);
    let (xl, tabs) = (m.picture("Menu/options/menu_control_XL_512x512.tga", images), m.picture(&format!("Menu/options/menu_control{tab}_tab_512x32.tga"), images));
    let small = m.picture("Menu/options/menu_control_small_512x256.tga", images);
    let (left, right) = (m.picture("Menu/buttons/menu_rubr_pilV_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilH_16x32.tga", images));
    let c = crate::controls::current();
    let rows = c.rows(map);
    let pages = rows.len().div_ceil(CONTROL_ROWS).max(1);
    let page = m.controls_page.min(pages - 1);
    let footer = format!("{}  {}/{}", say(m, map.label()), page + 1, pages);
    // (a key the lexicon does not have comes back as it is: a letter's, a number's)
    let key_text = |m: &Menu, i: crate::controls::Input| match crate::controls::lexicon_key(i).map(|k| (say(m, &k), k)).filter(|(t, k)| t != k) {
        Some((t, _)) => t,
        None => crate::controls::input_name(i).unwrap_or("").to_uppercase(),
    };
    let lines: Vec<_> = rows.into_iter().enumerate().skip(page * CONTROL_ROWS).take(CONTROL_ROWS).map(|(i, r)| (i, say(m, r.label), r.keys.map(|k| k.map(|k| key_text(m, k))))).collect();
    let names = Map::ALL.map(|x| say(m, x.label()));
    let (mouse_label, keyboard_label, invert_label) = (say(m, "CONTROLS_MOUSE_SENSITIVITY"), say(m, "CONTROLS_KEYBOARD_SENSITIVITY"), say(m, "CONTROLS_INVERT_MOUSE"));
    let mut note = m.conflict.map(|x| format!("{}: {}", say(m, "CONTROLS_CONFLICT_DETECTED"), say(m, x)));
    if m.controls_saved {
        note = Some(say(m, "CONFIRMATION_CONTROLS_SUCCESS"));
    }
    if let Some((_, column)) = m.define {
        note = Some(say(m, if column == 0 { "CONTROLS_DEFINE_KEY" } else { "CONTROLS_DEFINE_ALT_KEY" }));
    }
    let cell = |p: &mut ChildSpawnerCommands, x: f32, y: f32, text_of: String, waiting: bool, act: Act| {
        p.spawn((rect(x, y, 90.0, 18.0), BackgroundColor(Color::srgb(0.75, 0.75, 0.72)), Button { act, pictures: None })).with_children(|b| {
            let inner = if waiting { LIST_PICKED } else { Color::BLACK };
            b.spawn((Node { justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..rect(1.0, 1.0, 88.0, 16.0) }, BackgroundColor(inner))).with_child((Text::new(text_of), font(9.5), TextColor(Color::WHITE)));
        });
    };
    s.spawn((rect(27.0, 125.0, 512.0, 512.0), picture(xl))).with_children(|p| {
        p.spawn((rect(0.0, 0.0, 512.0, 32.0), picture(tabs)));
        // (the tabs' places on the picture)
        for (i, (x, w)) in [(0.0, 84.0), (88.0, 84.0), (176.0, 84.0), (264.0, 132.0)].into_iter().enumerate() {
            p.spawn((Node { justify_content: JustifyContent::Center, ..rect(x, 0.0, w, 24.0) }, Button { act: Act::ControlsMap(Map::ALL[i]), pictures: None })).with_child((Text::new(names[i].clone()), font(10.5), TextColor(Color::BLACK), Node { top: Val::Px(7.0), ..default() }));
        }
        for (n, (i, label, keys)) in lines.into_iter().enumerate() {
            let y = 35.0 + CONTROL_PITCH * n as f32;
            p.spawn(rect(10.0, y + 2.0, 180.0, 16.0)).with_child((Text::new(label), font(9.5), TextColor(Color::WHITE)));
            for (column, key) in keys.into_iter().enumerate() {
                cell(p, 190.0 + 100.0 * column as f32, y, key.unwrap_or_default(), m.define == Some((i, column)), Act::Define(i, column));
            }
        }
        p.spawn(Node { justify_content: JustifyContent::Center, ..rect(10.0, 353.0, 376.0, 16.0) }).with_child((Text::new(footer), font(10.5), TextColor(Color::BLACK)));
        if page > 0 {
            p.spawn((rect(6.0, 347.0, 16.0, 24.0), picture(left), Button { act: Act::ControlsPage(-1), pictures: None }));
        }
        if page + 1 < pages {
            p.spawn((rect(375.0, 347.0, 16.0, 24.0), picture(right), Button { act: Act::ControlsPage(1), pictures: None }));
        }
    });
    let slider = |p: &mut ChildSpawnerCommands, y: f32, label: String, v: f32, act: fn(u8) -> Act| {
        p.spawn(rect(15.0, y, 200.0, 16.0)).with_child((Text::new(label), font(9.5), TextColor(Color::WHITE)));
        // (`BfSliderNode`, 0–1 in tenths; the knob's measured place at 0.25 and 0.5 says so)
        p.spawn((rect(218.0, y + 1.0, 76.0, 11.0), BackgroundColor(Color::srgb(0.75, 0.75, 0.72))));
        p.spawn((rect(219.0, y + 2.0, 74.0, 9.0), BackgroundColor(Color::BLACK)));
        p.spawn((rect(220.0 + v.clamp(0.0, 1.0) * 64.0, y + 3.0, 7.0, 7.0), BackgroundColor(Color::WHITE)));
        for i in 0..=10u8 {
            let w = 76.0 / 11.0;
            p.spawn((rect(218.0 + w * i as f32, y - 2.0, w, 17.0), Button { act: act(i), pictures: None }));
        }
    };
    s.spawn((rect(450.0, 125.0, 512.0, 256.0), picture(small))).with_children(|p| {
        slider(p, 40.0, mouse_label, c.mouse(map), Act::ControlsMouse);
        let mut y = 65.0;
        if map.has_keyboard() {
            slider(p, y, keyboard_label, c.keyboard(map), Act::ControlsKeyboard);
            y += 28.0;
        } else {
            y += 3.0;
        }
        if map.has_invert() {
            p.spawn(rect(15.0, y, 200.0, 16.0)).with_child((Text::new(invert_label), font(9.5), TextColor(Color::WHITE)));
            p.spawn((rect(218.0, y - 4.0, 20.0, 20.0), BackgroundColor(Color::srgb(0.75, 0.75, 0.72)), Button { act: Act::ControlsInvert, pictures: None })).with_children(|b| {
                b.spawn((rect(1.0, 1.0, 18.0, 18.0), BackgroundColor(Color::BLACK)));
                if c.invert(map) {
                    b.spawn((rect(5.0, 5.0, 10.0, 10.0), BackgroundColor(Color::srgb(0.5, 0.52, 0.27))));
                }
            });
        }
        if let Some(n) = note {
            p.spawn(rect(15.0, 180.0, 300.0, 30.0)).with_child((Text::new(n), font(9.5), TextColor(Color::srgb(0.95, 0.75, 0.4))));
        }
    });
}

/// After a click on a row of the controls, the next press is its key; Esc leaves it as it was, and what cannot be
/// defined (Enter, the console's) is waited past.
fn define_key(mut menu: ResMut<Menu>, keys: Res<ButtonInput<KeyCode>>, mouse: Res<ButtonInput<MouseButton>>, mut wheel: MessageReader<MouseWheel>) {
    let turned: f32 = wheel.read().map(|e| e.y).sum();
    let Some((row, column)) = menu.define else { return };
    use crate::controls::{Controls, Input};
    if keys.just_pressed(KeyCode::Escape) {
        menu.define = None;
        menu.dirty = true;
        return;
    }
    let Some(input) = crate::controls::pressed_now(&keys, &mouse, turned) else { return };
    let map = menu.controls_map;
    if !Controls::can_define(map, input) {
        menu.swallow = matches!(input, Input::Button(_));
        return;
    }
    let mut c = crate::controls::current();
    menu.conflict = c.define(map, row, column, input);
    crate::controls::set(c);
    menu.define = None;
    menu.swallow = matches!(input, Input::Button(_));
    menu.dirty = true;
}

/// A language's own name (the CJK ones stay in English: the font has not their letters).
fn native(l: &str) -> &str {
    match l {
        "French" => "Français",
        "Italian" => "Italiano",
        "Spanish" => "Español",
        "German" => "Deutsch",
        other => other,
    }
}

/// Join a server by its address (the original's `LocalMenu`/`InternetMenu` list servers; ours is
/// typed): the address, and the team.
fn join_page(s: &mut ChildSpawnerCommands, m: &mut Menu, images: &mut Assets<Image>) {
    let t = |k: &str| text(&m.lexicon, k);
    let team = if m.team == 1 { t("SINGLEPLAYER_TEAM_AXIS") } else { t("SINGLEPLAYER_TEAM_ALLIES") };
    let rows = vec![(t("ADD_SERVER_IP"), format!("{}_", m.address), Act::Join, Act::Join), (t("SINGLEPLAYER_TEAM"), team, Act::Team, Act::Team)];
    let title = t("MENU_JOIN");
    let note = m.error.clone().map(|e| format!("{}\n{e}", t("CONFIRMATION_FAILED_TO_CONNECT")));
    panel(s, m, images, title, rows, note);
}

/// `CustomGameMenu`: a frame of 256×384 at 300,125 (`menu_mod_256x256` over `menu_mod_2_256x128`), with the mods' list
/// (name and version, in the picture's first dark box) and the picked one's `CUSTOM_GAME_INFO`: its `setCustomGameUrl` line and its `setCustomGameInfo`
/// (a lexicon key or the text). The active one is marked; ACTIVATE makes the picked one the menu's.
fn custom_game(s: &mut ChildSpawnerCommands, m: &mut Menu, images: &mut Assets<Image>) {
    let t = |m: &Menu, k: &str| text(&m.lexicon, k).trim().to_string();
    let top = m.picture("Menu/multiplayer/menu_mod_256x256.tga", images);
    let bottom = m.picture("Menu/multiplayer/menu_mod_2_256x128.tga", images);
    let line = m.picture("Menu/buttons/menu_rubr_line_4x32.tga", images);
    let up = m.picture("Menu/buttons/menu_scrollpilupp_16x8.tga", images);
    let down = m.picture("Menu/buttons/menu_scrollpilner_16x8.tga", images);
    let (title, name_h, version_h, info_h) = (t(m, "MENU_CUSTOM_GAME"), t(m, "CUSTOM_GAME_NAME"), t(m, "CUSTOM_GAME_VERSION"), t(m, "CUSTOM_GAME_INFO"));
    let rows: Vec<(usize, String, String)> = m.mods.iter().zip(&m.mod_info).enumerate().skip(m.mod_scroll).take(MOD_ROWS).map(|(i, (f, init))| (i, f.clone(), init.version.clone().unwrap_or_default())).collect();
    let picked = m.mod_info.get(m.mod_pick).cloned().unwrap_or_default();
    // (a key of the mod's lexicon or of bf1942's, else the text as it is)
    let info = picked.info.map(|i| text(&m.lexicon, &i)).unwrap_or_default();
    let about = [picked.url.unwrap_or_default(), info].into_iter().filter(|x| !x.trim().is_empty()).collect::<Vec<_>>().join("\n\n");
    let (active, pick, more) = (m.mod_index, m.mod_pick, m.mods.len() > MOD_ROWS);
    let header = |p: &mut ChildSpawnerCommands, y: f32, left: String, right: Option<String>| {
        p.spawn((rect(4.0, y, 232.0, 18.0), BackgroundColor(Color::BLACK))).with_children(|h| {
            h.spawn((rect(1.0, 1.0, 230.0, 16.0), BackgroundColor(HEADER_FILL)));
            h.spawn(rect(20.0, 3.0, 150.0, 14.0)).with_child((Text::new(left), font(10.5), TextColor(LIST_TEXT)));
            if let Some(r) = right {
                h.spawn((rect(170.0, -1.0, 4.0, 22.0), picture(line.clone())));
                h.spawn(rect(178.0, 3.0, 54.0, 14.0)).with_child((Text::new(r), font(10.5), TextColor(LIST_TEXT)));
            }
        });
    };
    s.spawn(rect(300.0, 125.0, 256.0, 384.0)).with_children(|f| {
        f.spawn((rect(0.0, 0.0, 256.0, 256.0), picture(top)));
        f.spawn((rect(0.0, 256.0, 256.0, 128.0), picture(bottom)));
        f.spawn(rect(12.0, 8.0, 230.0, 20.0)).with_child((Text::new(title), font(12.0), TextColor(BUTTON_TEXT)));
        header(f, 34.0, name_h, Some(version_h));
        if more {
            f.spawn((rect(237.0, 56.0, 16.0, 8.0), picture(up), Button { act: Act::ModScroll(-1), pictures: None }));
            f.spawn((rect(237.0, 52.0 + ROW * MOD_ROWS as f32 - 4.0, 16.0, 8.0), picture(down), Button { act: Act::ModScroll(1), pictures: None }));
        }
        for (n, (i, folder, version)) in rows.into_iter().enumerate() {
            let bg = if i == pick { LIST_PICKED } else { Color::NONE };
            let mark = if i == active { "» " } else { "" };
            f.spawn((rect(4.0, 54.0 + ROW * n as f32, 232.0, ROW), BackgroundColor(bg), Button { act: Act::PickMod(i), pictures: None })).with_children(|r| {
                r.spawn(rect(6.0, 0.0, 160.0, ROW)).with_child((Text::new(format!("{mark}{folder}")), font(10.5), TextColor(LIST_TEXT)));
                r.spawn(rect(178.0, 0.0, 54.0, ROW)).with_child((Text::new(version), font(10.5), TextColor(LIST_TEXT)));
            });
        }
        // (in the picture's second dark box, the text running on into the third)
        header(f, 151.0, info_h, None);
        f.spawn((Node { overflow: Overflow::clip(), ..rect(10.0, 174.0, 224.0, 190.0) },)).with_child((Text::new(about), font(10.0), TextColor(LIST_TEXT)));
    });
}

/// The debriefing's panel and, under it, its buttons' (`LoadMenu`: the bar is at 162, 535).
/// HYPOTHESIS: the panel's height on the screen, just over the bar.
const DEBRIEFING: (f32, f32) = (162.0, 21.0);
const DEBRIEFING_BAR: (f32, f32) = (162.0, 535.0);

/// After a single player's battle (`LoadMenu`'s with `Debriefing/SP_debriefing_512x512`): how it ended, each side's tickets, the level's text
/// about it, how the campaign stands, the three best and the player's own numbers. Where things are is the menu's file, in the
/// fields of the panel's picture.
// TODO: the numbers of the original's that are not counted here (headshots, and what was destroyed by kind), and the last screen of a
// campaign (`Debriefing/*_Win_Camp`, `*_Lose_Camp`).
fn debriefing(s: &mut ChildSpawnerCommands, m: &mut Menu, images: &mut Assets<Image>, fonts: &mut crate::bmfont::BmFonts) {
    let Some(o) = m.outcome.clone() else { return };
    let (x, y) = DEBRIEFING;
    let side = |t: u32| if t == 1 { "axis" } else { "allied" };
    let t = |m: &Menu, k: &str| text(&m.lexicon, k).trim().trim_end_matches(':').to_string();
    let back = load_picture_path(&m.vfs, &o.level, &crate::briefing::level_menu_arg(&m.vfs, &o.level, "game.setLoadPicture").unwrap_or_default());
    let back = match back {
        Some(p) => m.textures.texture(&m.vfs, &p, images),
        None => m.picture("Load/Pacific", images),
    };
    let about = o.rating.text().and_then(|r| crate::briefing::level_menu_arg(&m.vfs, &o.level, &format!("game.set{}Debriefing{r}", if o.team == 1 { "Axis" } else { "Allied" })));
    // (a key without a text says nothing)
    let about = about.map(|k| (t(m, &k), k)).filter(|(text, k)| !text.eq_ignore_ascii_case(k)).map_or(String::new(), |(text, _)| text);
    let over = o.battle.is_some() && m.campaign.over();
    let lines = fonts.get(&m.vfs, "Trebuchet MS8", images).map_or_else(Vec::new, |f| crate::bmfont::wrap(&f, about.trim(), 484.0, 1.0));
    let line = |font: &'static str, text: String, color: Color, lx: f32, ly: f32, width: f32, justify: Justify| {
        let mut b = crate::bmfont::BmText::new(font, color, 1.0, width, justify, false);
        b.text = text;
        (rect(x + lx, y + ly, width, 20.0), b)
    };
    let at = |lx: f32, ly: f32, w: f32, h: f32| rect(x + lx, y + ly, w, h);
    s.spawn((rect(0.0, 0.0, W, H), BackgroundColor(Color::BLACK), picture(back)));
    s.spawn((at(0.0, 0.0, 512.0, 512.0), picture(m.picture("Debriefing/SP_debriefing_512x512", images))));
    s.spawn((rect(DEBRIEFING_BAR.0, DEBRIEFING_BAR.1, 512.0, 64.0), picture(m.picture("Debriefing/SP_debriefing_SMALL_512x64", images))));
    s.spawn(line("Trebuchet MS18", t(m, o.rating.key()), Color::BLACK, 5.0, 0.0, 502.0, Justify::Center));
    for (k, tx) in [(0, 150.0), (1, 250.0)] {
        let flag = o.flags[k].as_ref().and_then(|f| m.textures.texture(&m.vfs, f, images));
        s.spawn((at(tx + 22.0, 33.0, 16.0, 16.0), picture(flag)));
        s.spawn(line("Trebuchet MS11 - Latin", o.tickets[k].max(0).to_string(), Color::BLACK, tx + 42.0, 31.0, 60.0, Justify::Left));
    }
    for (i, l) in lines.into_iter().take(9).enumerate() {
        s.spawn(line("Trebuchet MS8", l, Color::WHITE, 14.0, 56.0 + 13.0 * i as f32, 484.0, Justify::Left));
    }
    if o.battle.is_some() {
        s.spawn(line("standard6", t(m, if over { "DEBRIEFING_CAMPAIGN_STATUS_FINAL" } else { "DEBRIEFING_CAMPAIGN_STATUS" }), Color::BLACK, 10.0, 181.0, 300.0, Justify::Left));
        s.spawn((at(405.0, 179.0, 128.0, 16.0), picture(m.picture("Debriefing/statusbar", images))));
        // (the bar is 93 px of its pictures, with an edge of one)
        let full = m.picture("Debriefing/statusbar_full", images);
        s.spawn(Node { overflow: Overflow::clip(), ..at(405.0, 179.0, 1.0 + 91.0 * m.campaign.standing(), 15.0) }).with_children(|b| {
            b.spawn((rect(0.0, 0.0, 128.0, 16.0), picture(full)));
        });
    }
    // the headings' strips, as the briefing's
    for (sy, key) in [(198.0, "DEBRIEFING_HEADING"), (292.0, "DEBRIEFING_STATISTICS")] {
        s.spawn((at(4.0, sy, 502.0, 17.0), BackgroundColor(Color::BLACK)));
        s.spawn((at(5.0, sy + 1.0, 501.0, 15.0), BackgroundColor(Color::srgb(0.5195, 0.4902, 0.3))));
        s.spawn(line("standard6", t(m, key), Color::BLACK, 10.0, sy + 3.0, 200.0, Justify::Left));
    }
    const COLUMNS: [(f32, &str); 3] = [(218.0, "score"), (266.0, "kills"), (318.0, "death")];
    for (cx, icon) in COLUMNS {
        s.spawn((at(cx + 4.0, 199.0, 16.0, 16.0), picture(m.picture(&format!("Menu/serverinfo/menu_icon_{icon}_16x16"), images))));
    }
    const MEDALS: [&str; 3] = ["gold", "silver", "bronze"];
    for (i, b) in o.best.iter().enumerate() {
        let ly = 221.0 + 22.0 * i as f32;
        s.spawn((at(10.0, ly, 8.0, 8.0), picture(m.picture(&format!("Debriefing/medals/{}_{}_8x8", side(b.team), MEDALS[i]), images))));
        s.spawn(line("standard6", b.name.clone(), Color::WHITE, 26.0, ly, 190.0, Justify::Left));
        for ((cx, _), n) in COLUMNS.iter().zip([b.score.to_string(), b.kills.to_string(), b.deaths.to_string()]) {
            s.spawn(line("standard6", n, Color::WHITE, cx - 18.0, ly, 60.0, Justify::Center));
        }
    }
    for (i, (key, value)) in o.numbers.iter().enumerate() {
        let ly = 312.0 + 15.0 * i as f32;
        s.spawn(line("standard6", t(m, key), Color::WHITE, 10.0, ly, 200.0, Justify::Left));
        s.spawn(line("standard6", value.clone(), Color::WHITE, 200.0, ly, 96.0, Justify::Center));
    }
    // (the player's own medal, large, to the right of its numbers; ours: none for nothing, which can be third in a short battle)
    if let Some(medal) = MEDALS.get(o.place).filter(|_| o.best.get(o.place).is_some_and(|b| b.score > 0)) {
        s.spawn((at(420.0, 330.0, 32.0, 32.0), picture(m.picture(&format!("Debriefing/medals/{}_XL_{medal}_32x32", side(o.team)), images))));
    }
}

/// The campaign is over: `LoadMenu`'s four screens, a picture over the whole of it with a line of text 200 from the top. (Their second
/// text, `DEBRIEFING_…_HISTORIC`, is empty in the game's own lexicon.)
fn campaign_over(s: &mut ChildSpawnerCommands, m: &mut Menu, images: &mut Assets<Image>) {
    let (side, won) = (if m.campaign.team == 1 { "Axis" } else { "Allied" }, m.campaign.won());
    let back = m.picture(&format!("Debriefing/{side}_{}_Camp", if won { "Win" } else { "Lose" }), images);
    let key = format!("DEBRIEFING_{}_{}", side.to_uppercase(), if won { "VICTORY" } else { "DEFEAT" });
    let mut line = crate::bmfont::BmText::new("Trebuchet MS8", Color::WHITE, 1.0, W, Justify::Center, false);
    line.text = text(&m.lexicon, &key).trim().to_string();
    s.spawn((rect(0.0, 0.0, W, H), BackgroundColor(Color::BLACK), picture(back)));
    s.spawn((rect(0.0, 200.0, W, 20.0), line));
}

/// `CreateGameMenu` (in its frame at 10,100): the settings (left), the level's picture and the
/// levels (middle), the game types (right). The settings are ours: the original's are a server's.
fn create_game(s: &mut ChildSpawnerCommands, m: &mut Menu, images: &mut Assets<Image>) {
    let t = |m: &Menu, k: &str| text(&m.lexicon, k);
    let xl = m.picture("Menu/menu_creategameXL_512x512.tga", images);
    let karta = m.picture("Menu/menu_creategame_karta_256x128.tga", images);
    let list = m.picture("Menu/menu_creategame_List_256x512.tga", images);
    let types = m.picture("Menu/menu_creategameType_256x128.tga", images);
    let up = m.picture("Menu/buttons/menu_scrollpilupp_16x8.tga", images);
    let down = m.picture("Menu/buttons/menu_scrollpilner_16x8.tga", images);
    let left = [m.picture("Menu/buttons/menu_rubr_pilV_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilV_MO_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilV_MO_16x32.tga", images)];
    let right = [m.picture("Menu/buttons/menu_rubr_pilH_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilH_MO_16x32.tga", images), m.picture("Menu/buttons/menu_rubr_pilH_MO_16x32.tga", images)];
    let pics = |p: &[Option<Handle<Image>>; 3]| p.iter().cloned().collect::<Option<Vec<_>>>().map(|v| [v[0].clone(), v[1].clone(), v[2].clone()]);
    let thumb = m.levels.get(m.level).map(|l| format!("../bf1942/levels/{}/Menu/thumbnail.tga", l.name)).and_then(|n| m.picture(&n, images));
    // TODO: a level without a lexicon key shows here as «GC Endor»; not measured against the original's LEVELS list (GCMOD, its create-game menu).
    let level_name = |l: &LevelInfo| {
        let n = l.name.replace('_', " ");
        let mut c = n.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    };
    let rows: Vec<(usize, String)> = m.listed().into_iter().skip(m.scroll).take(LEVEL_ROWS).map(|i| (i, level_name(&m.levels[i]))).collect();
    // (a single player's has no game types to choose: in their place, the campaign's results so far, `CampaignMenu`'s STATISTICS)
    let single = m.single();
    let modes: Vec<String> = if single { Vec::new() } else { m.modes().iter().map(|&i| t(m, MODES[i].1)).collect() };
    let result = (m.page == Page::Campaign).then(|| m.levels.get(m.level)).flatten().and_then(|l| m.campaign.results.get(crate::campaign::battle(&l.name)?)).map(|r| t(m, r.key()));
    let team = if m.side() == 1 { t(m, "SINGLEPLAYER_TEAM_AXIS") } else { t(m, "SINGLEPLAYER_TEAM_ALLIES") };
    let mut settings = vec![
        (t(m, "MAPVOTE_MOD").to_uppercase(), m.mods[m.mod_index].clone(), Act::Mod(-1), Act::Mod(1)),
        (t(m, "SINGLEPLAYER_TEAM"), team, Act::Team, Act::Team),
        (t(m, "GENERAL_OPTIONS_PERCENTAGE_OF_BOTS"), m.bots.to_string(), Act::Bots(-4), Act::Bots(4)),
        // the original's slider (`CREATE_GAME_FRIENDLY_FIRE`, 0–100 %); here by tens
        (t(m, "CREATE_GAME_FRIENDLY_FIRE"), format!("{} %", m.friendly_fire), Act::FriendlyFire(-10), Act::FriendlyFire(10)),
    ];
    if single {
        // (the mod is the one the menu is in: CUSTOM GAME)
        settings.remove(0);
        settings.insert(1, (t(m, "SINGLEPLAYER_DIFFICULTY"), t(m, m.difficulty.key()), Act::Difficulty(-1), Act::Difficulty(1)));
    } else {
        // (a slider in the original too, AI SKILLS; here the three steps a single player's DIFFICULTY has)
        settings.insert(3, (t(m, "SINGLEPLAYER_AI_SKILLS"), t(m, m.bot_skill.key()), Act::Skill(-1), Act::Skill(1)));
    }
    // (a campaign's side is for all its battles)
    let fixed = m.page == Page::Campaign && m.campaign.begun();
    let (level, mode) = (m.level, m.mode);
    let title = t(m, match m.page {
        Page::Campaign if fixed => "SINGLEPLAYER_CONTINUE_CAMPAIGN",
        Page::Campaign => "SINGLEPLAYER_NEW_CAMPAIGN",
        Page::Skirmish => "SINGLEPLAYER_SKIRMISH",
        _ => "CREATE_GAME",
    });
    let (levels_title, types_title) = (t(m, "CREATE_GAME_LEVELS"), t(m, if single { "SINGLEPLAYER_STATISTICS" } else { "CREATE_GAME_GAME_TYPE" }));

    s.spawn(Node { overflow: Overflow::clip(), ..rect(10.0, 100.0, 780.0, 440.0) }).with_children(|f| {
        // the settings
        f.spawn((rect(15.0, 25.0, 512.0, 512.0), picture(xl))).with_children(|p| {
            p.spawn(rect(17.0, 8.0, 300.0, 20.0)).with_child((Text::new(title), font(12.0), TextColor(BUTTON_TEXT)));
            for (k, (label, value, less, more)) in settings.into_iter().enumerate() {
                let y = 45.0 + 30.0 * k as f32;
                p.spawn(rect(17.0, y + 4.0, 170.0, 20.0)).with_child((Text::new(label), font(11.0), TextColor(LIST_TEXT)));
                p.spawn(Node { justify_content: JustifyContent::Center, ..rect(208.0, y + 4.0, 110.0, 20.0) }).with_child((Text::new(value), font(11.0), TextColor(LIST_TEXT)));
                if !(fixed && less == Act::Team) {
                    p.spawn((rect(190.0, y - 4.0, 16.0, 32.0), picture(left[0].clone()), Button { act: less, pictures: pics(&left) }));
                    p.spawn((rect(320.0, y - 4.0, 16.0, 32.0), picture(right[0].clone()), Button { act: more, pictures: pics(&right) }));
                }
            }
        });
        // the level's picture
        f.spawn((rect(375.0, 25.0, 256.0, 128.0), picture(karta))).with_children(|k| {
            k.spawn((rect(5.0, 5.0, 172.0, 128.0), picture(thumb)));
        });
        // the levels
        f.spawn((rect(375.0, 136.0, 256.0, 512.0), picture(list.clone()))).with_children(|l| {
            l.spawn(rect(17.0, 8.0, 150.0, 20.0)).with_child((Text::new(levels_title), font(11.0), TextColor(BUTTON_TEXT)));
            l.spawn((rect(166.0, 15.0, 16.0, 8.0), picture(up.clone()), Button { act: Act::Scroll(-(LEVEL_ROWS as i32)), pictures: None }));
            l.spawn((rect(166.0, 247.0, 16.0, 8.0), picture(down.clone()), Button { act: Act::Scroll(LEVEL_ROWS as i32), pictures: None }));
            for (n, (i, name)) in rows.into_iter().enumerate() {
                let bg = if i == level { LIST_PICKED } else { Color::NONE };
                l.spawn((rect(6.0, 29.0 + ROW * n as f32, 158.0, ROW), BackgroundColor(bg), Button { act: Act::Level(i), pictures: None })).with_child((Text::new(name), font(10.5), TextColor(LIST_TEXT)));
            }
        });
        // the game types, or how the picked battle of the campaign ended
        if single && result.is_none() {
            return;
        }
        f.spawn((rect(585.0, 25.0, 256.0, 128.0), picture(types))).with_children(|g| {
            g.spawn(rect(17.0, 8.0, 150.0, 20.0)).with_child((Text::new(types_title), font(11.0), TextColor(BUTTON_TEXT)));
            if let Some(r) = result {
                g.spawn(rect(12.0, 32.0, 158.0, ROW)).with_child((Text::new(r), font(10.5), TextColor(LIST_TEXT)));
            }
            for (n, name) in modes.into_iter().enumerate() {
                let bg = if n == mode { LIST_PICKED } else { Color::NONE };
                g.spawn((rect(6.0, 30.0 + ROW * n as f32, 158.0, ROW), BackgroundColor(bg), Button { act: Act::Mode(n), pictures: None })).with_child((Text::new(name), font(10.5), TextColor(LIST_TEXT)));
            }
        });
    });
}

/// Pictures follow the mouse; a click does what the button says.
fn buttons(
    mut menu: ResMut<Menu>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut windows: Query<&mut Window>,
    mut q: Query<(&ComputedNode, &UiGlobalTransform, &Button, Option<&mut ImageNode>)>,
    mut inner: Query<(&Picture, &mut ImageNode), Without<Button>>,
    mut exit: MessageWriter<AppExit>,
    mut settings: ResMut<Settings>,
    mut commands: Commands,
    mut sounds: ResMut<crate::sound::Sounds>,
) {
    use crate::sound::{MENU_HIGHLIGHT, MENU_OK, MENU_SOUNDS, MENU_START_GAME};
    menu.frames += 1;
    let mut act = None;
    if menu.auto_start.is_some_and(|f| menu.frames == f) {
        act = Some(Act::Start);
    }
    if let Some(a) = menu.pending.take() {
        act = Some(match a {
            // (the next level of the list)
            Act::Level(usize::MAX) => {
                let l = menu.listed();
                let at = l.iter().position(|&i| i == menu.level).map_or(0, |k| k + 1);
                Act::Level(l.get(at % l.len().max(1)).copied().unwrap_or(0))
            }
            Act::PickMod(usize::MAX) => Act::PickMod((menu.mod_pick + 1) % menu.mods.len().max(1)),
            a => a,
        });
    }
    let at = windows.single().ok().and_then(|w| w.physical_cursor_position());
    let mut hovered = None;
    let asking = menu.asking;
    for (n, t, b, img) in &mut q {
        let over = at.is_some_and(|at| n.contains_point(*t, at));
        if let (Some(p), Some(mut img)) = (&b.pictures, img) {
            let k = match (over, mouse.pressed(MouseButton::Left)) {
                (false, _) => 0,
                (true, false) => 1,
                (true, true) => 2,
            };
            if img.image != p[k] {
                img.image = p[k].clone();
            }
        }
        // (with the question up, only its answers)
        if over && mouse.just_pressed(MouseButton::Left) && (asking.is_none() || matches!(b.act, Act::No | Act::Exit | Act::Disconnect | Act::NewCampaign)) {
            act = Some(b.act);
        }
        if over {
            hovered = Some(b.act);
        }
    }
    if hovered != menu.hovered {
        if hovered.is_some() && menu.loading.is_none() {
            sounds.play_flat(&menu.vfs, MENU_SOUNDS, MENU_HIGHLIGHT);
        }
        menu.hovered = hovered;
    }
    for (p, mut img) in &mut inner {
        let Some(pics) = &p.pictures else { continue };
        let k = match (hovered == Some(p.act), mouse.pressed(MouseButton::Left)) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        };
        // (a pressed one stays so: the page it opened)
        if img.image != pics[k] && !(k == 0 && img.image == pics[2] && menu.page_of(p.act)) {
            img.image = pics[k].clone();
        }
    }
    // (the click that was a key's, or any while a key is waited for)
    if std::mem::take(&mut menu.swallow) || menu.define.is_some() {
        return;
    }
    let Some(act) = act else { return };
    if menu.loading.is_some() {
        return;
    }
    let m = &mut *menu;
    sounds.play_flat(&m.vfs, MENU_SOUNDS, if matches!(act, Act::Start | Act::Join | Act::Replay | Act::Next) { MENU_START_GAME } else { MENU_OK });
    match act {
        Act::Go(p) | Act::Tab(p) => {
            if p == Page::CustomGame && m.page != p {
                m.mod_pick = m.mod_index;
                m.mod_scroll = m.mod_scroll.min(m.mod_pick).max((m.mod_pick + 1).saturating_sub(MOD_ROWS));
            }
            m.page = p;
            m.opened();
        }
        Act::Exit => {
            exit.write(AppExit::Success);
        }
        Act::Mod(d) => {
            let n = m.mods.len();
            let old = m.mod_index;
            m.mod_index = (m.mod_index as i32 + d).rem_euclid(n as i32) as usize;
            if let Err(e) = m.mount() {
                warn!("{e}");
                m.mod_index = old;
                let _ = m.mount();
            }
        }
        Act::PickMod(i) => {
            m.mod_pick = i.min(m.mods.len().saturating_sub(1));
            // (the list follows the pick)
            m.mod_scroll = m.mod_scroll.min(m.mod_pick).max((m.mod_pick + 1).saturating_sub(MOD_ROWS));
        }
        Act::ModScroll(d) => m.mod_scroll = (m.mod_scroll as i32 + d).clamp(0, m.mods.len().saturating_sub(MOD_ROWS) as i32) as usize,
        Act::Activate => {
            let old = m.mod_index;
            m.mod_index = m.mod_pick;
            match m.mount() {
                Ok(()) => {
                    // remembered, as the original's restart into the mod: the next start opens it
                    settings.last_mod = m.mods[m.mod_index].clone();
                    settings.save();
                }
                Err(e) => {
                    warn!("{e}");
                    m.mod_index = old;
                    let _ = m.mount();
                }
            }
        }
        Act::Level(i) => {
            m.level = i;
            m.mode = 0;
        }
        Act::Scroll(d) => scroll(m, d),
        Act::Mode(i) => m.mode = i,
        Act::Team => m.team = 3 - m.team,
        Act::NewCampaign => {
            m.asking = None;
            m.campaign = Default::default();
            settings.campaign = Default::default();
            settings.save();
            m.opened();
        }
        Act::Bots(d) => m.bots = (m.bots as i32 + d).clamp(0, MAX_BOTS as i32) as u32,
        Act::Difficulty(d) => m.difficulty = m.difficulty.step(d),
        Act::Skill(d) => m.bot_skill = m.bot_skill.step(d),
        Act::FriendlyFire(d) => m.friendly_fire = (m.friendly_fire as i32 + d).clamp(0, 100) as u32,
        Act::Replay | Act::Next | Act::Done => {
            if let Some(o) = m.outcome.take() {
                m.page = if o.battle.is_some() { Page::Campaign } else { Page::Skirmish };
                m.opened();
                let fought = m.levels.iter().position(|l| l.name.eq_ignore_ascii_case(&o.level));
                if let (Act::Replay, Some(l)) | (Act::Done, Some(l)) = (act, fought.filter(|_| act == Act::Replay || o.battle.is_none())) {
                    m.level = l;
                }
                if act != Act::Done {
                    m.loading = Some(load_frames());
                }
            }
        }
        Act::Start => {
            if m.listed().contains(&m.level) {
                m.loading = Some(load_frames());
            }
        }
        Act::Join => {
            if !m.address.trim().is_empty() {
                m.error = None;
                m.loading = Some(load_frames());
            }
        }
        Act::ControlsMap(map) => {
            m.controls_map = map;
            m.controls_page = 0;
            m.conflict = None;
            m.controls_saved = false;
        }
        Act::ControlsPage(d) => controls_page_turn(m, d),
        Act::Define(row, column) => {
            m.define = Some((row, column));
            m.conflict = None;
            m.controls_saved = false;
        }
        Act::ControlsDefault => {
            let mut c = crate::controls::current();
            c.reset(m.controls_map);
            crate::controls::set(c);
            m.conflict = None;
            m.controls_saved = false;
        }
        Act::ControlsMouse(_) | Act::ControlsKeyboard(_) | Act::ControlsInvert => {
            let mut c = crate::controls::current();
            match act {
                Act::ControlsMouse(v) => c.set_mouse(m.controls_map, v as f32 / 10.0),
                Act::ControlsKeyboard(v) => c.set_keyboard(m.controls_map, v as f32 / 10.0),
                _ => c.set_invert(m.controls_map, !c.invert(m.controls_map)),
            }
            crate::controls::set(c);
            m.controls_saved = false;
        }
        Act::ControlsSave => {
            crate::controls::current().save();
            m.controls_saved = true;
        }
        Act::Ask(a) => m.asking = Some(a),
        Act::No => m.asking = None,
        Act::Disconnect => {
            m.asking = None;
            commands.insert_resource(Teardown);
            m.in_game = false;
            m.page = Page::Main;
        }
        Act::Gfx(row, d) => {
            row.step(&mut settings, d);
            settings.save();
            settings.apply();
            settings.apply_graphics();
            if let Ok(mut w) = windows.single_mut() {
                let mode = if settings.vsync { bevy::window::PresentMode::AutoVsync } else { bevy::window::PresentMode::AutoNoVsync };
                if w.present_mode != mode {
                    w.present_mode = mode;
                }
                let screen = crate::window_mode(settings.fullscreen);
                if w.mode != screen {
                    w.mode = screen;
                }
            }
        }
        Act::AddFolder => {
            if !m.folder.trim().is_empty() {
                let dir = typed_path(&m.folder);
                add_folder(m, &mut settings, &dir);
            }
        }
        Act::Hd | Act::Pack(_) => {
            // all on or all off, or one (their order: `bytefield-content`)
            let c = &mut settings.content;
            if let Act::Pack(i) = act {
                if let Some(p) = c.packs.get_mut(i) {
                    p.on = !p.on;
                }
            } else {
                let on = !c.packs.iter().any(|p| p.on);
                c.packs.iter_mut().for_each(|p| p.on = on);
            }
            settings.save();
            settings.apply_content(None, None);
            // (the menu's own pictures may be the pack's)
            if let Err(e) = m.mount() {
                warn!("{e}");
            }
        }
        Act::Volume(_) | Act::Lang(_) => {
            let s = &mut *settings;
            match act {
                Act::Volume(d) => s.volume = ((s.volume * 10.0).round() + d as f32).clamp(0.0, 10.0) / 10.0,
                Act::Lang(d) => {
                    let now = LANGUAGES.iter().position(|(_, l)| *l == crate::settings::language()).unwrap_or(0);
                    s.lang = LANGUAGES[(now as i32 + d).rem_euclid(LANGUAGES.len() as i32) as usize].1.into();
                }
                _ => {}
            }
            s.apply();
            s.save();
        }
    }
    m.dirty = true;
}

fn scroll(m: &mut Menu, d: i32) {
    let max = m.listed().len().saturating_sub(LEVEL_ROWS) as i32;
    m.scroll = (m.scroll as i32 + d).clamp(0, max) as usize;
}

fn controls_page_turn(m: &mut Menu, d: i32) {
    let pages = crate::controls::current().rows(m.controls_map).len().div_ceil(CONTROL_ROWS).max(1) as i32;
    m.controls_page = (m.controls_page as i32 + d).clamp(0, pages - 1) as usize;
}

/// The wheel scrolls the levels, and the controls.
fn wheel(mut menu: ResMut<Menu>, mut events: MessageReader<MouseWheel>) {
    let mut d = 0.0;
    for e in events.read() {
        d += match e.unit {
            MouseScrollUnit::Line => e.y * 3.0,
            MouseScrollUnit::Pixel => e.y / 10.0,
        };
    }
    if d != 0.0 && (menu.page == Page::CreateGame || menu.single()) {
        scroll(&mut menu, -d.round() as i32);
        menu.dirty = true;
    }
    if d != 0.0 && menu.page == Page::Controls && menu.define.is_none() {
        controls_page_turn(&mut menu, -(d.signum() as i32));
        menu.dirty = true;
    }
}

/// The list's first row that shows row `at`, moved no more than it must from `scroll`.
fn scroll_to(scroll: usize, at: usize, rows: usize) -> usize {
    scroll.min(at).max((at + 1).saturating_sub(rows))
}

/// The server's address is typed on the join page; Enter joins. On the options' page, a folder; Enter adds it. Where a game is
/// created, up and down pick the level before and after (held, they go on; at the list's ends they stop).
fn typing(mut menu: ResMut<Menu>, mut keys: MessageReader<bevy::input::keyboard::KeyboardInput>) {
    use bevy::input::keyboard::Key;
    let mut changed = false;
    for k in keys.read() {
        if !k.state.is_pressed() || menu.loading.is_some() || menu.asking.is_some() {
            continue;
        }
        if menu.page == Page::CreateGame || menu.single() {
            // (from the one asked for already, if two come in a frame; `buttons` picks it, with its sound)
            let at = match menu.pending {
                Some(Act::Level(i)) if i < menu.levels.len() => i,
                _ => menu.level,
            };
            let listed = menu.listed();
            let at = listed.iter().position(|&i| i == at).unwrap_or(0);
            let to = match &k.logical_key {
                Key::ArrowUp => at.saturating_sub(1),
                Key::ArrowDown => (at + 1).min(listed.len().saturating_sub(1)),
                _ => continue,
            };
            if to != at {
                menu.scroll = scroll_to(menu.scroll, to, LEVEL_ROWS);
                menu.pending = Some(Act::Level(listed[to]));
            }
            continue;
        }
        if menu.page == Page::Options {
            match &k.logical_key {
                Key::Character(c) => menu.folder.extend(c.chars().filter(|ch| !ch.is_control())),
                Key::Space => menu.folder.push(' '),
                Key::Backspace => _ = menu.folder.pop(),
                Key::Enter => menu.pending = Some(Act::AddFolder),
                _ => continue,
            }
            let end = menu.folder.char_indices().nth(1024).map_or(menu.folder.len(), |(i, _)| i);
            menu.folder.truncate(end);
            changed = true;
            continue;
        }
        if menu.page != Page::Join {
            continue;
        }
        match &k.logical_key {
            Key::Character(c) => {
                for ch in c.chars().filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | ':' | '-')) {
                    if menu.address.len() < 64 {
                        menu.address.push(ch);
                    }
                }
            }
            Key::Backspace => {
                menu.address.pop();
            }
            Key::Enter if !menu.address.is_empty() => {
                menu.error = None;
                menu.loading = Some(load_frames());
            }
            _ => continue,
        }
        changed = true;
    }
    if changed {
        menu.dirty = true;
    }
}

/// Esc in a round opens the menu over it (the round goes on: it is a server's, or the bots'), and
/// closes it again. A script's round has no menu.
fn escape(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>, mut steps: ResMut<Steps>, game: Res<crate::play::Game>, round: Option<Res<Round>>, menu: Option<Res<Menu>>, settings: Res<Settings>, roots: Query<Entity, Or<(With<Root>, With<MenuCamera>)>>, mut ui: ResMut<UiScale>, mut loaded: Option<ResMut<JustLoaded>>) {
    let step = std::mem::take(&mut steps.esc);
    let cancels = loaded.as_ref().map(|l| l.page);
    if let Some(l) = loaded.as_mut() {
        l.frames -= 1;
        if l.frames == 0 {
            commands.remove_resource::<JustLoaded>();
        }
    }
    // (Esc in the chat box drops the line, not the round)
    if !(step || keys.just_pressed(KeyCode::Escape) && !game.scripted() && game.chat_box.is_none()) {
        return;
    }
    // (as [`Act::Disconnect`], on the page it was started from)
    if let (Some(page), None, Some(r)) = (cancels, &menu, &round) {
        match Menu::new(r.game.clone(), &r.mod_name, page, None, &settings) {
            Ok(m) => {
                commands.insert_resource(m);
                commands.insert_resource(Teardown);
                commands.remove_resource::<JustLoaded>();
            }
            Err(e) => warn!("menu: {e}"),
        }
        return;
    }
    match menu {
        // (with a key waited for, Esc is `define_key`'s)
        Some(m) if m.in_game && m.loading.is_none() && m.define.is_none() => {
            for e in &roots {
                commands.entity(e).despawn();
            }
            ui.0 = 1.0;
            commands.remove_resource::<Menu>();
        }
        Some(_) => {}
        None => {
            let Some(r) = round else { return };
            match Menu::new(r.game.clone(), &r.mod_name, Page::Main, None, &settings) {
                Ok(mut m) => {
                    m.in_game = true;
                    commands.insert_resource(m);
                }
                Err(e) => warn!("menu: {e}"),
            }
        }
    }
}

/// The 800×600 screen as large as the window lets it.
fn scale(windows: Query<&Window>, mut ui: ResMut<UiScale>) {
    let Ok(w) = windows.single() else { return };
    let s = (w.width() / W).min(w.height() / H).max(0.1);
    if (ui.0 - s).abs() > 1e-3 {
        ui.0 = s;
    }
}

/// After the "loading" text has shown: what was chosen goes to `main`, and the menu goes away.
fn load(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>, mut menu: ResMut<Menu>, mut settings: ResMut<Settings>, roots: Query<Entity, Or<(With<Root>, With<MenuCamera>)>>, mut ui: ResMut<UiScale>, time: Res<Time<Real>>, mut since: Local<Option<f32>>, mut fill: Query<&mut Node, With<LoadFill>>) {
    let Some(n) = menu.loading else {
        *since = None;
        return;
    };
    if keys.just_pressed(KeyCode::Escape) {
        menu.loading = None;
        (menu.preload, menu.preload_failed) = (None, false);
        menu.dirty = true;
        return;
    }
    if n > 0 {
        menu.loading = Some(n - 1);
        return;
    }
    // (and in a browser a second as well: the frames alone did not do on a Mac drawing 120 a second, whose page stayed
    // grey, the loading screen drawn but not yet shown when the load stopped everything)
    let now = time.elapsed_secs();
    if cfg!(target_arch = "wasm32") && now - *since.get_or_insert(now) < 1.0 {
        return;
    }
    if PRELOAD && menu.page != Page::Join && !menu.preload_failed && !preload(&mut menu, &mut fill, time.delta_secs()) {
        return;
    }
    let m = &*menu;
    if m.page == Page::Join {
        let a = m.address.trim().to_string();
        settings.last_server = a.clone();
        settings.team = m.team;
        commands.remove_resource::<crate::campaign::Playing>();
        commands.insert_resource(Chosen { mod_name: String::new(), level: String::new(), mode: String::new(), team: m.team, bots: 0, friendly_fire: m.friendly_fire, difficulty: None, bot_skill: None, connect: Some(a),
        });
    } else {
        let l = &m.levels[m.level];
        let mode = m.chosen_mode();
        if m.single() {
            // (its page and its mode are not the last game created)
            settings.difficulty = m.difficulty;
            (settings.last_mod, settings.team, settings.bots, settings.friendly_fire) = (m.mods[m.mod_index].clone(), m.team, m.bots, m.friendly_fire);
            let battle = (m.page == Page::Campaign).then(|| crate::campaign::battle(&l.name)).flatten();
            commands.insert_resource(crate::campaign::Playing::new(battle, m.side()));
        } else {
            commands.remove_resource::<crate::campaign::Playing>();
            settings.bot_skill = m.bot_skill;
            (settings.last_mod, settings.last_level, settings.last_mode, settings.team, settings.bots, settings.friendly_fire) = (m.mods[m.mod_index].clone(), l.name.clone(), mode.into(), m.team, m.bots, m.friendly_fire);
        }
        commands.insert_resource(Chosen { mod_name: m.mods[m.mod_index].clone(), level: l.name.clone(), mode: mode.into(), team: m.side(), bots: m.bots as usize, friendly_fire: m.friendly_fire, difficulty: m.single().then_some(m.difficulty), bot_skill: (!m.single()).then_some(m.bot_skill), connect: None,
        });
    }
    settings.save();
    if m.in_game {
        commands.insert_resource(Teardown);
    }
    if let Some(world) = menu.preload.take() {
        let m = &*menu;
        let mode = m.chosen_mode();
        commands.insert_resource(Preloaded { mod_name: m.mods[m.mod_index].clone(), level: m.levels[m.level].name.clone(), mode: mode.into(), world: Some(world) });
    }
    for e in &roots {
        commands.entity(e).despawn();
    }
    ui.0 = 1.0;
    commands.remove_resource::<Menu>();
}

/// A frame's piece of [`PRELOAD`]: the level read (at once: a second or two), then its bots' ground made for four times
/// what the rest of the last frame took (`frame`, s, the whole of it), between 30 ms and 1 s: most of the time goes to the
/// load wherever the frames are slow to draw (25 ms a frame left headless Chrome's software drawing 95 % of it, the ground
/// 11 % made in two minutes), and the page answers within a second or so. Whether all is ready.
fn preload(menu: &mut Menu, fill: &mut Query<&mut Node, With<LoadFill>>, frame: f32) -> bool {
    // (of the bar, the share that is reading the level: in headless Chrome Omaha read in 1.5 s, its bots' ground in 17)
    const READ: f32 = 0.1;
    let Some(world) = &menu.preload else {
        let l = &menu.levels[menu.level];
        let mode = menu.chosen_mode();
        let started = bevy::platform::time::Instant::now();
        match bytefield_sim::World::load(&menu.game, &menu.mods[menu.mod_index], &l.name, mode) {
            Ok(w) => {
                info!("level {}: read in {:.1} s", l.name, started.elapsed().as_secs_f32());
                menu.preload = Some(Box::new(w));
                menu.preload_since = Some((bevy::platform::time::Instant::now(), 0));
            }
            // (`launch` reads it again, and says why)
            Err(_) => menu.preload_failed = true,
        }
        for mut f in fill.iter_mut() {
            f.width = Val::Px(256.0 * READ);
        }
        return menu.preload_failed;
    };
    let budget = (4.0 * (frame - menu.preload_work).max(0.0)).clamp(0.03, 1.0);
    let started = bevy::platform::time::Instant::now();
    let done = if menu.bots == 0 { 1.0 } else { world.prepare_bots(std::time::Duration::from_secs_f32(budget)) };
    menu.preload_work = started.elapsed().as_secs_f32();
    // (every 5 s, and once made: what a slow load spends its time on)
    if let Some((since, said)) = &mut menu.preload_since {
        let t = since.elapsed().as_secs_f32();
        if done >= 1.0 {
            info!("bots' ground: made in {t:.1} s");
        } else if t as u32 >= *said + 5 {
            *said = t as u32;
            info!("bots' ground: {:.0} % in {t:.0} s (a frame {:.0} ms, {:.0} of them the load)", done * 100.0, frame * 1e3, menu.preload_work * 1e3);
        }
    }
    for mut f in fill.iter_mut() {
        f.width = Val::Px(256.0 * (READ + (1.0 - READ) * done));
    }
    done >= 1.0
}

#[cfg(test)]
mod data_tests {
    use super::*;

    #[test]
    fn the_menu_of_bf1942() {
        bytefield_testdata::require!(Base, Xpack1, Dc);
        // the menu lists every mod under Mods/: only the available layers' (a reference mod may be on another disk)
        let game = bytefield_testdata::install_view().unwrap();
        let m = Menu::new(game, "bf1942", Page::CreateGame, None, &Settings::default()).unwrap();
        assert!(m.mods.iter().any(|x| x == "XPack1"));
        let names: Vec<&str> = m.levels.iter().map(|l| l.name.as_str()).collect();
        assert!(names.len() >= 16 && names.contains(&"El_Alamein") && names.iter().any(|n| n.eq_ignore_ascii_case("Berlin")), "{names:?}");
        assert_eq!(m.levels[m.level].name, "El_Alamein");
        assert!(m.vfs.exists("menu/Texture/Menu/knapp_n.dds"));
        assert_eq!(text(&m.lexicon, "MENU_CREATE_GAME"), "CREAR PARTIDA");
        // a mod's lexicon lacks some keys: bf1942's has them
        let dc = Menu::new(m.game.clone(), "DC_Final", Page::CreateGame, None, &Settings::default()).unwrap();
        assert_eq!(text(&dc.lexicon, "MAPVOTE_MOD"), "Mod");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_follows_the_picked_level() {
        // (17 rows from the third: rows 3 to 19 are in sight, and leave it where it is)
        assert_eq!([3, 10, 19].map(|at| scroll_to(3, at, 17)), [3, 3, 3]);
        assert_eq!(scroll_to(3, 2, 17), 2, "one up over the top");
        assert_eq!(scroll_to(3, 20, 17), 4, "one down past the foot");
        // (scrolled away with the wheel, it comes back to the picked one)
        assert_eq!(scroll_to(0, 30, 17), 14);
        assert_eq!(scroll_to(12, 0, 17), 0);
    }

    #[test]
    fn a_typed_folder_and_its_end() {
        if let Some(home) = std::env::var_os("HOME") {
            assert_eq!(typed_path(" ~/packs/hd "), PathBuf::from(&home).join("packs/hd"));
            assert_eq!(typed_path("~"), PathBuf::from(&home));
        }
        assert_eq!(typed_path("~other/x"), PathBuf::from("~other/x"));
        assert_eq!(tail("/a/b", 16), "/a/b");
        assert_eq!(tail("/srv/games/packs/hd", 9), "…packs/hd");
    }
}
