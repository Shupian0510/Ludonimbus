// Issue #351: what the released 1.1.1 does with Epic's redirect page, on a
// made-up Epic server on this machine.
import https from 'node:https';
import fs from 'node:fs';
import { spawn, execSync } from 'node:child_process';
const lang = process.argv[2];
const PORT = 9333;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
fs.mkdirSync('shots', { recursive: true });
const body = { warning: 'Do not share this code with any 3rd party service. It allows full access to your Epic account.', redirectUrl: 'https://localhost/launcher/authorized?code=FAKE351', authorizationCode: 'FAKE351', exchangeCode: null, sid: null };
const J = 'application/json; charset=utf-8';
const modes = {
  'json, one line': [J, JSON.stringify(body)],
  'json, indented': [J, JSON.stringify(body, null, 2)],
  'control: same text as text/plain': ['text/plain; charset=utf-8', JSON.stringify(body)],
};
let mode, hits;
https.createServer({ key: fs.readFileSync('probe351/key.pem'), cert: fs.readFileSync('probe351/cert.pem') }, (q, r) => {
  const u = new URL(q.url, 'https://' + q.headers.host);
  hits.push(u.pathname);
  if (u.pathname === '/id/login') {
    r.setHeader('content-type', 'text/html; charset=utf-8');
    return r.end(`<title>made-up Epic login</title><h1>made-up Epic login</h1><script>setTimeout(() => { location.href = new URL(location.href).searchParams.get('redirectUrl') }, 400)</script>`);
  }
  if (u.pathname === '/id/api/redirect') { r.setHeader('content-type', modes[mode][0]); return r.end(modes[mode][1]); }
  r.statusCode = 404; r.end();
}).listen(443);

async function cdp(url) {
  const ws = new WebSocket(url); const wait = new Map(); const on = []; let id = 0;
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id) { wait.get(d.id)?.(d); wait.delete(d.id); } else on.forEach((f) => f(d)); };
  return { on: (f) => on.push(f), close: () => ws.close(), send: (method, params = {}) => new Promise((r) => { wait.set(++id, r); ws.send(JSON.stringify({ id, method, params })); setTimeout(() => r({ timeout: true }), 60000); }) };
}
const targets = async () => { try { return await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json(); } catch { return []; } };

const app = spawn(process.env.LOCALAPPDATA + '\\Ludonimbus\\ludonimbus-app.exe', [], { stdio: 'inherit', env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --remote-allow-origins=* --ignore-certificate-errors --lang=${lang}` } });
app.on('error', (e) => { console.log('start failed', e); process.exit(1); });
let main;
for (let i = 0; i < 50 && !main; i++) { await sleep(500); main = (await targets()).find((t) => t.type === 'page' && /tauri\.localhost/.test(t.url)); }
if (!main) {
  console.log('no main window', await targets(), 'app exit code', app.exitCode);
  for (const c of ['tasklist /FI "IMAGENAME eq msedgewebview2.exe"', 'tasklist /FI "IMAGENAME eq ludonimbus-app.exe"', 'netstat -ano -p tcp | findstr 9333', 'wmic process where "name=\'msedgewebview2.exe\'" get commandline', 'type "%APPDATA%\\Ludonimbus\\logs\\*"']) { try { console.log('> ' + c + '\n' + execSync(c).toString().slice(0, 4000)); } catch (e) { console.log('> ' + c + ' failed ' + e.status); } }
  process.exit(1);
}
console.log('WebView2:', await (await fetch(`http://127.0.0.1:${PORT}/json/version`)).json());
const m = await cdp(main.webSocketDebuggerUrl);
await sleep(3000);
for (mode of Object.keys(modes)) {
  hits = [];
  console.log(`\n===== ${lang} | ${mode}`);
  const started = Date.now();
  let result = null;
  m.send('Runtime.evaluate', { awaitPromise: true, returnByValue: true, expression: `window.__TAURI_INTERNALS__.invoke('epic_sign_in').then(x => 'signed in ' + JSON.stringify(x), e => 'error: ' + e)` }).then((d) => { result = d.result?.result?.value ?? JSON.stringify(d); console.log(`sign-in ended after ${Date.now() - started} ms: ${result}`); });
  let t;
  for (let i = 0; i < 200 && !t; i++) { await sleep(50); t = (await targets()).find((x) => /epicgames|about:blank/.test(x.url)); }
  let handed = [];
  if (t) {
    const w = await cdp(t.webSocketDebuggerUrl);
    w.on((d) => { if (d.method === 'Page.frameRequestedNavigation' && /ludonimbus\.invalid/.test(d.params.url)) handed.push(new URL(d.params.url).searchParams.get('t')); });
    await w.send('Page.enable');
    let dumped = false;
    while (Date.now() - started < 8000 && result === null) {
      if (!dumped) {
        const d = await Promise.race([w.send('Runtime.evaluate', { returnByValue: true, expression: `location.pathname === '/id/api/redirect' && document.readyState === 'complete' ? JSON.stringify({ type: document.contentType, text: document.body.innerText, pre: document.querySelector('pre')?.textContent, all: document.documentElement.textContent, hidden: document.querySelector('body > div[hidden]')?.textContent, html: document.documentElement.outerHTML.slice(0, 500) }) : null` }), sleep(1000)]);
        const v = d?.result?.result?.value;
        if (v) {
          dumped = true; const pg = JSON.parse(v); console.log('page:', pg); const re = /"authorizationCode"\s*:\s*"([^"]+)"/; const cut = (x) => { try { return JSON.parse(x.slice(x.indexOf('{'), x.lastIndexOf('}') + 1)).authorizationCode; } catch { return null; } }; console.log('ways to read it:', JSON.stringify({ 'first { to last } of innerText': cut(pg.text), 'field in innerText': re.exec(pg.text)?.[1] ?? null, 'field in textContent': re.exec(pg.all)?.[1] ?? null }));
          const s = await Promise.race([w.send('Page.captureScreenshot'), sleep(3000)]);
          if (s?.result?.data) fs.writeFileSync(`shots/${lang}-${mode.replace(/\W+/g, '-')}.png`, Buffer.from(s.result.data, 'base64'));
        }
      }
      await sleep(30);
    }
    w.close();
  } else console.log('no login window seen');
  const parses = (x) => { try { return !!JSON.parse(x.trim()).authorizationCode; } catch { return false; } };
  console.log(`handed over ${handed.length} times; readable as JSON: ${handed.filter(parses).length}; first:`, JSON.stringify(handed[0]));
  console.log('server saw:', JSON.stringify(hits.reduce((a, h) => ({ ...a, [h]: (a[h] ?? 0) + 1 }), {})));
  if (result === null) { console.log('still not signed in after 8 s, cancelling'); await m.send('Runtime.evaluate', { expression: `window.__TAURI_INTERNALS__.invoke('epic_sign_in_cancel')` }); }
  await sleep(2500);
}
try { execSync('taskkill /F /T /PID ' + app.pid); } catch {}
await sleep(2000);
process.exit(0);
