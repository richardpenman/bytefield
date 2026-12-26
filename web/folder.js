// The player's own Battlefield 1942 folder, chosen on the page (`<input type=file webkitdirectory>`): which of its files
// the game gets, and where. Read on the player's machine only: nothing is uploaded.

// Not the game's data: the original's programs and its logs.
const SKIP = [/\/logs\//i, /\.(exe|dll|sys)$/i];
// Left in the folder and read a part at a time, as the game asks: the archives, the movies and the music (900 MB).
const LARGE = /\.(rfa|bik)$/i;

/// From the files of a chosen folder (each with its `webkitRelativePath`, `Battlefield 1942/Mods/bf1942/...`), those the
/// game reads, at their path under the install (`Mods/bf1942/...`, and the start's movies): the folder chosen may be the
/// install, its `Mods`, or a folder above the install. `null` when no file is under a `Mods/<mod>/`.
export function gameFiles(files) {
  const all = [...files].map((file) => ({ file, parts: (file.webkitRelativePath || file.name).split('/') }));
  const depth = (parts) => parts.findIndex((p) => p.toLowerCase() === 'mods');
  const first = all.map((f) => f.parts).filter((p) => depth(p) >= 0 && p.length - depth(p) >= 3).sort((a, b) => depth(a) - depth(b))[0];
  if (!first) return null;
  const install = first.slice(0, depth(first)).join('/');
  const out = [];
  for (const { file, parts } of all) {
    const path = parts.slice(depth(first)).join('/');
    const at = parts.slice(0, depth(first)).join('/');
    const mod = /^mods\/[^/]+\/./i.test(path), movie = /^movies\/[^/]+\.bik$/i.test(path);
    if (at === install && (mod || movie) && !SKIP.some((r) => r.test('/' + path))) out.push({ path, file });
  }
  return out;
}

/// The mods among the files (`Mods/<mod>/init.con`), bf1942 first.
export function modsIn(chosen) {
  const mods = new Set(chosen.filter((c) => /^mods\/[^/]+\/init\.con$/i.test(c.path)).map((c) => c.path.split('/')[1]));
  return [...mods].sort((a, b) => (b.toLowerCase() === 'bf1942') - (a.toLowerCase() === 'bf1942') || a.localeCompare(b));
}

/// A part of a chosen file, read while the caller waits: the game asks in the middle of its work and cannot come back
/// later. (A request to the file itself, by an address of the browser's own, is the one read that a page can wait for;
/// bytes come as the text's characters, which such a request allows.)
export function readPart(file, from, length) {
  const url = URL.createObjectURL(file.slice(from, from + length));
  try {
    const r = new XMLHttpRequest();
    r.open('GET', url, false);
    r.overrideMimeType('text/plain; charset=x-user-defined');
    r.send();
    const text = r.responseText, out = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i);
    return out;
  } finally {
    URL.revokeObjectURL(url);
  }
}

/// Whether [`readPart`] works in this browser: the same bytes as the usual way.
async function partsWork(file) {
  try {
    const from = Math.floor(file.size / 2), n = Math.min(4096, file.size - from);
    const want = new Uint8Array(await file.slice(from, from + n).arrayBuffer()), got = readPart(file, from, n);
    return got.length === n && want.every((b, i) => b === got[i]);
  } catch {
    return false;
  }
}

/// The chosen files as the game takes them: a Map of `/game/<path>` to the bytes, or for the large ones to the size, their
/// parts then read with `read(path, from, length)`. In a browser that cannot, all are read here. `progress(done, total)`
/// after each file read, in bytes.
export async function openAll(chosen, progress = () => {}) {
  const large = new Map(chosen.filter((c) => LARGE.test(c.path)).map((c) => ['/game/' + c.path, c.file]));
  const parts = large.size > 0 && await partsWork([...large.values()].reduce((a, b) => (a.size > b.size ? a : b)));
  if (!parts) large.clear();
  const small = chosen.filter((c) => !large.has('/game/' + c.path));
  const total = small.reduce((n, c) => n + c.file.size, 0);
  const files = new Map([...large].map(([path, file]) => [path, file.size]));
  let done = 0;
  for (const { path, file } of small) {
    files.set('/game/' + path, new Uint8Array(await file.arrayBuffer()));
    done += file.size;
    progress(done, total);
  }
  return { files, read: (path, from, length) => readPart(large.get(path), from, length) };
}
