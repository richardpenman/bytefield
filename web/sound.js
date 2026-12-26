// The game's sound in the page: the game mixes it (crates/client/src/sound.rs) a little ahead, each of its frames, and it
// is queued here. Started from the player's click, as browsers ask.

export function startSound() {
  let ctx;
  try { ctx = new AudioContext({ latencyHint: 'interactive' }); } catch (e) { console.warn('Bytefield: no sound:', e); return; }
  // (a browser may still hold it until the next click or key)
  const wake = () => { if (ctx.state === 'suspended') ctx.resume().catch(() => {}); };
  for (const e of ['pointerdown', 'keydown']) addEventListener(e, wake, true);
  document.addEventListener('visibilitychange', () => { if (document.hidden) ctx.suspend(); else ctx.resume().catch(() => {}); });
  let end = 0, last = performance.now(), gap = 0.03, held = false;
  globalThis.bytefieldSound = {
    rate: ctx.sampleRate,
    // The frames to mix now: enough to last over the game's next frame, by the slowest of the last ones (which count less
    // and less), between 60 ms and 0.4 s ahead.
    want() {
      const t = performance.now(), dt = (t - last) / 1000;
      last = t;
      gap = Math.max(Math.min(dt, 0.2), gap * 0.98);
      held = ctx.state !== 'running';
      // (held: the sounds go by unheard, at their pace, rather than pile up)
      if (held) return Math.floor(Math.min(dt, 0.2) * ctx.sampleRate);
      const ahead = Math.min(Math.max(2 * gap, 0.06), 0.4);
      return Math.floor(Math.max(0, ctx.currentTime + ahead - Math.max(end, ctx.currentTime)) * ctx.sampleRate);
    },
    // Stereo frames, left and right in turn, to play after the last ones.
    push(samples) {
      if (held) return;
      const n = samples.length / 2, buffer = ctx.createBuffer(2, n, ctx.sampleRate);
      for (let c = 0; c < 2; c++) { const out = buffer.getChannelData(c); for (let i = 0; i < n; i++) out[i] = samples[2 * i + c]; }
      const node = ctx.createBufferSource();
      node.buffer = buffer;
      node.connect(ctx.destination);
      // (whole frames apart, so that no click comes between two)
      const at = Math.ceil(Math.max(end, ctx.currentTime + 0.005) * ctx.sampleRate - 0.01) / ctx.sampleRate;
      node.start(at);
      end = at + n / ctx.sampleRate;
    },
  };
}
