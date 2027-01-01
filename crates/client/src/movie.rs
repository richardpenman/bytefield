//! The Bink movies and music: the start's movies (`Game/Startup.con`:
//! `renderer.playBink <file> <seconds>`, EA, Dice, Intro and Legal; any key or mouse button goes past them all,
//! to the menu) and the menu's music (`Game.setMenuMusicFilename` of the mod's `init.con`).
//!
//! Bink is decoded by `bytefield_bink`, each frame when its time comes and the sound by the mixer as it plays (`sound::Song`).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use bytefield_bink::{Bink, Video};

use crate::sound::{Song, Sounds};

/// `rel` (as the game's files name it, any case) in the mod's folder, then bf1942's (the mod
/// paths), then the game's (the start's movies are there).
// (The menu's background is not looked up here: only in the mod's own folder, `background`.)
pub fn resolve(game: &Path, mod_name: &str, rel: &str) -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = vec![game.join("Mods").join(mod_name)];
    if !mod_name.eq_ignore_ascii_case("bf1942") {
        roots.push(game.join("Mods").join("bf1942"));
    }
    roots.push(game.to_path_buf());
    roots.iter().find_map(|r| find_nocase(r, rel))
}

/// A `Game.set*MusicFilename` (`music/x.bik`): only in the mod's own folder. The original does not fall back to bf1942
/// (measured with `+file`: DC_Final without `Music/` tries `mods/DC_Final/music/slaughter4.{BIK,DDS,RCM,TGA}`
/// and nothing else; it opens every music file of `init.con` this way at the start). Level 1.
pub fn music_file(game: &Path, mod_name: &str, rel: &str) -> Option<PathBuf> {
    find_nocase(&game.join("Mods").join(mod_name), rel)
}

/// The menu's background: only the mod's own `Movies/background.bik`. The original does not fall back to bf1942 or to another
/// mod: without it, plain grey.
pub fn background(game: &Path, mod_name: &str) -> Option<PathBuf> {
    find_nocase(&game.join("Mods").join(mod_name), "Movies/background.bik")
}

fn find_nocase(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut at = root.to_path_buf();
    for part in rel.split(['/', '\\']).filter(|p| !p.is_empty()) {
        at = bytefield_vfs::fs::read_dir(&at).ok()?.into_iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(part)))?;
    }
    (!bytefield_vfs::fs::is_dir(&at)).then_some(at)
}

/// A movie's picture: its file, and the frame of now, decoded when its time comes by the clock (a slow window skips showing
/// some, it does not slow the movie).
struct Picture {
    file: Bink<bytefield_vfs::fs::File>,
    video: Video,
    looping: bool,
    /// when frame 0 of this round was due, and the next frame to decode
    started: Option<f64>,
    next: usize,
    over: bool,
}

/// How far behind the clock a movie catches up, in seconds: past it (the window was held, a browser's page was hidden)
/// it goes on from where it was.
const CATCH_UP: f64 = 1.0;

impl Picture {
    /// `looping`: over and over, never ending. `None`: it does not open.
    fn open(path: &Path, looping: bool) -> Option<Picture> {
        let file = bytefield_vfs::fs::open(path).and_then(Bink::open).inspect_err(|e| warn!("{}: {e}", path.display())).ok()?;
        let video = Video::new(&file.header);
        Some(Picture { file, video, looping, started: None, next: 0, over: false })
    }

    fn size(&self) -> (u32, u32) {
        (self.file.header.width, self.file.header.height)
    }

    /// The picture for `now` (seconds of any clock), if it is another than the last one given.
    fn frame(&mut self, now: f64) -> Option<Vec<u8>> {
        let (n, fps) = (self.file.frames(), self.file.header.fps());
        let started = self.started.get_or_insert(now);
        *started = started.max(now - self.next as f64 / fps - CATCH_UP);
        let mut new = false;
        while !self.over && now >= *started + self.next as f64 / fps {
            if self.next == n {
                if !self.looping || n == 0 {
                    self.over = true;
                    break;
                }
                *started += n as f64 / fps;
                self.next = 0;
            }
            let decoded = self.file.packet(self.next).and_then(|p| self.video.decode(p.picture()));
            if let Err(e) = decoded {
                // (a broken frame: the last one stays)
                debug!("movie: frame {}: {e}", self.next);
            }
            self.next += 1;
            new = true;
        }
        new.then(|| {
            let mut f = Vec::new();
            self.video.rgba(&mut f);
            f
        })
    }
}

/// The movie on screen.
struct Showing {
    picture: Option<Picture>,
    image: Handle<Image>,
    root: Entity,
    voice: Option<u64>,
    started: f32,
    shown: u64,
}

/// The movies still to play, in order, and the one playing.
#[derive(Resource, Default)]
pub struct Movies {
    queue: VecDeque<PathBuf>,
    now: Option<Showing>,
    settling: Settling,
}

/// A browser prepares what draws the menu (its pipelines) while the first frames wait for it, seconds in all: a movie or
/// the menu's music begun meanwhile stopped, and went on. Until the frames come steadily, "Loading…" over it all and
/// nothing starts. (On the desktop it is done in the background.)
#[derive(Default)]
struct Settling {
    cover: Option<Entity>,
    steady: u32,
    waited: f32,
    over: bool,
}

impl Settling {
    /// A frame that took `frame` seconds: whether to start. A slow computer's frames are never quick: not for longer than 10 s.
    fn done(&mut self, frame: f32) -> bool {
        self.steady = if frame < 0.1 { self.steady + 1 } else { 0 };
        self.waited += frame;
        self.over |= self.steady >= 15 || self.waited >= 10.0;
        self.over
    }
}

impl Movies {
    /// The start's movies of `Game/Startup.con` (the vfs's), the files where the game has them. (Its seconds, how long
    /// each must play before it can be skipped, are not followed: a player who presses something wants the menu.)
    pub fn start(vfs: &bytefield_vfs::Vfs, game: &Path, mod_name: &str) -> Movies {
        let text = ["bf1942/game/startup.con", "Bf1942/Game/Startup.con"].iter().find_map(|p| vfs.read(p).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let queue = text
            .lines()
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                if !w.next()?.eq_ignore_ascii_case("renderer.playBink") {
                    return None;
                }
                let file = w.next()?.trim_matches('"');
                resolve(game, mod_name, file)
            })
            .collect();
        Movies { queue, ..default() }
    }

    /// Without the first `n`.
    pub fn skip(&mut self, n: usize) {
        self.queue.drain(..n.min(self.queue.len()));
    }
}

/// The menu's music, looping while the menu is up and no movie plays.
/// TODO: the original's profiles also bring `game.setMenuMusicVolume 50`, which the loading music does not follow (recorded at master
/// 100 it sounds as its file); whether the menu's does is not measured: record the original's menu
/// (`MENU_MUSIC=100` against 50) and compare with its file.
#[derive(Resource, Default)]
pub struct MenuMusic {
    /// the mod's `setMenuMusicFilename`, found
    pub file: Option<PathBuf>,
    /// the mod's `setDebriefingMusicFilename`, and whether it is the one to play
    debriefing: Option<PathBuf>,
    after: bool,
    /// whose it is (another mod activated in the menu brings its own)
    mod_name: String,
    /// it does not open, or broke off
    broken: bool,
    voice: Option<u64>,
}

impl MenuMusic {
    pub fn for_mod(game: &Path, mod_name: &str) -> MenuMusic {
        let init = bytefield_vfs::fs::read(game.join("Mods").join(mod_name).join("init.con")).ok();
        let init = init.as_ref().map_or_else(Default::default, |t| String::from_utf8_lossy(t));
        let file = |command: &str| {
            let named = init.lines().find_map(|l| {
                let mut w = l.split_whitespace();
                w.next()?.eq_ignore_ascii_case(command).then(|| w.next().map(|f| f.trim_matches('"').to_string()))?
            });
            named.and_then(|f| music_file(game, mod_name, &f))
        };
        MenuMusic { file: file("Game.setMenuMusicFilename"), debriefing: file("Game.setDebriefingMusicFilename"), mod_name: mod_name.to_string(), ..default() }
    }
}

pub struct MoviePlugin;

impl Plugin for MoviePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuMusic>().init_resource::<LoadMusic>().init_resource::<Backdrop>().add_systems(Update, ((play.run_if(resource_exists::<Movies>), music, backdrop).chain(), play_textures, load_music));
    }
}

/// The game and mod of the round, for the textures that name a movie (set before it loads).
static GAME: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

pub fn set_game(game: &Path, mod_name: &str) {
    *GAME.lock().unwrap() = Some((game.to_path_buf(), mod_name.to_string()));
}

/// A movie on a mesh: all its frames, decoded once, looping at its rate.
struct Looping {
    path: PathBuf,
    image: Handle<Image>,
    frames: Vec<Vec<u8>>,
    fps: f64,
    shown: usize,
}

static TEXTURES: Mutex<Vec<Looping>> = Mutex::new(Vec::new());

/// The longest side and the bytes a movie texture keeps (the rest of its frames are dropped: a
/// shorter loop). GC's are 128–256 px and 6–84 frames but for two 720×480 holograms.
const TEXTURE_SIDE: u32 = 256;
const TEXTURE_BYTES: usize = 32 << 20;

/// A texture that names a Bink movie, from the game's folder (GC: `texture "Mods\GCMOD\Movies\PodRacerCockpit"`,
/// the pod's screen; R2's projector, the TIE's HUD): its frames on a loop at the movie's rate, without
/// sound.
pub fn texture(name: &str, images: &mut Assets<Image>) -> Option<Handle<Image>> {
    let (game, mod_name) = GAME.lock().unwrap().clone()?;
    let rel = if name.to_ascii_lowercase().ends_with(".bik") { name.to_string() } else { format!("{name}.bik") };
    let path = resolve(&game, &mod_name, &rel)?;
    let mut all = TEXTURES.lock().unwrap();
    if let Some(l) = all.iter().find(|l| l.path == path) {
        return Some(l.image.clone());
    }
    let mut file = bytefield_vfs::fs::open(&path).and_then(Bink::open).inspect_err(|e| warn!("{}: {e}", path.display())).ok()?;
    let mut video = Video::new(&file.header);
    let (from, fps) = ((file.header.width as usize, file.header.height as usize), file.header.fps());
    let k = (TEXTURE_SIDE as f64 / from.0.max(from.1) as f64).min(1.0);
    let (w, h) = (((from.0 as f64 * k) as u32).max(1), ((from.1 as f64 * k) as u32).max(1));
    let n = (w * h * 4) as usize;
    let mut whole = Vec::new();
    let mut frames: Vec<Vec<u8>> = Vec::new();
    for i in 0..file.frames().min((TEXTURE_BYTES / n).max(1)) {
        file.packet(i).and_then(|p| video.decode(p.picture())).inspect_err(|e| debug!("{}: frame {i}: {e}", path.display())).ok()?;
        video.rgba(&mut whole);
        frames.push(smaller(&whole, from, (w as usize, h as usize)));
    }
    let mut image = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, frames.first()?.clone(), TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
    image.sampler = crate::assets::repeat_sampler();
    let image = images.add(image);
    all.push(Looping { path, image: image.clone(), frames, fps, shown: 0 });
    Some(image)
}

fn play_textures(mut images: ResMut<Assets<Image>>, time: Res<Time>) {
    let t = time.elapsed_secs_f64();
    for l in TEXTURES.lock().unwrap().iter_mut() {
        let i = (t * l.fps) as usize % l.frames.len();
        if i != l.shown
            && let Some(mut img) = images.get_mut(&l.image)
        {
            img.data = Some(l.frames[i].clone());
            l.shown = i;
        }
    }
}

/// An RGBA picture made smaller: each new pixel is the mean of those it covers.
fn smaller(p: &[u8], (w, h): (usize, usize), (tw, th): (usize, usize)) -> Vec<u8> {
    if (w, h) == (tw, th) {
        return p.to_vec();
    }
    let mut out = Vec::with_capacity(tw * th * 4);
    for y in 0..th {
        let ys = y * h / th..((y + 1) * h / th).max(y * h / th + 1);
        for x in 0..tw {
            let xs = x * w / tw..((x + 1) * w / tw).max(x * w / tw + 1);
            let mut sum = [0u32; 4];
            for l in ys.clone() {
                for q in p[(l * w + xs.start) * 4..(l * w + xs.end) * 4].chunks_exact(4) {
                    for (s, v) in sum.iter_mut().zip(q) {
                        *s += *v as u32;
                    }
                }
            }
            let n = (ys.len() * xs.len()) as u32;
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    out
}

/// Plays the start's movies one after another; any key or mouse button ends them all.
pub fn play(mut commands: Commands, mut movies: ResMut<Movies>, mut images: ResMut<Assets<Image>>, sounds: Option<Res<Sounds>>, time: Res<Time<Real>>, keys: Res<ButtonInput<KeyCode>>, mouse: Res<ButtonInput<MouseButton>>) {
    let now = time.elapsed_secs();
    let skip = keys.get_just_pressed().next().is_some() || mouse.get_just_pressed().next().is_some();
    if skip {
        movies.queue.clear();
    }
    if cfg!(target_arch = "wasm32") && !movies.settling.over {
        // (a press here skips the movies, not the wait: the menu would only stand still in its place)
        if !movies.settling.done(time.delta_secs()) {
            if movies.settling.cover.is_none() {
                let text = crate::lang::ours("PAGE_LOADING").unwrap_or_default();
                let cover = commands
                    .spawn((Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, BackgroundColor(Color::BLACK), GlobalZIndex(1000)))
                    .with_child((Text::new(text), TextFont { font_size: FontSize::Px(14.0), ..default() }, TextColor(Color::srgb(0.8, 0.8, 0.8))))
                    .id();
                movies.settling.cover = Some(cover);
            }
            return;
        }
        info!("the frames are steady after {:.1} s", movies.settling.waited);
    }
    if let Some(cover) = movies.settling.cover.take() {
        commands.entity(cover).despawn();
    }
    if let Some(s) = movies.now.as_mut() {
        let t = now - s.started;
        let mut over = true;
        if let Some(p) = s.picture.as_mut() {
            if let (Some(f), Some(mut img)) = (p.frame(now as f64), images.get_mut(&s.image)) {
                img.data = Some(f);
                s.shown += 1;
                if s.shown == 1 {
                    debug!("movie: first frame at {t:.2} s");
                }
            }
            over = p.over;
        }
        if over || skip {
            let s = movies.now.take().unwrap();
            debug!("movie over at {t:.1} s, {} frames", s.shown);
            if let (Some(v), Some(snd)) = (s.voice, sounds.as_ref()) {
                snd.mixer.lock().unwrap().stop(v, true);
            }
            commands.entity(s.root).despawn();
        } else {
            return;
        }
    }
    let Some(path) = movies.queue.pop_front() else {
        commands.remove_resource::<Movies>();
        return;
    };
    let picture = Picture::open(&path, false);
    let voice = Song::open(&path, false).zip(sounds.as_ref()).map(|(s, snd)| snd.mixer.lock().unwrap().play_music(s));
    let (w, h) = picture.as_ref().map_or((4, 4), Picture::size);
    let image = images.add(Image::new_fill(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, &[0, 0, 0, 255], TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default()));
    // the whole window black, the picture in it at its shape, over the menu
    let root = commands
        .spawn((Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, BackgroundColor(Color::BLACK), GlobalZIndex(1000)))
        .with_child((Node { height: Val::Vh(100.0), width: Val::Vh(100.0 * w as f32 / h as f32), max_width: Val::Vw(100.0), ..default() }, ImageNode::new(image.clone())))
        .id();
    info!("movie: {} ({}x{})", path.display(), w, h);
    movies.now = Some(Showing { picture, image, root, voice, started: now, shown: 0 });
}

/// The mod's music for a level loading (`Game.setLoadMusicFilename`), as [`MenuMusic`]'s. It goes on through the briefing until READY: level 3, nobody has heard the original.
#[derive(Resource, Default)]
pub struct LoadMusic {
    /// the mod it was looked for, and its file
    file: Option<(String, Option<PathBuf>)>,
    /// it does not open, or broke off
    broken: bool,
    voice: Option<u64>,
}

fn load_music(mut m: ResMut<LoadMusic>, menu: Option<Res<crate::menu::Menu>>, chosen: Option<Res<crate::menu::Chosen>>, round: Option<Res<crate::menu::Round>>, game: Option<Res<crate::play::Game>>, briefing: Res<crate::briefing::Briefing>, sounds: Option<Res<Sounds>>) {
    let Some(snd) = sounds else { return };
    let wanted = menu.as_ref().is_some_and(|m| m.is_loading()) || chosen.is_some() || (game.is_some() && briefing.up);
    let playing = m.voice.is_some_and(|v| snd.mixer.lock().unwrap().playing(v));
    // (a loop that is over broke off: not again)
    m.broken |= m.voice.is_some() && !playing;
    if wanted && !playing {
        // (the mod of the menu, of what was chosen or of the round; a join does not know it until it is on the server)
        let mod_name = chosen.map(|c| c.mod_name.clone()).filter(|n| !n.is_empty()).or_else(|| menu.as_ref().map(|m| m.mod_name().to_string())).or_else(|| round.as_ref().map(|r| r.mod_name.clone())).unwrap_or_default();
        let game_dir = menu.as_ref().map(|m| m.game().to_path_buf()).or_else(|| round.map(|r| r.game.clone()));
        if m.file.as_ref().is_none_or(|(n, _)| *n != mod_name) {
            let file = game_dir.and_then(|g| {
                let text = bytefield_vfs::fs::read(g.join("Mods").join(&mod_name).join("init.con")).ok()?;
                let text = String::from_utf8_lossy(&text);
                let f = text.lines().find_map(|l| {
                    let mut w = l.split_whitespace();
                    w.next()?.eq_ignore_ascii_case("Game.setLoadMusicFilename").then(|| w.next().map(|f| f.trim_matches('"').to_string()))?
                })?;
                music_file(&g, &mod_name, &f)
            });
            (m.file, m.broken) = (Some((mod_name, file)), false);
        }
        if !m.broken
            && let Some(f) = m.file.as_ref().and_then(|(_, f)| f.clone())
        {
            m.voice = start(&f, &snd);
            m.broken = m.voice.is_none();
        }
    } else if !wanted && let Some(v) = m.voice.take() {
        snd.mixer.lock().unwrap().stop(v, true);
    }
}

/// Sets a song going, over and over.
fn start(file: &Path, sounds: &Sounds) -> Option<u64> {
    let song = Song::open(file, true)?;
    info!("music: {}", file.display());
    Some(sounds.mixer.lock().unwrap().play_music(song))
}

/// The menu's music: on while the menu is up (not over a round, not loading) and no movie plays.
fn music(mut m: ResMut<MenuMusic>, menu: Option<Res<crate::menu::Menu>>, movies: Option<Res<Movies>>, sounds: Option<Res<Sounds>>) {
    let Some(snd) = sounds else { return };
    if let Some(menu) = menu.as_ref().filter(|menu| !m.mod_name.is_empty() && !menu.mod_name().eq_ignore_ascii_case(&m.mod_name)) {
        // the menu is another mod's now: its music instead
        if let Some(v) = m.voice.take() {
            snd.mixer.lock().unwrap().stop(v, true);
        }
        *m = MenuMusic::for_mod(menu.game(), menu.mod_name());
    }
    // (the debriefing's own, where the mod has one)
    let after = m.debriefing.is_some() && menu.as_ref().is_some_and(|m| m.debriefing());
    if after != m.after {
        if let Some(v) = m.voice.take() {
            snd.mixer.lock().unwrap().stop(v, true);
        }
        (m.after, m.broken) = (after, false);
    }
    let wanted = menu.is_some_and(|m| !m.in_game && !m.is_loading()) && movies.is_none();
    let playing = m.voice.is_some_and(|v| snd.mixer.lock().unwrap().playing(v));
    // (a loop that is over broke off: not again)
    m.broken |= m.voice.is_some() && !playing;
    if wanted && !playing {
        if !m.broken
            && let Some(f) = if m.after { m.debriefing.clone() } else { m.file.clone() }
        {
            m.voice = start(&f, &snd);
            m.broken = m.voice.is_none();
        }
    } else if !wanted && let Some(v) = m.voice.take() {
        snd.mixer.lock().unwrap().stop(v, true);
    }
}

/// The menu's animated background (`Menu/Background`'s `BfBinkNode`, `Movies/background`: the static
/// `Menu/Background.tga` set going, 320×180 at 25 frames a second, 75,7 s), looping while the menu is up and no movie
/// plays; without the file the menu keeps the picture. Level 2: when the original shows it (`PlayBink`, set
/// by the original) is not read; we show it whenever the menu is.
#[derive(Resource, Default)]
pub struct Backdrop {
    picture: Option<Picture>,
    image: Option<Handle<Image>>,
    /// the file was looked for and is not there (or does not open)
    missing: bool,
    /// the mod has no `Movies/background.bik`: the original shows plain grey, not the still
    absent: bool,
    /// whose movie it is (another mod activated in the menu brings its own)
    mod_name: String,
}

impl Backdrop {
    /// The picture to show under the menu, while it plays.
    pub fn image(&self) -> Option<Handle<Image>> {
        self.picture.as_ref().and(self.image.clone())
    }

    /// The mod has no background movie: the menu goes plain grey (`MENU_NO_BACKGROUND`), as the original's.
    pub fn absent(&self) -> bool {
        self.absent
    }
}

fn backdrop(mut b: ResMut<Backdrop>, time: Res<Time<Real>>, mut menu: Option<ResMut<crate::menu::Menu>>, movies: Option<Res<Movies>>, mut images: ResMut<Assets<Image>>) {
    let wanted = menu.is_some() && movies.is_none();
    if !wanted {
        b.picture = None;
        return;
    }
    if menu.as_deref().is_some_and(|m| !m.mod_name().eq_ignore_ascii_case(&b.mod_name)) {
        // (dropping the picture stops its decoding)
        let m = menu.as_deref_mut().unwrap();
        *b = Backdrop { mod_name: m.mod_name().to_string(), ..default() };
        m.redraw();
    }
    if b.picture.is_none() && !b.missing {
        let m = menu.as_deref_mut().unwrap();
        let file = background(m.game(), m.mod_name());
        b.absent = file.is_none();
        let picture = file.and_then(|p| Picture::open(&p, true));
        let Some(p) = picture else {
            b.missing = true;
            if b.absent {
                m.redraw();
            }
            return;
        };
        let (w, h) = p.size();
        b.image = Some(images.add(Image::new_fill(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, &[0, 0, 0, 255], TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default())));
        b.picture = Some(p);
        m.redraw();
    }
    let frame = b.picture.as_mut().and_then(|p| p.frame(time.elapsed_secs_f64()));
    if let (Some(f), Some(h)) = (frame, b.image.clone())
        && let Some(mut img) = images.get_mut(&h)
    {
        img.data = Some(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_made_smaller_is_the_mean_of_its_parts() {
        let p: Vec<u8> = [[0, 10, 20, 255], [100, 10, 20, 255], [40, 0, 0, 255], [60, 0, 0, 255]].concat();
        assert_eq!(super::smaller(&p, (4, 1), (2, 1)), [50, 10, 20, 255, 50, 0, 0, 255]);
        assert_eq!(super::smaller(&p, (4, 1), (4, 1)), p);
    }

    /// The menu's background by the clock: a frame once, the last of those due, and over and over.
    #[test]
    fn a_movie_goes_by_the_clock() {
        let game = bytefield_testdata::require!(Base);
        let Some(path) = super::background(&game, "bf1942") else { return };
        let mut p = super::Picture::open(&path, true).unwrap();
        let (fps, n) = (p.file.header.fps(), p.file.frames());
        let first = p.frame(100.0).unwrap();
        assert_eq!(first.len(), p.size().0 as usize * p.size().1 as usize * 4);
        assert!(p.frame(100.0 + 0.5 / fps).is_none());
        assert!(p.frame(100.0 + 3.5 / fps).is_some() && p.next == 4);
        // held for long: it goes on, a second further, and not all it missed
        assert!(p.frame(500.0).is_some() && (4 + fps as usize..6 + fps as usize).contains(&p.next));
        // past the last frame: the first again
        p.next = n;
        p.started = Some(1000.0 - n as f64 / fps);
        assert!(p.frame(1000.0).unwrap() == first && p.next == 1 && !p.over);
    }

    #[test]
    fn the_start_waits_for_steady_frames() {
        let mut s = super::Settling::default();
        // quick ones, one long, then quick again
        assert!(!(0..14).any(|_| s.done(0.016)) && !s.done(1.5));
        assert!(!(0..14).any(|_| s.done(0.016)) && s.done(0.016) && s.done(2.0));
        // never quick: ten seconds
        let mut s = super::Settling::default();
        assert_eq!((1..100).find(|_| s.done(0.5)), Some(20));
    }

    /// Any key or mouse button, at any time: all the start's movies are over, not only the one on screen.
    #[test]
    fn a_press_goes_past_all_the_movies() {
        let game = bytefield_testdata::require!(Base);
        let Some(path) = super::background(&game, "bf1942") else { return };
        for button in [false, true] {
            let mut app = App::new();
            app.insert_resource(Movies { queue: [path.clone(), path.clone(), path.clone()].into(), ..default() });
            app.init_resource::<Assets<Image>>().init_resource::<Time<Real>>().init_resource::<ButtonInput<KeyCode>>().init_resource::<ButtonInput<MouseButton>>();
            app.add_systems(Update, super::play.run_if(resource_exists::<Movies>));
            app.update();
            app.update();
            assert!(app.world().resource::<Movies>().now.is_some() && app.world().resource::<Movies>().queue.len() == 2);
            if button {
                app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Right);
            } else {
                app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyA);
            }
            app.update();
            assert!(!app.world().contains_resource::<Movies>());
            assert_eq!(app.world_mut().query::<&ImageNode>().iter(app.world()).count(), 0);
        }
    }

    /// GC_Podrace's pod has a movie for a screen (`texture "Mods\GCMOD\Movies\PodRacerCockpit"`): a
    /// texture of its frames, the same one each time it is named.
    #[test]
    fn a_movie_is_a_texture() {
        let game = bytefield_testdata::game();
        if !game.join("Mods/GCMOD/Movies").is_dir() {
            return;
        }
        super::set_game(&game, "GCMOD");
        let mut images = bevy::asset::Assets::<bevy::image::Image>::default();
        let h = super::texture("Mods\\GCMOD\\Movies\\PodRacerCockpit", &mut images).unwrap();
        assert_eq!(images.get(&h).unwrap().size(), bevy::math::UVec2::new(256, 256));
        assert_eq!(super::texture("mods/gcmod/movies/podracercockpit.bik", &mut images), Some(h));
        assert!(super::TEXTURES.lock().unwrap().iter().any(|l| l.frames.len() == 13));
        assert!(super::texture("Mods\\GCMOD\\Movies\\Lightsaber", &mut images).is_none());
    }
}
