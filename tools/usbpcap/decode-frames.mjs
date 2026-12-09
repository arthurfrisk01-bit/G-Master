// 把屏幕 bulk 流按帧切分，还原 JPEG，并验证 Start 包里的长度/校验字段。
// 用法: node decode-frames.mjs <prefix> [outDir]
import fs from 'node:fs';
import path from 'node:path';

const prefix = process.argv[2];
const outDir = process.argv[3] || path.dirname(prefix) + '/frames';
if (!prefix) {
  console.error('usage: node decode-frames.mjs <prefix> [outDir]');
  process.exit(2);
}
fs.mkdirSync(outDir, { recursive: true });

const data = fs.readFileSync(prefix + '.bin');
const PKT = 512;
const n = Math.floor(data.length / PKT);

const u32 = (b, o) => b.readUInt32LE(o);
const u16 = (b, o) => b.readUInt16LE(o);

let frame = null;
const frames = [];
let transSeq = [];

for (let i = 0; i < n; i++) {
  const rec = data.subarray(i * PKT, (i + 1) * PKT);
  const magic = rec.subarray(0, 5).toString('latin1');

  if (magic === 'Start') {
    frame = {
      index: frames.length,
      at: i,
      cmd: rec[5],
      size: u32(rec, 6),
      sum: u32(rec, 10),
      chunks: [],
      seqs: [],
      tail: rec.subarray(14, 32).toString('hex'),
    };
  } else if (magic === 'trans') {
    if (!frame) continue;
    const seq = u16(rec, 5);
    frame.seqs.push(seq);
    frame.chunks.push(rec.subarray(7));
    transSeq.push(seq);
  } else if (magic === 'DCLdf') {
    if (!frame) continue;
    frame.finishAt = i;
    frame.finishCmd = rec.subarray(0, 16).toString('hex');
    frames.push(frame);
    frame = null;
  }
}

// 拼帧并校验
let ok = 0;
let bad = 0;
for (const f of frames) {
  const body = Buffer.concat(f.chunks).subarray(0, f.size);
  let sum = 0;
  for (const b of body) sum = (sum + b) >>> 0;
  const soi = body.length >= 2 && body[0] === 0xff && body[1] === 0xd8;
  const eoi = body.length >= 2 && body[body.length - 2] === 0xff && body[body.length - 1] === 0xd9;
  const sumOk = sum === f.sum >>> 0;
  f.actual = body.length;
  f.sumComputed = sum;
  f.soi = soi;
  f.eoi = eoi;
  if (sumOk && soi && eoi) ok++;
  else bad++;
  if (f.index < 8 || !sumOk || !soi || !eoi) {
    console.log(
      `frame ${String(f.index).padStart(3)} rec=${f.at} size=${f.size} actual=${body.length} ` +
        `sum=0x${(f.sum >>> 0).toString(16)} computed=0x${sum.toString(16)} ${sumOk ? 'SUM-OK' : 'SUM-BAD'} ` +
        `SOI=${soi} EOI=${eoi} chunks=${f.chunks.length} seq=${f.seqs[0]}..${f.seqs[f.seqs.length - 1]} ` +
        `finish=${f.finishCmd.slice(0, 20)}`,
    );
  }
  if (soi && eoi) fs.writeFileSync(path.join(outDir, `frame-${String(f.index).padStart(4, '0')}.jpg`), body);
}

console.log(`\nframes=${frames.length} ok=${ok} bad=${bad} -> ${outDir}`);
console.log('first 3 frames header tail:', frames.slice(0, 3).map((f) => f.tail));
console.log('seq first/last per frame (first 5):', frames.slice(0, 5).map((f) => [f.seqs[0], f.seqs.at(-1)]));
