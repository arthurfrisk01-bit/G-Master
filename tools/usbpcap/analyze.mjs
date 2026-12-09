// 分析 USBPcap 抓到的记录，找出 DeepCool 的命令帧与图像上传结构。
// 用法: node analyze.mjs <capture.jsonl>
import fs from 'node:fs';

const file = process.argv[2];
if (!file) {
  console.error('usage: node analyze.mjs <capture.jsonl>');
  process.exit(2);
}

const records = fs
  .readFileSync(file, 'utf8')
  .trim()
  .split('\n')
  .filter(Boolean)
  .map((l) => JSON.parse(l));

console.log(`records: ${records.length}`);

// 1. 端点分布
const byKey = new Map();
for (const r of records) {
  const k = `dev${r.dev} ep0x${r.ep.toString(16)} ${r.dir} ${r.transfer}`;
  byKey.set(k, (byKey.get(k) || 0) + 1);
}
console.log('\n== endpoint usage ==');
for (const [k, v] of [...byKey.entries()].sort((a, b) => b[1] - a[1]).slice(0, 12)) {
  console.log(String(v).padStart(7), k);
}

const hexOf = (r) => r.hex;
const startsWith = (r, h) => hexOf(r).startsWith(h);

// 2. 命令帧：AA 2E ... HIDC
const HIDC = '48494443';
const commands = records.filter((r) => startsWith(r, 'aa2e') && hexOf(r).slice(84, 100) === HIDC);
console.log(`\n== command frames (AA 2E ... HIDC): ${commands.length}`);
const byCmd = new Map();
for (const r of commands) {
  const cmd = hexOf(r).slice(4, 6);
  if (!byCmd.has(cmd)) byCmd.set(cmd, []);
  byCmd.get(cmd).push(r);
}
for (const [cmd, list] of [...byCmd.entries()].sort()) {
  const sample = list[0];
  console.log(
    `  cmd 0x${cmd}  x${String(list.length).padEnd(4)}  ep0x${sample.ep.toString(16)} ${sample.dir}  len=${sample.len}`,
  );
  console.log(`     ${sample.hex.slice(0, 96)}`);
}

// 3. 图像上传：DCLd 头 / dcldfinish
const headers = records.filter((r) => startsWith(r, '44434c64'));
console.log(`\n== image headers (DCLd): ${headers.length}`);
for (const h of headers.slice(0, 6)) {
  const b = Buffer.from(h.hex, 'hex');
  const size = b.readUInt32LE(4);
  const sum = b.readUInt16LE(8);
  const id = b.readUInt16LE(10);
  console.log(`  ep0x${h.ep.toString(16)} ${h.dir} len=${h.len}  size=${size} sum=0x${sum.toString(16)} id=${id}`);
  console.log(`     ${h.hex.slice(0, 64)}`);
}

const finish = records.filter((r) => hexOf(r).includes('64636c6466696e697368'));
console.log(`\n== dcldfinish markers: ${finish.length}`);

// 4. 按长度分布，找出 bulk 数据块大小
const sizes = new Map();
for (const r of records) sizes.set(r.len, (sizes.get(r.len) || 0) + 1);
console.log('\n== top lengths ==');
for (const [len, n] of [...sizes.entries()].sort((a, b) => b[1] - a[1]).slice(0, 10)) {
  console.log(String(n).padStart(7), 'len=' + len);
}

// 5. 设备地址（哪个 dev 有 AA2E / DCLd）
const devs = new Map();
for (const r of records) {
  if (hexOf(r).startsWith('aa2e') || hexOf(r).startsWith('44434c64')) {
    devs.set(r.dev, (devs.get(r.dev) || 0) + 1);
  }
}
console.log('\n== device addresses carrying DeepCool frames ==');
for (const [dev, n] of [...devs.entries()].sort((a, b) => b[1] - a[1])) {
  console.log(`  dev ${dev}: ${n}`);
}
