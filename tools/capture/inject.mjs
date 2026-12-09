// 把 preload.js 注入正在运行的 Electron 主进程，抓一段时间的 USB 流量。
// 用法: node inject.mjs [--port 9339] [--seconds 45] [--out capture.jsonl] [--no-resume]

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
let port = '9339';
let seconds = 45;
let out = path.join(here, 'capture.jsonl');
let resume = true;

for (let i = 0; i < args.length; i += 1) {
  const a = args[i];
  if (a === '--port') port = args[++i];
  else if (a === '--seconds') seconds = Number(args[++i]);
  else if (a === '--out') out = args[++i];
  else if (a === '--no-resume') resume = false;
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function main() {
  const hookSource = fs.readFileSync(path.join(here, 'preload.js'), 'utf8');

  const res = await fetch(`http://127.0.0.1:${port}/json/list`);
  const targets = await res.json();
  const target = targets.find((t) => t.type === 'node') || targets[0];
  if (!target) throw new Error('no debuggable target');

  const ws = new WebSocket(target.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  const contexts = new Map();

  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const callId = ++id;
      pending.set(callId, { resolve, reject });
      ws.send(JSON.stringify({ id: callId, method, params }));
    });

  ws.addEventListener('message', (event) => {
    const msg = JSON.parse(event.data);
    if (msg.method === 'Runtime.executionContextCreated') {
      contexts.set(msg.params.context.id, msg.params.context);
      return;
    }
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
  if (resume) await send('Runtime.runIfWaitingForDebugger').catch(() => {});

  // 等到出现能看见 process 的上下文（主脚本起来之后）
  let chosen = null;
  for (let attempt = 0; attempt < 60 && !chosen; attempt += 1) {
    await sleep(250);
    for (const ctx of [...contexts.values()].reverse()) {
      const probe = await send('Runtime.evaluate', {
        expression: 'typeof process',
        returnByValue: true,
        contextId: ctx.id,
      });
      if (!probe.exceptionDetails && probe.result && probe.result.value === 'object') {
        chosen = ctx;
        break;
      }
    }
  }
  if (!chosen) throw new Error('找不到能看见 process 的上下文');

  const expr = [
    `globalThis.__COOLER_CAPTURE = ${JSON.stringify(out)};`,
    `globalThis.__COOLER_VID = 0x3633;`,
    `(function (require, module, exports) {\n${hookSource}\n})`,
    `(process.mainModule.require.bind(process.mainModule), { exports: {} }, {})`,
  ].join('\n');

  const injected = await send('Runtime.evaluate', {
    expression: expr,
    returnByValue: true,
    awaitPromise: false,
    contextId: chosen.id,
  });

  if (injected.exceptionDetails) {
    const d = injected.exceptionDetails;
    throw new Error(`注入失败: ${(d.exception && d.exception.description) || d.text}`);
  }
  console.log('注入结果:', JSON.stringify(injected.result.value));

  // 让应用跑一段时间，期间钩子把流量写进文件
  const started = Date.now();
  while (Date.now() - started < seconds * 1000) {
    await sleep(1000);
    if (fs.existsSync(out)) {
      const size = fs.statSync(out).size;
      process.stderr.write(`\r采集中… ${(size / 1024).toFixed(1)} KB   `);
    }
  }
  process.stderr.write('\n');

  ws.close();

  if (fs.existsSync(out)) {
    const lines = fs.readFileSync(out, 'utf8').trim().split('\n').length;
    console.log(`抓包完成: ${out}  ${lines} 行  ${(fs.statSync(out).size / 1024).toFixed(1)} KB`);
  } else {
    console.log('没有抓到任何记录（设备可能未被应用访问）');
  }
}

main().catch((e) => {
  console.error('FAILED:', e.message);
  process.exit(1);
});
