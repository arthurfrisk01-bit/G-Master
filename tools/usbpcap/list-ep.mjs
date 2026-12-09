// 列出某个 pcap 里指定端点的全部报文（按时间顺序）。
// 用法: node list-ep.mjs <pcap> <ep> [dev]
import fs from 'node:fs';

const [input, epArg, devArg] = process.argv.slice(2);
if (!input || epArg === undefined) {
  console.error('usage: node list-ep.mjs <pcap> <ep> [dev]');
  process.exit(2);
}
const wantEp = Number(epArg);
const wantDev = devArg === undefined ? null : Number(devArg);

const buf = fs.readFileSync(input);
if (buf.readUInt32LE(20) !== 249) throw new Error('not USBPcap');
const TRANSFER = ['iso', 'interrupt', 'control', 'bulk'];

let off = 24;
let n = 0;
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
  const info = pkt.readUInt8(16);
  const dev = pkt.readUInt16LE(19);
  const ep = pkt.readUInt8(21);
  const transfer = pkt.readUInt8(22);
  if (ep !== wantEp) continue;
  if (wantDev !== null && dev !== wantDev) continue;
  const payload = headerLen >= 27 && headerLen <= pkt.length ? pkt.subarray(headerLen) : Buffer.alloc(0);
  if (payload.length === 0) continue;
  n++;
  const t = tsSec * 1000 + Math.round(tsUsec / 1000);
  console.log(
    `t=${t} dev${dev} ep0x${ep.toString(16)} ${info & 1 ? 'in' : 'out'} ${TRANSFER[transfer]} len=${payload.length} ${payload.toString('hex')}`,
  );
}
console.log(`total=${n}`, `-> stderr`);
