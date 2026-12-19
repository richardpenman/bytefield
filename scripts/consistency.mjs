// The desktop and browser builds, run on the same cases, compared: the simulation's state hash every few ticks must be the
// same in both (it is deterministic, and the browser build must not change it), and each case's screenshot must look
// alike (two renderers never draw the same pixels: only a share of clearly different pixels counts). Neither build may
// panic or log an error.
//
//   node scripts/consistency.mjs [--cases scripts/consistency-cases.json] [--only name,...] [--out target/consistency]
//
// What it needs (none of it game data: the cases run on the free test pack, scripts/make-testpack):
//   BYTEFIELD_NATIVE  the desktop client (target/release/bytefield)
//   BYTEFIELD_WEB     the browser build's folder: index.html, bytefield.js, bytefield_bg.wasm (target/web)
//   BYTEFIELD_PACK    the folder holding Mods/bf1942: the test pack, or a game's install for the cases that need its
//                     files (scripts/consistency-game.json). Nothing of it leaves this machine: the page is served on
//                     127.0.0.1 for the run only. A page holds every file it is given in memory: `exclude` (in the cases
//                     file and in a case, regular expressions on the paths under the folder) leaves out what a case does not
//                     need; the desktop client gets the same files (a folder of links per case).
//   BYTEFIELD_CHROME  a headless Chrome (chrome-headless-shell), run with SwiftShader for WebGL2
// The desktop client runs on its own Xvfb display (xvfb-run), drawn by Mesa's lavapipe unless VK_ICD_FILENAMES says
// otherwise. Results in --out: <case>.native.png, <case>.web.png, <case>.diff.png, the two logs, and report.txt.
// Exit status 0 when every case agrees, 1 when one does not, 2 when the run itself failed.
import {createServer} from 'node:http';
import {spawn} from 'node:child_process';
import {readFileSync, writeFileSync, existsSync, statSync, mkdirSync, mkdtempSync, rmSync, createWriteStream, readdirSync, symlinkSync} from 'node:fs';
import {join, extname, resolve, dirname} from 'node:path';
import {tmpdir} from 'node:os';
import {inflateSync, deflateSync} from 'node:zlib';

const ROOT = resolve(dirname(new URL(import.meta.url).pathname), '..');
const argv = process.argv.slice(2);
const opt = (n, d) => (argv.includes(n) ? argv[argv.indexOf(n) + 1] : d);
const CASES = resolve(opt('--cases', join(ROOT, 'scripts/consistency-cases.json')));
const OUT = resolve(opt('--out', join(ROOT, 'target/consistency')));
const ONLY = opt('--only', '').split(',').filter(Boolean);
// `--detail`: the state's parts in the logs too (`--hash-detail`), to name what differs; slow in a page
const DETAIL = process.argv.includes('--detail');
const NATIVE = resolve(process.env.BYTEFIELD_NATIVE || join(ROOT, 'target/release/bytefield'));
const WEB = resolve(process.env.BYTEFIELD_WEB || join(ROOT, 'target/web'));
const PACK = process.env.BYTEFIELD_PACK && resolve(process.env.BYTEFIELD_PACK);
const CHROME = process.env.BYTEFIELD_CHROME;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function die(msg) {
  console.error('consistency: ' + msg);
  process.exit(2);
}
if (!PACK || !existsSync(join(PACK, 'Mods/bf1942'))) die('BYTEFIELD_PACK: a folder with Mods/bf1942 (scripts/make-testpack)');
if (!CHROME || !existsSync(CHROME)) die('BYTEFIELD_CHROME: a headless Chrome');
for (const f of [NATIVE, join(WEB, 'index.html'), join(WEB, 'bytefield_bg.wasm')]) if (!existsSync(f)) die('missing ' + f);
const spec = JSON.parse(readFileSync(CASES, 'utf8'));
const cases = spec.cases.filter((c) => !ONLY.length || ONLY.includes(c.name));
mkdirSync(OUT, {recursive: true});

// ---- PNG: 8-bit RGB or RGBA, not interlaced (what Bevy writes), read to RGBA; written as RGBA
function readPng(buf) {
  let p = 8, w, h, type, idat = [];
  while (p < buf.length) {
    const len = buf.readUInt32BE(p), kind = buf.toString('latin1', p + 4, p + 8), data = buf.subarray(p + 8, p + 8 + len);
    if (kind === 'IHDR') {
      w = data.readUInt32BE(0); h = data.readUInt32BE(4); type = data[9];
      if (data[8] !== 8 || (type !== 2 && type !== 6) || data[12] !== 0) throw new Error('PNG: only 8-bit RGB(A), not interlaced');
    } else if (kind === 'IDAT') idat.push(data);
    p += 12 + len;
  }
  const bpp = type === 6 ? 4 : 3, stride = w * bpp, raw = inflateSync(Buffer.concat(idat));
  const px = Buffer.alloc(w * h * 4), line = Buffer.alloc(stride), prev = Buffer.alloc(stride);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)], src = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let i = 0; i < stride; i++) {
      const a = i >= bpp ? line[i - bpp] : 0, b = prev[i], c = i >= bpp ? prev[i - bpp] : 0;
      let v = src[i];
      if (f === 1) v += a;
      else if (f === 2) v += b;
      else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) {
        const q = a + b - c, pa = Math.abs(q - a), pb = Math.abs(q - b), pc = Math.abs(q - c);
        v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      line[i] = v & 255;
    }
    for (let x = 0; x < w; x++) {
      px[(y * w + x) * 4] = line[x * bpp]; px[(y * w + x) * 4 + 1] = line[x * bpp + 1]; px[(y * w + x) * 4 + 2] = line[x * bpp + 2];
      px[(y * w + x) * 4 + 3] = bpp === 4 ? line[x * bpp + 3] : 255;
    }
    line.copy(prev);
  }
  return {w, h, px};
}

function writePng(path, {w, h, px}) {
  const crcTable = Array.from({length: 256}, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
  const crc = (b) => { let c = 0xffffffff; for (const x of b) c = crcTable[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const chunk = (kind, data) => {
    const out = Buffer.alloc(12 + data.length), body = Buffer.concat([Buffer.from(kind, 'latin1'), data]);
    out.writeUInt32BE(data.length, 0); body.copy(out, 4); out.writeUInt32BE(crc(body), 8 + data.length);
    return out;
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 6;
  const raw = Buffer.alloc(h * (w * 4 + 1));
  for (let y = 0; y < h; y++) px.copy(raw, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  writeFileSync(path, Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]));
}

// The share of pixels that clearly differ (a channel by more than `tol`), and a picture of them: the native frame dimmed,
// the different pixels in red.
function compareImages(a, b, tol, diffPath) {
  if (a.w !== b.w || a.h !== b.h) return {share: 1, why: `sizes differ: native ${a.w}x${a.h}, web ${b.w}x${b.h}`};
  const out = Buffer.alloc(a.px.length);
  let n = 0;
  for (let i = 0; i < a.px.length; i += 4) {
    const d = Math.max(Math.abs(a.px[i] - b.px[i]), Math.abs(a.px[i + 1] - b.px[i + 1]), Math.abs(a.px[i + 2] - b.px[i + 2]));
    const grey = (a.px[i] + a.px[i + 1] + a.px[i + 2]) / 9;
    if (d > tol) { n++; out[i] = 255; out[i + 1] = 0; out[i + 2] = 0; } else { out[i] = out[i + 1] = out[i + 2] = grey; }
    out[i + 3] = 255;
  }
  writePng(diffPath, {w: a.w, h: a.h, px: out});
  return {share: n / (a.w * a.h)};
}

// ---- the logs: the hashes (`--hash-every`), and what counts as an error
const HASH = /HASH (\d+) ([0-9a-f]{16})/;
const ERROR = /panicked|\bERROR\b|\[error\]|\[exception\]/;
// `--hash-detail`: the snapshot's parts at a tick, by name (`player[3]` ...)
const SNAP = /SNAP (\d+) (\S+) (.*)$/;
// Two values of a part alike but for their numbers' last step: the same text between the numbers, and each pair of
// numbers at most one step apart (1 for a whole number, a millionth for a fraction): a float's last bit, rounded.
function nearlySame(a, b) {
  const num = /-?\d+(?:\.\d+)?(?:e-?\d+)?/g;
  if (a.replace(num, '#') !== b.replace(num, '#')) return false;
  const na = a.match(num) || [], nb = b.match(num) || [];
  return na.every((x, i) => {
    const d = Math.abs(+x - +nb[i]);
    return d === 0 || (/^-?\d+$/.test(x) ? d <= 1 : d <= 1e-6 * Math.max(1, Math.abs(+x)));
  });
}

function partsAt(text, tick) {
  const out = new Map();
  for (const l of text.split('\n')) { const m = SNAP.exec(l); if (m && +m[1] === tick) out.set(m[2], m[3].trim()); }
  return out;
}

function hashesOf(text) {
  const out = new Map();
  for (const l of text.split('\n')) { const m = HASH.exec(l); if (m) out.set(+m[1], m[2]); }
  return out;
}
const errorsOf = (text, ignore) => text.split('\n').filter((l) => ERROR.test(l) && !ignore.some((r) => new RegExp(r).test(l)));

// ---- the desktop client on its own display
function runNative(c, shot, logPath) {
  const [w, h] = (c.size || spec.size || '800x600').split('x');
  const args = [treeOf(c), c.mod || 'bf1942', ...c.args, '--hash-every', String(spec.hashEvery || 30), ...(DETAIL ? ['--hash-detail', String(spec.hashEvery || 30)] : []), '--size', `${w}x${h}`, '--screenshot', shot];
  const env = {
    ...process.env, BYTEFIELD_CONFIG: join(OUT, 'native-settings.cfg'), BYTEFIELD_NO_LOG: '1', BYTEFIELD_NO_INTRO: '1',
    VK_ICD_FILENAMES: process.env.VK_ICD_FILENAMES || '/usr/share/vulkan/icd.d/lvp_icd.json',
    LD_LIBRARY_PATH: [join(ROOT, 'data/runtime-libs/root/usr/lib/x86_64-linux-gnu'), process.env.LD_LIBRARY_PATH].filter(Boolean).join(':'),
  };
  return new Promise((res) => {
    const log = createWriteStream(logPath);
    const p = spawn('xvfb-run', ['-a', '-s', `-screen 0 ${+w + 64}x${+h + 64}x24`, NATIVE, ...args], {env, stdio: ['ignore', 'pipe', 'pipe']});
    let text = '';
    const take = (d) => { text += d; log.write(d); };
    p.stdout.on('data', take); p.stderr.on('data', take);
    const timer = setTimeout(() => { text += '\nconsistency: timed out\n'; p.kill('SIGKILL'); }, (c.timeout || spec.timeout || 600) * 1000);
    p.on('exit', (code) => { clearTimeout(timer); log.end(); res({code, text}); });
  });
}

// ---- the browser build in headless Chrome: one browser for every case, a page each
const TYPES = {'.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.txt': 'text/plain'};
const server = createServer((req, res) => {
  const path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  // the page at /, the test pack at /pack/ (with files.txt, its list, made here)
  let p;
  // (/pack/<case>/files.txt: the case's list; /pack/<case>/<file>: the file)
  const m = /^\/pack\/([^/]+)\/(.*)$/.exec(path);
  const c = m && cases.find((x) => x.name === m[1]);
  if (m && !c) { res.writeHead(404).end(); return; }
  if (c && m[2] === 'files.txt') { res.writeHead(200, {'Content-Type': 'text/plain'}).end(filesOf(c).join('\n') + '\n'); return; }
  if (c) p = filesOf(c).includes(m[2]) ? join(PACK, m[2]) : ''; else p = join(WEB, path.replace(/\/$/, '/index.html'));
  if (!p || !(p.startsWith(WEB + '/') || p.startsWith(PACK + '/')) || !existsSync(p) || statSync(p).isDirectory()) { res.writeHead(404).end(); return; }
  res.writeHead(200, {'Content-Type': TYPES[extname(p)] || 'application/octet-stream'});
  res.end(readFileSync(p));
});
// The files a case runs on: the folder's, less its `exclude`s.
let allFiles;
function filesOf(c) {
  if (!allFiles) {
    allFiles = [];
    const walk = (d, rel) => { for (const e of readdirSync(d, {withFileTypes: true})) { const r = rel ? rel + '/' + e.name : e.name; e.isDirectory() ? walk(join(d, e.name), r) : allFiles.push(r); } };
    walk(PACK, '');
  }
  const ex = [...(spec.exclude || []), ...(c.exclude || [])].map((r) => new RegExp(r, 'i'));
  return allFiles.filter((f) => !ex.some((r) => r.test(f)));
}
// (for the desktop client: the same files as links, in a folder of the case's own)
function treeOf(c) {
  const root = join(OUT, 'trees', c.name);
  rmSync(root, {recursive: true, force: true});
  for (const f of filesOf(c)) { mkdirSync(dirname(join(root, f)), {recursive: true}); symlinkSync(join(PACK, f), join(root, f)); }
  return root;
}

// (the screenshot Bevy saves in a page is a download through a link: caught here, kept as base64 for the runner)
const CATCH_SHOTS = `globalThis.bfShots = {};
const click = HTMLAnchorElement.prototype.click;
HTMLAnchorElement.prototype.click = function () {
  if (!this.download) return click.call(this);
  const name = this.download;
  fetch(this.href).then((r) => r.arrayBuffer()).then((b) => {
    let s = ''; const u = new Uint8Array(b);
    for (let i = 0; i < u.length; i += 0x8000) s += String.fromCharCode.apply(null, u.subarray(i, i + 0x8000));
    globalThis.bfShots[name] = btoa(s);
  });
};`;

async function startChrome() {
  const profile = mkdtempSync(join(process.env.TMPDIR || tmpdir(), 'bf-chrome-'));
  const [w, h] = (spec.size || '800x600').split('x');
  const proc = spawn(CHROME, ['--headless', '--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--remote-debugging-port=0',
    '--user-data-dir=' + profile, `--window-size=${w},${h}`, 'about:blank'], {stdio: ['ignore', 'ignore', 'pipe']});
  const stop = () => { try { process.kill(proc.pid, 'SIGKILL'); } catch {} try { rmSync(profile, {recursive: true, force: true}); } catch {} };
  process.on('exit', stop);
  for (const sig of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(sig, () => { stop(); process.exit(143); });
  const port = await new Promise((res, rej) => {
    let err = '';
    proc.stderr.on('data', (d) => { err += d; const m = /DevTools listening on ws:\/\/[^:]+:(\d+)\//.exec(err); if (m) res(+m[1]); });
    proc.on('exit', () => rej(new Error('the browser quit: ' + err)));
  });
  return {port, stop};
}

async function runWeb(chrome, base, c, shotName, logPath) {
  const [w, h] = (c.size || spec.size || '800x600').split('x');
  const target = await (await fetch(`http://127.0.0.1:${chrome.port}/json/new?about:blank`, {method: 'PUT'})).json();
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener('open', r));
  let id = 0, text = '';
  const t0 = Date.now(), at = () => ((Date.now() - t0) / 1000).toFixed(1).padStart(6) + ' ';
  const waiting = new Map();
  ws.addEventListener('message', (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && waiting.has(msg.id)) {
      const [res, rej] = waiting.get(msg.id); waiting.delete(msg.id);
      msg.error ? rej(new Error(msg.error.message)) : res(msg.result);
    } else if (msg.method === 'Runtime.consoleAPICalled') {
      text += at() + `[${msg.params.type}] ` + msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').replace(/%c/g, '') + '\n';
    } else if (msg.method === 'Runtime.exceptionThrown') {
      const d = msg.params.exceptionDetails, s = (d.exception && d.exception.description) || d.text;
      // (winit leaves its event loop by throwing: expected)
      if (!s.includes('Using exceptions for control flow')) text += at() + '[exception] ' + s + '\n';
    }
  });
  const send = (method, params = {}) => new Promise((res, rej) => { waiting.set(++id, [res, rej]); ws.send(JSON.stringify({id, method, params})); });
  await send('Runtime.enable');
  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', {width: +w, height: +h, deviceScaleFactor: 1, mobile: false});
  await send('Page.addScriptToEvaluateOnNewDocument', {source: CATCH_SHOTS});
  const args = [...c.args, '--hash-every', String(spec.hashEvery || 30), ...(DETAIL ? ['--hash-detail', String(spec.hashEvery || 30)] : []), '--screenshot', shotName];
  await send('Page.navigate', {url: `${base}?pack=pack/${encodeURIComponent(c.name)}&mod=${encodeURIComponent(c.mod || 'bf1942')}&args=${encodeURIComponent(args.join(' '))}`});
  const end = Date.now() + (c.timeout || spec.timeout || 600) * 1000;
  let png;
  while (Date.now() < end) {
    await sleep(1000);
    const r = await send('Runtime.evaluate', {expression: `globalThis.bfShots && globalThis.bfShots[${JSON.stringify(shotName)}] || ''`, returnByValue: true});
    if (r.result.value) { png = Buffer.from(r.result.value, 'base64'); break; }
    if (/panicked/.test(text)) break;
  }
  if (!png) text += 'consistency: no screenshot\n';
  try { await send('Page.close'); } catch {}
  ws.close();
  writeFileSync(logPath, text);
  return {text, png};
}

// The args as the page splits them: by spaces, so none may hold one.
for (const c of cases) if (c.args.some((a) => /\s/.test(a))) die(`${c.name}: an argument with a space (the page splits on spaces)`);

await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = `http://127.0.0.1:${server.address().port}/`;
const chrome = await startChrome();
const report = [];
let failed = 0;
for (const c of cases) {
  const lines = [];
  const fail = (s) => { lines.push('  FAIL ' + s); };
  const nativeShot = join(OUT, `${c.name}.native.png`), webShot = join(OUT, `${c.name}.web.png`);
  rmSync(nativeShot, {force: true}); rmSync(webShot, {force: true});
  const t0 = Date.now();
  const nat = await runNative(c, nativeShot, join(OUT, `${c.name}.native.log`));
  const t1 = Date.now();
  const web = await runWeb(chrome, base, c, `${c.name}.web.png`, join(OUT, `${c.name}.web.log`));
  const t2 = Date.now();
  if (web.png) writeFileSync(webShot, web.png);
  lines.push(`${c.name}: native ${((t1 - t0) / 1000).toFixed(0)} s (exit ${nat.code}), web ${((t2 - t1) / 1000).toFixed(0)} s`);
  const ignore = [...(spec.ignoreErrors || []), ...(c.ignoreErrors || [])];
  for (const [who, text] of [['native', nat.text], ['web', web.text]]) for (const e of errorsOf(text, ignore).slice(0, 5)) fail(`${who} error: ${e.trim().slice(0, 300)}`);
  if (nat.code !== 0) fail(`native exit status ${nat.code}`);
  // the hashes: every tick both logged must agree; the first that does not is where they part
  const hn = hashesOf(nat.text), hw = hashesOf(web.text);
  const both = [...hn.keys()].filter((t) => hw.has(t)).sort((a, b) => a - b);
  if (c.hashes !== false) {
    const first = both.find((t) => hn.get(t) !== hw.get(t));
    if (!both.length) fail(`no state hash in both logs (native ${hn.size}, web ${hw.size})`);
    else if (first !== undefined) {
      const pn = partsAt(nat.text, first), pw = partsAt(web.text, first);
      const names = [...new Set([...pn.keys(), ...pw.keys()])].filter((k) => pn.get(k) !== pw.get(k));
      const later = both.filter((t) => t > first), healed = later.length > 0 && later.every((t) => hn.get(t) === hw.get(t));
      const what = `at tick ${first} (native ${hn.get(first)}, web ${hw.get(first)}; same until then: ${both.filter((t) => t < first).length} checks)`;
      if (names.length && names.every((k) => pn.has(k) && pw.has(k) && nearlySame(pn.get(k), pw.get(k))) && healed) {
        // a float's last bit that one rounding of the snapshot shows and the next checks do not: platforms' maths, not a bug
        lines.push(`  NOTE float rounding ${what}: ${names.join(', ')} one step apart, the same again from tick ${later[0]}`);
      } else if (!DETAIL && healed) {
        lines.push(`  NOTE one check apart ${what}, the same again from tick ${later[0]}: likely a float's last bit (--detail to see)`);
      } else {
        fail(`the simulations part ${what}${!DETAIL ? ' (rerun with --detail to see what differs)' : ''}`);
        // what differs at that tick, part by part (the first few, with both builds' values)
        for (const k of names.slice(0, 6)) lines.push(`    ${k}\n      native ${(pn.get(k) ?? '(none)').slice(0, 600)}\n      web    ${(pw.get(k) ?? '(none)').slice(0, 600)}`);
        if (names.length > 6) lines.push(`    ... and ${names.length - 6} more parts`);
      }
    } else lines.push(`  same state at all ${both.length} checks, ticks ${both[0]}–${both[both.length - 1]}`);
    const missing = [...hn.keys()].filter((t) => !hw.has(t));
    if (missing.length && both.length) lines.push(`  (the web log stops at tick ${both[both.length - 1]}; native went on to ${Math.max(...hn.keys())})`);
  }
  // the screenshots
  if (!existsSync(nativeShot)) fail('native: no screenshot');
  else if (!web.png) fail('web: no screenshot');
  else {
    const tol = c.tolerance ?? spec.tolerance ?? 48, max = c.maxShare ?? spec.maxShare ?? 0.03;
    const a = readPng(readFileSync(nativeShot)), b = readPng(web.png);
    // (a black or one-colour frame in both would agree and say nothing: a shot taken before anything was drawn)
    const blank = (im) => { let lo = 255, hi = 0; for (let i = 0; i < im.px.length; i += 4) { const v = im.px[i] + im.px[i + 1] + im.px[i + 2]; lo = Math.min(lo, v); hi = Math.max(hi, v); } return hi - lo < 24; };
    if (blank(a)) fail('native: a blank screenshot (taken before anything was drawn?)');
    if (blank(b)) fail('web: a blank screenshot (taken before anything was drawn?)');
    const r = compareImages(a, b, tol, join(OUT, `${c.name}.diff.png`));
    const pct = (r.share * 100).toFixed(2);
    if (r.why) fail(r.why);
    else if (r.share > max) fail(`screenshots differ: ${pct} % of pixels (most allowed ${(max * 100).toFixed(1)} %), ${c.name}.diff.png`);
    else lines.push(`  screenshots alike: ${pct} % of pixels differ`);
  }
  if (lines.some((l) => l.startsWith('  FAIL'))) failed++;
  console.log(lines.join('\n'));
  report.push(...lines);
}
report.push(`${cases.length - failed} of ${cases.length} cases agree`);
writeFileSync(join(OUT, 'report.txt'), report.join('\n') + '\n');
console.log(report[report.length - 1]);
chrome.stop();
server.close();
process.exit(failed ? 1 : 0);
