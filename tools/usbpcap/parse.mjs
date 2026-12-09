// 解析 USBPcap 抓到的 pcap（LINKTYPE_USBPCAP = 249），输出 JSONL。
// 用法: node parse.mjs <capture.pcap> [out.jsonl]
import fs from 'node:fs';

const input = process.argv[2];
const output = process.argv[3] || input.replace(/\.pcap$/i, '') + '.jsonl';
if (!input) {
  console.error('usage: node parse.mjs <capture.pcap> [out.jsonl]');
  process.exit(2);
}

const buf = fs.readFileSync(input);
// pcap 全局头 24 字节
const magic = buf.readUInt32LE(0);
const littleEndian = magic === 0xa1b2c3d4 || magic === 0xa1b23c4d;
if (!littleEndian) throw new Error('只支持小端 pcap');
const linkType = buf.readUInt32LE(20);
if (linkType !== 249) throw new Error(`linkType=${linkType}，不是 USBPcap`);

const TRANSFER = ['iso', 'interrupt', 'control', 'bulk'];
const lines = [];
let off = 24;
let packets = 0;

while (off + 16 <= buf.length) {
  const tsSec = buf.readUInt32LE(off);
  const tsUsec = buf.readUInt32LE(off + 4);
  const inclLen = buf.readUInt32LE(off + 8);
  off += 16;
  if (off + inclLen > buf.length) break;

  const pkt = buf.subarray(off, off + inclLen);
  off += inclLen;
  packets += 1;

  if (pkt.length < 27) continue;
  const headerLen = pkt.readUInt16LE(0);
  const irpId = pkt.readBigUInt64LE(2);
  const status = pkt.readUInt32LE(10);
  const info = pkt.readUInt8(16);
  const bus = pkt.readUInt16LE(17);
  const device = pkt.readUInt16LE(19);
  const endpoint = pkt.readUInt8(21);
  const transfer = pkt.readUInt8(22);
  const dataLength = pkt.readUInt32LE(23);

  let payload = Buffer.alloc(0);
  if (headerLen >= 27 && headerLen <= pkt.length) {
    payload = pkt.subarray(headerLen);
  }

  // info bit0 = 1 表示从设备到主机
  const direction = info & 1 ? 'in' : 'out';

  if (payload.length === 0) continue;

  lines.push(
    JSON.stringify({
      t: tsSec * 1000 + Math.round(tsUsec / 1000),
      bus,
      dev: device,
      ep: endpoint,
      dir: direction,
      transfer: TRANSFER[transfer] || `type${transfer}`,
      status,
      declared: dataLength,
      len: payload.length,
      hex: payload.subarray(0, 256).toString('hex'),
    }),
  );
}

fs.writeFileSync(output, lines.join('\n') + (lines.length ? '\n' : ''), 'utf8');
console.log(`packets=${packets}  records=${lines.length}  ->  ${output}`);
