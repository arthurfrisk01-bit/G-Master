// 在渲染进程页面里求值。用法: node page.mjs [--url 子串] [--port 9222] <expression>

const args = process.argv.slice(2);
let port = '9222';
let urlPart = 'index.html';
const exprParts = [];
for (let i = 0; i < args.length; i += 1) {
  const a = args[i];
  if (a === '--port') port = args[++i];
  else if (a === '--url') urlPart = args[++i];
  else exprParts.push(a);
}
const expression = exprParts.join(' ');
if (!expression) {
  console.error('usage: node page.mjs [--url S] [--port N] <expression>');
  process.exit(2);
}

async function main() {
  const res = await fetch(`http://127.0.0.1:${port}/json/list`);
  const targets = await res.json();
  const target = targets.find((t) => t.type === 'page' && (t.url || '').includes(urlPart));
  if (!target) throw new Error(`找不到 url 含 ${urlPart} 的页面`);

  const ws = new WebSocket(target.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const callId = ++id;
      pending.set(callId, { resolve, reject });
      ws.send(JSON.stringify({ id: callId, method, params }));
    });

  ws.addEventListener('message', (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(JSON.stringify(msg.error)));
      else resolve(msg.result);
    }
  });

  await new Promise((resolve, reject) => {
    ws.addEventListener('open', () => resolve());
    ws.addEventListener('error', () => reject(new Error('ws error')));
  });

  await send('Runtime.enable');
  const result = await send('Runtime.evaluate', {
    expression,
    returnByValue: true,
    awaitPromise: true,
    userGesture: true,
  });

  if (result.exceptionDetails) {
    const d = result.exceptionDetails;
    console.error('EXCEPTION:', (d.exception && d.exception.description) || d.text);
    process.exit(1);
  }
  console.log(JSON.stringify(result.result && result.result.value, null, 2));
  ws.close();
}

main().catch((e) => {
  console.error('FAILED:', e.message);
  process.exit(1);
});
