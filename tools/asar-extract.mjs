// 从 DeepCool 的 app.asar 里按路径抽出文件（只读，不改动安装目录）。
// 用法: node asar-extract.mjs <asar> <outDir> <path1> <path2> ...
import fs from 'node:fs';
import path from 'node:path';

const [asarPath, outDir, ...wanted] = process.argv.slice(2);
if (!asarPath || !outDir || wanted.length === 0) {
  console.error('usage: node asar-extract.mjs <app.asar> <outDir> <inner/path> ...');
  process.exit(2);
}

const fd = fs.openSync(asarPath, 'r');
const head = Buffer.alloc(16);
fs.readSync(fd, head, 0, 16, 0);
const headerSize = head.readUInt32LE(12);
const jsonBuf = Buffer.alloc(headerSize);
fs.readSync(fd, jsonBuf, 0, headerSize, 16);
const index = JSON.parse(jsonBuf.toString('utf8'));
const base = 16 + headerSize;

const entries = new Map();
function walk(node, prefix) {
  for (const [name, info] of Object.entries(node.files || {})) {
    const p = prefix + '/' + name;
    if (info.files) walk(info, p);
    else entries.set(p.replace(/^\//, ''), info);
  }
}
walk(index, '');

for (const want of wanted) {
  const key = want.replace(/^\//, '');
  const info = entries.get(key);
  if (!info) {
    console.error('MISS', want);
    continue;
  }
  const buf = Buffer.alloc(info.size);
  fs.readSync(fd, buf, 0, info.size, base + Number(info.offset));
  const dest = path.join(outDir, key);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, buf);
  console.log('OK  ', key, info.size, 'bytes');
}
fs.closeSync(fd);
