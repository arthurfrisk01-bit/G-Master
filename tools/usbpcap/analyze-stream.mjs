// 分析屏幕 bulk 流的分包结构。
// 用法: node analyze-stream.mjs <prefix>
import fs from 'node:fs';

const prefix = process.argv[2];
if (!prefix) {
  console.error('usage: node analyze-stream.mjs <prefix>');
  process.exit(2);
}
const data = fs.readFileSync(prefix + '.bin');
const idx = fs
  .readFileSync(prefix + '.idx.jsonl', 'utf8')
  .trim()
  .split('\n')
  .filter(Boolean)
  .map((l) => JSON.parse(l));

const PKT = 512;
console.log(`bytes=${data.length} packets=${idx.length}`);

const head = (off) => data.subarray(off, off + 8).toString('hex');
const ascii = (b) => b.toString('latin1').replace(/[^\x20-\x7e]/g, '.');

// 1. 头部 5 字节统计
const magic = new Map();
for (let i = 0; i < data.length; i += PKT) {
  const m = data.subarray(i, i + 5).toString('latin1');
  magic.set(m, (magic.get(m) || 0) + 1);
}
console.log('\n== first-5-byte magic ==');
for (const [k, v] of [...magic.entries()].sort((a, b) => b[1] - a[1]).slice(0, 10)) {
  console.log(String(v).padStart(7), JSON.stringify(k), k.replace(/[^\x20-\x7e]/g, '.'));
}

// 2. 假设 "trans" 包头：seq / 后两字节
const seqs = [];
const b6 = new Map();
const b7 = new Map();
for (let i = 0; i < data.length; i += PKT) {
  if (data.subarray(i, i + 5).toString('latin1') !== 'trans') continue;
  seqs.push(data[i + 5]);
  b6.set(data[i + 6], (b6.get(data[i + 6]) || 0) + 1);
  b7.set(data[i + 7], (b7.get(data[i + 7]) || 0) + 1);
}
console.log('\n== trans header ==');
console.log('count', seqs.length);
let diffs = new Map();
for (let i = 1; i < seqs.length; i++) {
  const d = (seqs[i] - seqs[i - 1]) & 0xff;
  diffs.set(d, (diffs.get(d) || 0) + 1);
}
console.log('seq diffs', [...diffs.entries()].sort((a, b) => b[1] - a[1]).slice(0, 5));
console.log('byte6 top', [...b6.entries()].sort((a, b) => b[1] - a[1]).slice(0, 5).map(([k, v]) => `${k}:${v}`).join(' '));
console.log('byte7 top', [...b7.entries()].sort((a, b) => b[1] - a[1]).slice(0, 5).map(([k, v]) => `${k}:${v}`).join(' '));

// 3. 非 trans 包
console.log('\n== non-trans packets ==');
let shown = 0;
for (let i = 0; i < data.length && shown < 12; i += PKT) {
  if (data.subarray(i, i + 5).toString('latin1') === 'trans') continue;
  console.log(`off=${(i / PKT) | 0} pkt=${i} ${data.subarray(i, i + 64).toString('hex')}  |${ascii(data.subarray(i, i + 32))}|`);
  shown++;
}

// 4. JPEG 头/尾扫描
for (const [name, sig] of [
  ['SOI ffd8', Buffer.from([0xff, 0xd8])],
  ['EOI ffd9', Buffer.from([0xff, 0xd9])],
  ['DCLd', Buffer.from('DCLd')],
  ['finish', Buffer.from('finish')],
]) {
  let n = 0;
  let first = -1;
  for (let p = data.indexOf(sig); p !== -1; p = data.indexOf(sig, p + 1)) {
    n++;
    if (first < 0) first = p;
  }
  console.log(`${name}: ${n} occurrences, first=${first}`);
  if (first >= 0) console.log('   ' + data.subarray(Math.max(0, first - 16), first + 32).toString('hex'));
}
