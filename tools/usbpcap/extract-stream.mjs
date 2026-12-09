// 从 USBPcap pcap 中抽取指定设备/端点的 bulk 数据流，按时间顺序拼接成 .bin，
// 同时输出每包的元信息到 .idx.jsonl。
// 用法: node extract-stream.mjs <capture.pcap> <dev> <ep> <outPrefix>
import fs from 'node:fs';

const [input, devArg, epArg, prefix] = process.argv.slice(2);
if (!input || devArg === undefined || epArg === undefined || !prefix) {
  console.error('usage: node extract-stream.mjs <capture.pcap> <dev> <ep> <outPrefix>');
  process.exit(2);
}
const wantDev = Number(devArg);
const wantEp = Number(epArg);

const buf = fs.readFileSync(input);
const linkType = buf.readUInt32LE(20);
if (linkType !== 249) throw new Error(`linkType=${linkType}`);

const out = fs.openSync(prefix + '.bin', 'w');
const idx = fs.openSync(prefix + '.idx.jsonl', 'w');
let off = 24;
let pos = 0;
let packets = 0;

while (off + 16 <= buf.length) {
  const tsSec = buf.readUInt32LE(off);
  const tsUsec = buf.readUInt32LE(off + 4);
  const inclLen = buf.readUInt32LE(off + 8);
  off += 16;
  if (off + inclLen > buf.length) break;
  const pkt = buf.subarray(off, off + inclLen);
  off += inclLen;
  if (pkt.length < 27) continue;

  const headerLen = pkt.readUInt16LE(0);
  const status = pkt.readUInt32LE(10);
  const device = pkt.readUInt16LE(19);
  const endpoint = pkt.readUInt8(21);
  const transfer = pkt.readUInt8(22);
  if (device !== wantDev || endpoint !== wantEp || transfer !== 3) continue;

  const payload = headerLen >= 27 && headerLen <= pkt.length ? pkt.subarray(headerLen) : Buffer.alloc(0);
  if (payload.length === 0) continue;

  fs.writeSync(out, payload);
  fs.writeSync(
    idx,
    JSON.stringify({
      t: tsSec * 1000 + Math.round(tsUsec / 1000),
      status,
      len: payload.length,
      pos,
      head: payload.subarray(0, 32).toString('hex'),
    }) + '\n',
  );
  pos += payload.length;
  packets += 1;
}

fs.closeSync(out);
fs.closeSync(idx);
console.log(`packets=${packets} bytes=${pos} -> ${prefix}.bin`);
