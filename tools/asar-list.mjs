// 列出 app.asar 里与 USB / l086 / 图像传输相关的条目。
// 用法: node asar-list.mjs <app.asar> [正则]
import fs from 'node:fs';

const [asarPath, pattern] = process.argv.slice(2);
if (!asarPath) {
  console.error('usage: node asar-list.mjs <app.asar> [regex]');
  process.exit(2);
}
const re = pattern ? new RegExp(pattern, 'i') : null;

const fd = fs.openSync(asarPath, 'r');
const head = Buffer.alloc(16);
fs.readSync(fd, head, 0, 16, 0);
const headerSize = head.readUInt32LE(12);
const jsonBuf = Buffer.alloc(headerSize);
fs.readSync(fd, jsonBuf, 0, headerSize, 16);
const index = JSON.parse(jsonBuf.toString('utf8'));
const base = 16 + headerSize;

const rows = [];
function walk(node, prefix) {
  for (const [name, info] of Object.entries(node.files || {})) {
    const p = prefix + '/' + name;
    if (info.files) walk(info, p);
    else rows.push([p.replace(/^\//, ''), info.size]);
  }
}
walk(index, '');

for (const [p, size] of rows) {
  if (!re || re.test(p)) console.log(String(size).padStart(10), p);
}
console.error(`total entries: ${rows.length}, shard base: ${base}`);
fs.closeSync(fd);
