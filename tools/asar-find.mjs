// 在 app.asar 中定位字符串，并把偏移映射回归档内的文件名。
// 用法: node asar-find.mjs <asar> <needle> [contextBytes]
import fs from 'node:fs';

const [asarPath, needle, ctxArg] = process.argv.slice(2);
if (!asarPath || !needle) {
  console.error('usage: node asar-find.mjs <asar> <needle> [contextBytes]');
  process.exit(2);
}
const ctxBytes = Number(ctxArg || 300);

const fd = fs.openSync(asarPath, 'r');
const head = Buffer.alloc(16);
fs.readSync(fd, head, 0, 16, 0);
const headerSize = head.readUInt32LE(12);
const jsonBuf = Buffer.alloc(headerSize);
fs.readSync(fd, jsonBuf, 0, headerSize, 16);
const index = JSON.parse(jsonBuf.toString('utf8'));
const base = 16 + headerSize;

const entries = [];
function walk(node, prefix) {
  for (const [name, info] of Object.entries(node.files || {})) {
    const p = prefix + '/' + name;
    if (info.files) walk(info, p);
    else entries.push({ path: p.replace(/^\//, ''), offset: Number(info.offset), size: info.size, unpacked: !!info.unpacked });
  }
}
walk(index, '');

// 只读文件主体（流式扫描，避免一次性载入 300MB）
const size = fs.fstatSync(fd).size;
const chunkSize = 8 * 1024 * 1024;
let pos = base;
let carry = Buffer.alloc(0);
const pat = Buffer.from(needle, 'latin1');
let found = 0;

while (pos < size && found < 40) {
  const len = Math.min(chunkSize, size - pos);
  const buf = Buffer.alloc(len);
  fs.readSync(fd, buf, 0, len, pos);
  const hay = Buffer.concat([carry, buf]);
  const hayStart = pos - carry.length;
  let idx = 0;
  while ((idx = hay.indexOf(pat, idx)) !== -1 && found < 40) {
    const abs = hayStart + idx;
    const entry = entries.find((e) => abs >= base + e.offset && abs < base + e.offset + e.size);
    console.log(`\n=== hit @0x${abs.toString(16)} (${abs}) entry=${entry ? entry.path : '??'} +${entry ? abs - (base + entry.offset) : '?'}`);
    const s = Math.max(0, idx - ctxBytes);
    const e = Math.min(hay.length, idx + pat.length + ctxBytes);
    const slice = hay.subarray(s, e);
    const text = slice.toString('latin1').replace(/[^\x20-\x7e\n\r\t]/g, '.');
    console.log(text);
    found++;
    idx += pat.length;
  }
  carry = buf.subarray(Math.max(0, buf.length - 256));
  pos += len;
}
fs.closeSync(fd);
console.error(`found ${found}`);
