// 从二进制里抽取可见字符串（ASCII + UTF-16LE），用于分析原生插件。
// 用法: node strings.mjs <file> [minLen]
import fs from 'node:fs';

const [file, minArg] = process.argv.slice(2);
if (!file) {
  console.error('usage: node strings.mjs <file> [minLen]');
  process.exit(2);
}
const min = Number(minArg || 4);
const buf = fs.readFileSync(file);

function scan(encoding) {
  const out = [];
  let start = -1;
  const step = encoding === 'utf16' ? 2 : 1;
  const isPrintable = (c) =>
    c === 9 || (c >= 0x20 && c < 0x7f) || c >= 0x80; // 保留高位字节，避免漏掉 UTF-8 中文
  let cur = '';
  for (let i = 0; i + step <= buf.length; i += step) {
    const unit = encoding === 'utf16' ? buf.readUInt16LE(i) : buf[i];
    const ch = String.fromCharCode(unit);
    if (isPrintable(unit)) {
      cur += ch;
    } else {
      if (cur.length >= min) out.push({ off: start, s: cur });
      cur = '';
      start = -1;
    }
    if (cur.length === 1) start = i;
  }
  if (cur.length >= min) out.push({ off: start, s: cur });
  return out;
}

const ascii = scan('ascii');
const utf16 = scan('utf16');
const all = [...ascii.map((x) => ({ ...x, enc: 'A' })), ...utf16.map((x) => ({ ...x, enc: 'W' }))].sort(
  (a, b) => a.off - b.off,
);
for (const x of all) console.log(`${x.off.toString(16).padStart(8, '0')} ${x.enc} ${x.s}`);
console.error(`ascii=${ascii.length} utf16=${utf16.length}`);
