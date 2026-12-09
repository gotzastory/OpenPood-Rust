#!/usr/bin/env node
// No-dependency CDP driver for OpenPood's WebView2 windows (Node >= 22: global fetch + WebSocket).
// Usage:
//   node cdp.mjs list
//   node cdp.mjs wait <surface> [timeoutSec]        surface = widget | main | onboarding
//   node cdp.mjs eval <surface> '<js expression>'   awaits promises, prints JSON result
//   node cdp.mjs shot <surface> <out.png>
// Port: env OPENPOOD_CDP_PORT (default 9333).
const port = process.env.OPENPOOD_CDP_PORT || "9333";
const [cmd, surface, arg] = process.argv.slice(2);

async function targets() {
  const r = await fetch(`http://127.0.0.1:${port}/json/list`);
  return (await r.json()).filter((t) => t.type === "page");
}
function surfaceOf(url) {
  const u = new URL(url);
  return u.searchParams.get("surface") || "widget";
}
async function find(s) {
  const t = (await targets()).find((t) => surfaceOf(t.url) === s);
  if (!t) throw new Error(`no ${s} target on port ${port}`);
  return t;
}
async function call(t, method, params = {}) {
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((ok, bad) => { ws.onopen = ok; ws.onerror = () => bad(new Error("ws connect failed")); });
  ws.send(JSON.stringify({ id: 1, method, params }));
  const msg = await new Promise((ok) => { ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id === 1) ok(m); }; });
  ws.close();
  if (msg.error) throw new Error(JSON.stringify(msg.error));
  return msg.result;
}

try {
  if (cmd === "list") {
    for (const t of await targets()) console.log(`${surfaceOf(t.url)}\t${t.url}`);
  } else if (cmd === "wait") {
    const end = Date.now() + (Number(arg) || 60) * 1000;
    for (;;) {
      try { await find(surface); console.log(`${surface} ready`); break; }
      catch (e) { if (Date.now() > end) throw e; await new Promise((r) => setTimeout(r, 500)); }
    }
  } else if (cmd === "eval") {
    const r = await call(await find(surface), "Runtime.evaluate", { expression: arg, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    console.log(JSON.stringify(r.result.value));
  } else if (cmd === "shot") {
    const r = await call(await find(surface), "Page.captureScreenshot", { format: "png" });
    (await import("node:fs")).writeFileSync(arg, Buffer.from(r.data, "base64"));
    console.log(`wrote ${arg}`);
  } else {
    console.error("usage: node cdp.mjs list | wait <surface> [sec] | eval <surface> '<js>' | shot <surface> <out.png>");
    process.exit(2);
  }
} catch (e) {
  console.error(e.message);
  process.exit(1);
}
