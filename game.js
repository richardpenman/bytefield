// The player's game files, kept in this browser (its IndexedDB, on the player's own disk) so that the folder is chosen only
// once. Nothing leaves the browser. They are kept as files, not read into memory: a large one is still read a part at a
// time (readPart in folder.js).

function open() {
  return new Promise((resolve, reject) => {
    const r = indexedDB.open('bytefield-game', 1);
    r.onupgradeneeded = () => { r.result.createObjectStore('files'); r.result.createObjectStore('state'); };
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
}

const got = (r) => new Promise((resolve, reject) => { r.onsuccess = () => resolve(r.result); r.onerror = () => reject(r.error); });

/// One change, over when it is on the disk.
function change(db, act) {
  return new Promise((resolve, reject) => {
    const t = db.transaction(['files', 'state'], 'readwrite');
    t.oncomplete = () => resolve();
    t.onerror = t.onabort = () => reject(t.error);
    act(t.objectStore('files'), t.objectStore('state'));
  });
}

async function all(db) {
  const store = db.transaction('files').objectStore('files');
  const [paths, files] = await Promise.all([got(store.getAllKeys()), got(store.getAll())]);
  return paths.map((path, i) => ({ path, file: files[i] }));
}

/// The files kept on an earlier visit, as `gameFiles` (folder.js) gives them; null when there are none, or not all.
export async function savedGame() {
  try {
    const db = await open();
    const whole = await got(db.transaction('state').objectStore('state').get('whole'));
    if (!whole) return null;
    const files = await all(db);
    return files.length === whole.files && files.reduce((n, c) => n + c.file.size, 0) === whole.bytes ? files : null;
  } catch (e) {
    console.warn('Bytefield: the game files kept cannot be read:', e);
    return null;
  }
}

/// Keeps the chosen files, over the ones there were; those already there and the same are left. Until the last one is in,
/// they do not count (`whole`): a page closed half way asks for the folder again, and goes on from there.
export async function saveGame(chosen) {
  const bytes = chosen.reduce((n, c) => n + c.file.size, 0), t0 = performance.now();
  try {
    // (asked for, so that the browser does not drop them when the disk fills; it may say no, and they are kept all the same)
    const lasting = await navigator.storage?.persist?.().catch(() => false);
    const db = await open();
    const had = new Map((await all(db)).map((c) => [c.path, c.file])), want = new Set(chosen.map((c) => c.path));
    await change(db, (files, state) => { state.delete('whole'); for (const p of had.keys()) if (!want.has(p)) files.delete(p); });
    let written = 0;
    for (const { path, file } of chosen) {
      const old = had.get(path);
      if (old && old.size === file.size && old.lastModified === file.lastModified) continue;
      await change(db, (files) => files.put(file, path));
      written++;
    }
    await change(db, (_, state) => state.put({ files: chosen.length, bytes }, 'whole'));
    console.log(`Bytefield: game files kept for the next visit: ${chosen.length}, ${Math.round(bytes / 1048576)} MB (${written} written in ${((performance.now() - t0) / 1000).toFixed(1)} s, lasting: ${!!lasting})`);
  } catch (e) {
    // (no room, or a private window: what got in is of no use)
    console.warn('Bytefield: game files not kept, the folder is asked for next time:', e);
    await forgetGame();
  }
}

/// Drops the files kept.
export async function forgetGame() {
  try { await change(await open(), (files, state) => { state.clear(); files.clear(); }); }
  catch (e) { console.warn('Bytefield: the game files kept were not dropped:', e); }
}
