// 最小 CDP 客户端：连到 Electron 主进程调试端口，自动挑选能看见 Node 全局的上下文求值。
// 用法: node cdp.mjs [--port 9339] [--contexts] [--keep] <expression>
//   --keep  求值后不关闭连接（给长任务用）

const args = process.argv.slice(2);
let port = '9339';
let keep = false;
let showContexts = false;
const exprParts = [];
for (let i = 0; i < args.length; i += 1) {
  const a = args[i];
  if (a === '--port') port = args[++i];
  else if (a === '--keep') keep = true;
  else if (a === '--contexts') showContexts = true;
  else exprParts.push(a);
}
const expression = exprParts.join(' ');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function main() {
  const res = await fetch(`http://127.0.0.1:${port}/json/list`);
  const targets = await res.json();
  const target = targets.find((t) => t.type === 'node') || targets[0];
  if (!target) throw new Error('no debuggable target');

  const ws = new WebSocket(target.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  let contexts = [];

  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const callId = ++id;
      pending.set(callId, { resolve, reject });
      ws.send(JSON.stringify({ id: callId, method, params }));
    });

  ws.addEventListener('message', (event) => {
    const msg = JSON.parse(event.data);
    if (msg.method === 'Runtime.executionContextCreated') {
      contexts.push(msg.params.context);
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
  // 解除 --inspect-brk 的暂停，让主脚本把全局对象建起来
  await send('Runtime.runIfWaitingForDebugger').catch(() => {});
  await sleep(2500);

  if (showContexts) {
    console.log(
      JSON.stringify(
        contexts.map((c) => ({ id: c.id, name: (c.name || '').slice(0, 80), isDefault: !!(c.auxData && c.auxData.isDefault) })),
        null,
        2,
      ),
    );
  }

  if (!expression) {
    ws.close();
    return;
  }

  // 从最新的上下文往回找，挑第一个能看见 process 的
  const ordered = [...contexts].reverse();
  let chosen = null;
  for (const ctx of ordered) {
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

  if (!chosen) {
    console.error('FAILED: 没有找到能看到 process 的执行上下文');
    ws.close();
    process.exit(1);
  }
  console.error(`context: id=${chosen.id} name=${(chosen.name || '').slice(0, 60)}`);

  const result = await send('Runtime.evaluate', {
    expression,
    returnByValue: true,
    awaitPromise: true,
    contextId: chosen.id,
  });

  if (result.exceptionDetails) {
    const d = result.exceptionDetails;
    console.error('EXCEPTION:', (d.exception && d.exception.description) || d.text);
  } else {
    console.log(JSON.stringify(result.result && result.result.value, null, 2));
  }

  if (keep) await sleep(60000);
  ws.close();
}

main().catch((e) => {
  console.error('FAILED:', e.message);
  process.exit(1);
});
