// The mouse in the game's hands (the browser's pointer lock). A browser gives it only shortly after a click or a key, so
// the game's own request, made as a soldier spawns, may be refused, and the browser takes it back by itself at Esc or when
// the window is left. The game says whether it wants it (crates/client/src/page_mouse.rs) and the page sees to the rest.

export function watchMouse(canvas, hint) {
  const mouse = { wanted: false, lost: false };
  globalThis.bytefieldMouse = mouse;
  const has = () => document.pointerLockElement === canvas;
  const take = () => {
    if (!mouse.wanted || has()) return;
    // (refused in the second after Esc: the next click or key asks again)
    try { canvas.requestPointerLock()?.catch?.(() => {}); } catch {}
  };
  let had = false, escape = -1e9, lostAt = -1e9;
  addEventListener('pointerdown', take, true);
  addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') { if (!e.repeat) take(); return; }
    escape = performance.now();
    // (a browser that gives the page the same Esc that freed the mouse: the game has it already, by `lost`)
    if (escape - lostAt < 300) e.stopImmediatePropagation();
  }, true);
  document.addEventListener('pointerlockchange', () => {
    // Freed by the browser and not by the game: for the game, the Esc that the browser kept for itself.
    if (had && !has() && mouse.wanted && performance.now() - escape > 300) { mouse.lost = true; lostAt = performance.now(); }
    had = has();
  });
  // (said only once it lasts: the game's own request takes a moment)
  let since = null;
  setInterval(() => {
    since = mouse.wanted && !has() ? since ?? performance.now() : null;
    hint.hidden = since === null || performance.now() - since < 700;
  }, 200);
}
