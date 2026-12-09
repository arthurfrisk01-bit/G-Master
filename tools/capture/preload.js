'use strict';
/**
 * 注入 DeepCool 主进程的只读抓包钩子（node-usb 2.14.0）。
 *
 * 挂载点：
 *   Endpoint.prototype.transfer        —— 所有 bulk/interrupt 收发（WebUSB 层也走这里）
 *   Device.prototype.controlTransfer   —— 所有控制传输
 *
 * 只记录，不修改参数、不改变返回值、不阻塞调用。输出 JSONL。
 * 由 inject.mjs 以函数形式求值注入，不依赖 NODE_OPTIONS。
 */

const fs = require('fs');

const OUT =
  globalThis.__COOLER_CAPTURE ||
  process.env.COOLER_CAPTURE ||
  require('path').join(process.cwd(), 'cooler-capture.jsonl');

const VID_FILTER =
  typeof globalThis.__COOLER_VID === 'number'
    ? globalThis.__COOLER_VID
    : parseInt(process.env.COOLER_VID || '0x3633', 16);

const MAX_HEX = 128;

let fd = null;
try {
  fd = fs.openSync(OUT, 'a');
} catch (e) {
  fd = null;
}

const t0 = process.hrtime.bigint();
const pending = [];

function nowMs() {
  return Number(process.hrtime.bigint() - t0) / 1e6;
}

function hex(buf, max) {
  if (!buf || typeof buf.length !== 'number') return '';
  const n = Math.min(buf.length, max === undefined ? MAX_HEX : max);
  let s = '';
  for (let i = 0; i < n; i += 1) s += buf[i].toString(16).padStart(2, '0');
  return s;
}

function emit(obj) {
  if (fd === null) return;
  pending.push(JSON.stringify(obj));
  if (pending.length >= 512) flush();
}

function flush() {
  if (fd === null || !pending.length) return;
  try {
    fs.writeSync(fd, pending.join('\n') + '\n');
    pending.length = 0;
  } catch (e) {
    /* 抓包失败不能影响应用 */
  }
}

const timer = setInterval(flush, 200);
if (timer.unref) timer.unref();
process.on('exit', flush);

function vendorOf(device) {
  try {
    return device && device.deviceDescriptor ? device.deviceDescriptor.idVendor : 0;
  } catch (e) {
    return 0;
  }
}

let endpointPatched = false;
let devicePatched = false;

function patchEndpoint(mod) {
  const Endpoint = mod && mod.Endpoint;
  if (!Endpoint || !Endpoint.prototype || Endpoint.prototype.__coolerHooked) return;
  // 基类 Endpoint 没有 transfer（定义在 In/OutEndpoint 子类里），但两者都走 makeTransfer。
  const original = Endpoint.prototype.makeTransfer;
  if (typeof original !== 'function') return;

  Endpoint.prototype.makeTransfer = function makeTransfer(timeout, callback) {
    const self = this;
    const vid = vendorOf(self.device);
    const direction = self.direction;
    const ep = self.address;

    const wrapped = function (err, data, actual) {
      emit({
        t: nowMs(),
        k: 'done',
        d: direction,
        ep,
        len: actual,
        vid,
        err: err ? String(err.message || err) : null,
        hex: data ? hex(data) : '',
      });
      if (typeof callback === 'function') return callback.apply(this, arguments);
      return undefined;
    };

    const transfer = original.call(this, timeout, wrapped);
    if (transfer && typeof transfer.submit === 'function' && !transfer.__coolerWrapped) {
      const originalSubmit = transfer.submit.bind(transfer);
      transfer.submit = function submit(buffer, cb) {
        const isOut = Buffer.isBuffer(buffer);
        emit({
          t: nowMs(),
          k: 'req',
          d: direction,
          ep,
          len: isOut ? buffer.length : buffer,
          vid,
          hex: isOut ? hex(buffer) : '',
        });
        return originalSubmit(buffer, cb);
      };
      transfer.__coolerWrapped = true;
    }
    return transfer;
  };

  Endpoint.prototype.__coolerHooked = true;
  endpointPatched = true;
}

function patchDevice(mod) {
  const Device = (mod && (mod.ExtendedDevice || mod.Device)) || null;
  if (!Device || !Device.prototype) return;

  // controlTransfer 可能定义在父类上，找到真正持有它的原型
  let owner = Device.prototype;
  while (owner && !Object.prototype.hasOwnProperty.call(owner, 'controlTransfer')) {
    owner = Object.getPrototypeOf(owner);
  }
  if (!owner || owner.__coolerHooked) return;
  const original = owner.controlTransfer;

  owner.controlTransfer = function controlTransfer(
    bmRequestType,
    bRequest,
    wValue,
    wIndex,
    dataOrLength,
    callback,
  ) {
    const vid = vendorOf(this);
    const isOut = Buffer.isBuffer(dataOrLength);
    emit({
      t: nowMs(),
      k: 'ctl',
      type: bmRequestType,
      req: bRequest,
      val: wValue,
      idx: wIndex,
      len: isOut ? dataOrLength.length : dataOrLength,
      vid,
      hex: isOut ? hex(dataOrLength) : '',
    });
    return original.apply(this, arguments);
  };

  owner.__coolerHooked = true;
  devicePatched = true;
}

// 在 usb 的内部模块被加载的那一刻打补丁，早于应用使用它。
const Module = require('module');
const originalLoad = Module._load;
Module._load = function load(request, parent, isMain) {
  const exported = originalLoad.apply(this, arguments);
  try {
    const filename = String(Module._resolveFilename(request, parent, isMain)).replace(/\\/g, '/');
    if (filename.includes('/usb/dist/usb/endpoint.js')) patchEndpoint(exported);
    else if (filename.includes('/usb/dist/usb/device.js')) patchDevice(exported);
  } catch (e) {
    /* 解析失败与抓包无关 */
  }
  return exported;
};

// 若 usb 已经加载过，直接补一次
try {
  for (const key of Object.keys(Module._cache)) {
    const f = key.replace(/\\/g, '/');
    if (f.includes('/usb/dist/usb/endpoint.js')) patchEndpoint(Module._cache[key].exports);
    else if (f.includes('/usb/dist/usb/device.js')) patchDevice(Module._cache[key].exports);
  }
} catch (e) {}

emit({
  t: nowMs(),
  k: 'patched',
  endpoint: endpointPatched,
  device: devicePatched,
  out: OUT,
  vid: VID_FILTER,
});
flush();

return { endpoint: endpointPatched, device: devicePatched, out: OUT };
