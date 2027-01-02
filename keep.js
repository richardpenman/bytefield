// What the game writes for the player's next visit (settings, keys, and each level's ground for the bots, which takes
// seconds to make): kept in this browser's IndexedDB, by the path the game gives it. Nothing leaves the browser.

function open() {
  return new Promise((resolve, reject) => {
    const r = indexedDB.open('bytefield', 1);
    r.onupgradeneeded = () => r.result.createObjectStore('files');
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
}

/// Every file kept, as [path, bytes]; none when the browser gives no storage (a private window).
export async function kept() {
  try {
    const store = (await open()).transaction('files').objectStore('files');
    const all = (r) => new Promise((resolve, reject) => { r.onsuccess = () => resolve(r.result); r.onerror = () => reject(r.error); });
    const [paths, files] = await Promise.all([all(store.getAllKeys()), all(store.getAll())]);
    return paths.map((p, i) => [p, files[i]]);
  } catch (e) {
    console.warn('Bytefield: nothing kept from earlier visits:', e);
    return [];
  }
}

/// Keeps a file (a Uint8Array) under its path, over the one there was.
export async function keep(path, bytes) {
  try {
    const t = (await open()).transaction('files', 'readwrite');
    t.objectStore('files').put(bytes, path);
    t.onerror = t.onabort = () => console.warn('Bytefield: not kept:', path, t.error);
  } catch (e) {
    console.warn('Bytefield: not kept:', path, e);
  }
}
