#!/usr/bin/env python3
"""G-Master 驱动 sidecar：{{PLUGIN_ID}}

协议：一行一个 JSON 对象（UTF-8）。宿主发请求，本进程用相同 id 回
`{"id":N,"result":...}` 或 `{"id":N,"error":{"code":...,"message":...}}`。
完整字段见 docs/protocol-sidecar.md。

协议层已经接好，只需要实现标了 TODO 的设备 I/O：
  - connect()     打开传输（串口 / HID / 厂商 SDK），校验 vid/pid
  - write_frame() 分包 / 校验 / 发送，返回真实回执
  - command()     可选：厂商命令通道

注意：Windows 上宿主不能直接执行 .py（CreateProcess 不会用文件关联）。
Windows 请用 `cooler plugin new --lang rust`，或用 PyInstaller 打包成 .exe。
"""

import base64
import json
import sys

PROTOCOL = 1

# TODO: 改成实测值。没有实测就保持 unverified=True，不要为了好看改成 False。
WIDTH = {{WIDTH}}
HEIGHT = {{HEIGHT}}
FPS = {{FPS}}
CAPABILITIES = {
    "schema_version": 1,
    "width": WIDTH,
    "height": HEIGHT,
    "formats": ["jpeg"],
    "orientation": [0],
    "preferred_fps": FPS,
    "max_fps": FPS,
    "supports_partial_update": False,
    "still_image": True,
    "animation": True,
    "video": False,
    "brightness": False,
    "unverified": True,
}


def log(message):
    print("{{PLUGIN_ID}}: " + message, file=sys.stderr)


class PanelError(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code
        self.message = message


class Panel:
    def __init__(self):
        self.connected = False
        self.frames = 0
        self.bytes = 0

    # ------------------------------------------------------------ device I/O
    def connect(self, descriptor):
        """打开设备。descriptor 里有 vid / pid / vendor / model / serial。"""
        # TODO: 打开串口/HID/厂商 SDK，并校验 descriptor 与设备一致。
        log("TODO connect: {:04x}:{:04x}".format(
            descriptor["vid"], descriptor["pid"]))
        self.connected = True

    def close(self):
        # TODO: 关闭传输；重复调用必须安全。
        self.connected = False

    def write_frame(self, raw):
        """把一帧写到设备，返回 (bytes, packets, acknowledged)。"""
        # TODO: 按协议的包头/分包/校验格式写入。
        # 先返回收到的长度，让 `probe --frames` 能看出帧确实走到了这里；
        # 真正发送后应返回实际写入的字节数和分包数。
        # acknowledged 只有设备真的确认消费了帧时才能是 True。
        return len(raw), 1, False

    def command(self, name, payload):
        # TODO: 可选。不支持的命令返回 PanelError("unsupported", ...)。
        raise PanelError("unsupported", "命令通道尚未实现")

    # -------------------------------------------------------------- protocol
    def handle(self, request):
        method = request.get("method", "")
        params = request.get("params") or {}

        if method == "hello":
            return {"protocol": PROTOCOL, "name": "{{PLUGIN_NAME}}"}
        if method == "connect":
            descriptor = params.get("descriptor") or {}
            if "vid" not in descriptor or "pid" not in descriptor:
                raise PanelError("driver", "connect 缺少 descriptor.vid/pid")
            self.connect(descriptor)
            return None
        if method == "capabilities":
            return CAPABILITIES
        if method == "begin_session":
            self.require_connected()
            return None
        if method == "submit":
            return self.submit(params)
        if method == "command":
            payload = base64.b64decode(params.get("payload") or "", validate=True)
            reply = self.command(params.get("name"), payload)
            if reply is None:
                return None
            return {"reply": base64.b64encode(reply).decode("ascii")}
        if method == "disconnect":
            self.close()
            return None
        raise PanelError("unsupported", "未知方法 " + repr(method))

    def require_connected(self):
        if not self.connected:
            raise PanelError("not_ready", "设备尚未连接")

    def submit(self, params):
        self.require_connected()
        frame = params.get("frame") or {}
        data = frame.get("data")
        if not isinstance(data, str):
            raise PanelError("driver", "submit 缺少 frame.data")
        raw = base64.b64decode(data, validate=True)
        if not raw:
            raise PanelError("capability", "空帧")
        sent, packets, acknowledged = self.write_frame(raw)
        self.frames += 1
        self.bytes += len(raw)
        return {
            "bytes": sent,
            "packets": packets,
            "elapsed_us": 0,
            "acknowledged": acknowledged,
        }


def main():
    panel = Panel()
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except json.JSONDecodeError as error:
            log("请求不是合法 JSON: " + str(error))
            continue
        request_id = request.get("id")
        try:
            reply = {"id": request_id, "result": panel.handle(request)}
        except PanelError as error:
            reply = {
                "id": request_id,
                "error": {"code": error.code, "message": error.message},
            }
        except Exception as error:  # 插件 bug 不能把宿主拖到超时
            reply = {
                "id": request_id,
                "error": {"code": "driver", "message": "内部错误: " + str(error)},
            }
        print(json.dumps(reply, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    main()
