// The player's own Battlefield 1942 folder, chosen on the page (`<input type=file webkitdirectory>`): which of its files
// the game gets, and where. Read on the player's machine only: nothing is uploaded.

// Not needed to play, and large: the movies (the game plays none in a browser), the music, the original's programs and
// its logs; the sound archives unless asked for (about 220 MB of the base game's 900).
const SKIP = [/\/(movies|music|logs)\//i, /\.(exe|dll|sys)$/i];
const SOUND = /\/archives\/sound(_\d+)?\.rfa$/i;

/// From the files of a chosen folder (each with its `webkitRelativePath`, `Battlefield 1942/Mods/bf1942/...`), those the
/// game reads, at their path under the install (`Mods/bf1942/...`): the folder chosen may be the install, its `Mods`, or
/// a folder above the install. `{ sound }` keeps the sound archives. `null` when no file is under a `Mods/<mod>/`.
export function gameFiles(files, { sound = false } = {}) {
  const out = [];
  for (const file of files) {
    const parts = (file.webkitRelativePath || file.name).split('/');
    const at = parts.findIndex((p) => p.toLowerCase() === 'mods');
    if (at < 0 || parts.length - at < 3) continue;
    const path = parts.slice(at).join('/');
    if (SKIP.some((r) => r.test('/' + path)) || (!sound && SOUND.test('/' + path))) continue;
    out.push({ path, file });
  }
  return out.length ? out : null;
}

/// The mods among the files (`Mods/<mod>/init.con`), bf1942 first.
export function modsIn(chosen) {
  const mods = new Set(chosen.filter((c) => /^mods\/[^/]+\/init\.con$/i.test(c.path)).map((c) => c.path.split('/')[1]));
  return [...mods].sort((a, b) => (b.toLowerCase() === 'bf1942') - (a.toLowerCase() === 'bf1942') || a.localeCompare(b));
}

/// Reads the chosen files into a Map of `/game/<path>` to bytes, as the game takes them; `progress(done, total)` after
/// each, in bytes.
export async function readAll(chosen, progress = () => {}) {
  const total = chosen.reduce((n, c) => n + c.file.size, 0);
  const files = new Map();
  let done = 0;
  for (const { path, file } of chosen) {
    files.set('/game/' + path, new Uint8Array(await file.arrayBuffer()));
    done += file.size;
    progress(done, total);
  }
  return files;
}
