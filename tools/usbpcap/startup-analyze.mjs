// 分析应用启动瞬间的 USB 流量：找出屏幕设备、首个图像帧之前的初始化报文。
// 用法: node startup-analyze.mjs <pcap>
import fs from 'node:fs';

const input = process.argv[2];
if (!input) {
  console.error('usage: node startup-analyze.mjs <pcap>');
  process.exit(2);
}
const buf = fs.readFileSync(input);
const linkType = buf.readUInt32LE(20);
if (linkType !== 249) throw new Error(`linkType=${linkType}`);

const TRANSFER = ['iso', 'interrupt', 'control', 'bulk'];
const recs = [];
let off = 24;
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
  const info = pkt.readUInt8(16);
  const bus = pkt.readUInt16LE(17);
  const dev = pkt.readUInt16LE(19);
  const ep = pkt.readUInt8(21);
  const transfer = pkt.readUInt8(22);
  const payload = headerLen >= 27 && headerLen <= pkt.length ? pkt.subarray(headerLen) : Buffer.alloc(0);
  recs.push({
    t: tsSec * 1000 + Math.round(tsUsec / 1000),
    bus,
    dev,
    ep,
    dir: info & 1 ? 'in' : 'out',
    transfer: TRANSFER[transfer] || `type${transfer}`,
    status,
    hex: payload.toString('hex'),
  });
}

// 1. 用注入的描述符找出 3633:0027 的设备地址
const devOf = new Map();
for (const r of recs) {
  if (r.transfer !== 'control' || r.dir !== 'in') continue;
  const b = Buffer.from(r.hex, 'hex');
  if (b.length >= 18 && b[0] === 0x12 && b[1] === 0x01) {
    const vid = b.readUInt16LE(8);
    const pid = b.readUInt16LE(10);
    devOf.set(r.dev, `${vid.toString(16)}:${pid.toString(16)}`);
  }
}
console.log('device map:', [...devOf.entries()].map(([d, v]) => `dev${d}=${v}`).join(' '));

// 2. 找屏幕（VID 3633 / PID 0027）
const screenDevs = [...devOf.entries()].filter(([, v]) => v === '3633:27').map(([d]) => d);
if (screenDevs.length === 0) {
  console.log('screen not found; all devs:', [...devOf.entries()]);
  process.exit(1);
}
const screen = screenDevs[0];
console.log(`screen = dev${screen}`);

const mine = recs.filter((r) => r.dev === screen);
console.log(`records for screen: ${mine.length}`);

// 3. 首个 Start 包
const firstStart = mine.find(
  (r) => r.transfer === 'bulk' && r.dir === 'out' && r.hex.startsWith(Buffer.from('Start').toString('hex')),
);
console.log('first Start:', firstStart ? `t=${firstStart.t} ep=0x${firstStart.ep.toString(16)}` : 'not found');

const before = firstStart ? mine.filter((r) => r.t < firstStart.t) : mine;
const beforeBulk = before.filter((r) => r.transfer === 'bulk');
const ctlBefore = before.filter((r) => r.transfer === 'control');

console.log(`\nbefore first Start: ${before.length} recs, control=${ctlBefore.length}, bulk=${beforeBulk.length}`);
const epCount = new Map();
for (const r of before) {
  const k = `ep0x${r.ep.toString(16)} ${r.dir} ${r.transfer}`;
  epCount.set(k, (epCount.get(k) || 0) + 1);
}
console.log('endpoint usage before Start:');
for (const [k, v] of [...epCount.entries()].sort((a, b) => b[1] - a[1])) console.log(`  ${String(v).padStart(5)} ${k}`);

// 4. 打印首个 Start 之前的控制/非 512 bulk 报文（最多 80 条）
console.log('\n== setup / short packets before first Start ==');
let shown = 0;
for (const r of before) {
  const b = Buffer.from(r.hex, 'hex');
  const isSetup = r.transfer === 'control' && r.dir === 'out' && b.length === 8;
  const isShortBulk = r.transfer === 'bulk' && b.length !== 512;
  const isOtherEp = r.ep !== 0x80 && !(r.transfer === 'bulk' && r.ep === 0x02);
  if (!isSetup && !isShortBulk && !isOtherEp) continue;
  if (shown++ > 80) break;
  let extra = '';
  if (isSetup) {
    extra = ` bmRequestType=0x${b[0].toString(16)} bRequest=0x${b[1].toString(16)} wValue=0x${b.readUInt16LE(2).toString(16)} wIndex=0x${b.readUInt16LE(4).toString(16)} wLength=${b.readUInt16LE(6)}`;
  }
  console.log(
    `t=${r.t} dev${r.dev} ep0x${r.ep.toString(16)} ${r.dir} ${r.transfer} len=${b.length}${extra}\n   ${r.hex.slice(0, 128)}`,
  );
}

// 5. 首帧前后各 10 条记录，看看有没有"帧外"的包
if (firstStart) {
  const idx = mine.indexOf(firstStart);
  console.log('\n== 10 records before / 6 after first Start ==');
  for (let i = Math.max(0, idx - 10); i < Math.min(mine.length, idx + 6); i++) {
    const r = mine[i];
    const b = Buffer.from(r.hex, 'hex');
    const label = i === idx ? '  <<< START' : '';
    console.log(
      `t=${r.t} ep0x${r.ep.toString(16)} ${r.dir} ${r.transfer} len=${b.length} ${r.hex.slice(0, 64)}${label}`,
    );
  }
}
