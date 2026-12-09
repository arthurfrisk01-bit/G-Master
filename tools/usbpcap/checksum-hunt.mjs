// 验证 Start 包里 u32 字段的校验算法。
// 用法: node checksum-hunt.mjs <prefix>
import fs from 'node:fs';

const prefix = process.argv[2];
const data = fs.readFileSync(prefix + '.bin');
const PKT = 512;
const n = Math.floor(data.length / PKT);

const frames = [];
let cur = null;
for (let i = 0; i < n; i++) {
  const rec = data.subarray(i * PKT, (i + 1) * PKT);
  const magic = rec.subarray(0, 5).toString('latin1');
  if (magic === 'Start') {
    cur = { cmd: rec[5], size: rec.readUInt32LE(6), sum: rec.readUInt32LE(10), chunks: [] };
  } else if (magic === 'trans' && cur) {
    cur.chunks.push(rec.subarray(7));
  } else if (magic.startsWith('DCLd') && cur) {
    frames.push(cur);
    cur = null;
  }
}

const crcTable = (() => {
  const t = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[i] = c >>> 0;
  }
  return t;
})();
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function adler32(buf) {
  let a = 1;
  let b = 0;
  for (const x of buf) {
    a = (a + x) % 65521;
    b = (b + a) % 65521;
  }
  return (((b << 16) | a) >>> 0);
}
function fletcher32(buf) {
  let lo = 0;
  let hi = 0;
  for (let i = 0; i < buf.length; i += 2) {
    const w = buf[i] | ((i + 1 < buf.length ? buf[i + 1] : 0) << 8);
    lo = (lo + w) % 65535;
    hi = (hi + lo) % 65535;
  }
  return (((hi << 16) | lo) >>> 0);
}

const algs = {
  sum8: (b) => {
    let s = 0;
    for (const x of b) s = (s + x) >>> 0;
    return s;
  },
  sum8_plus_len: (b) => {
    let s = b.length;
    for (const x of b) s = (s + x) >>> 0;
    return s;
  },
  sum8_xorff: (b) => {
    let s = 0;
    for (const x of b) s = (s + (x ^ 0xff)) >>> 0;
    return s;
  },
  sum16le: (b) => {
    let s = 0;
    for (let i = 0; i + 1 < b.length; i += 2) s = (s + b[i] + 256 * b[i + 1]) >>> 0;
    return s;
  },
  sum16be: (b) => {
    let s = 0;
    for (let i = 0; i + 1 < b.length; i += 2) s = (s + 256 * b[i] + b[i + 1]) >>> 0;
    return s;
  },
  sum32le: (b) => {
    let s = 0;
    for (let i = 0; i + 3 < b.length; i += 4) s = (s + (b[i] | (b[i + 1] << 8) | (b[i + 2] << 16) | (b[i + 3] << 24))) >>> 0;
    return s;
  },
  crc32,
  adler32,
  fletcher32,
};

const score = Object.fromEntries(Object.keys(algs).map((k) => [k, 0]));
const samples = [];
for (const f of frames) {
  const body = Buffer.concat(f.chunks).subarray(0, f.size);
  const row = { size: f.size, want: f.sum >>> 0 };
  for (const [name, fn] of Object.entries(algs)) {
    const got = fn(body) >>> 0;
    row[name] = got;
    if (got === row.want) score[name]++;
  }
  samples.push(row);
}

console.log(`frames=${frames.length}`);
for (const [k, v] of Object.entries(score)) console.log(`${k}: ${v}/${frames.length}`);

console.log('\nfirst 5 (want vs sum8 vs sum16le):');
for (const r of samples.slice(0, 5)) {
  console.log(
    `size=${r.size} want=0x${r.want.toString(16).padStart(8, '0')} sum8=0x${r.sum8.toString(16).padStart(8, '0')} sum16le=0x${r.sum16le.toString(16).padStart(8, '0')} crc=0x${r.crc32.toString(16)}`,
  );
}

// want - sum8 的分布
const diffs = new Map();
for (const r of samples) {
  const d = (r.want - r.sum8) >>> 0;
  diffs.set(d, (diffs.get(d) || 0) + 1);
}
console.log('\nwant - sum8 top:');
for (const [d, c] of [...diffs.entries()].sort((a, b) => b[1] - a[1]).slice(0, 10)) {
  console.log(`  0x${d.toString(16)}  x${c}`);
}

// 检查 cmd 是否恒定
const cmds = new Set(frames.map((f) => f.cmd));
console.log('\nStart cmd values:', [...cmds]);
