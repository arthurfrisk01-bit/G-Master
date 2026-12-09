#!/usr/bin/env python3
"""最小驱动 sidecar 示例。

协议：一行一个 JSON 对象。宿主发请求，本进程用相同 id 回
`{"id":N,"result":...}` 或 `{"id":N,"error":{"code":...,"message":...}}`。

这只是把协议跑通的参考实现：没有真实面板，`submit` 只统计字节数，
并且诚实地把 `acknowledged` 报成 False。
"""

import base64
import json
import sys

PROTOCOL = 1
CAPABILITIES = {
    "schema_version": 1,
    "width": 320,
    "height": 320,
    "formats": ["jpeg"],
    "orientation": [0],
    "preferred_fps": 10,
    "max_fps": 10,
    "supports_partial_update": False,
    "still_image": True,
    "animation": True,
    "video": False,
    "brightness": False,
    # 自报参数没有真机证据，必须标记为未验证。
    "unverified": True,
}


class Panel:
    def __init__(self):
        self.connected = False
        self.frames = 0
        self.bytes = 0

    def handle(self, request):
        method = request.get("method", "")
        params = request.get("params") or {}

        if method == "hello":
            return {"protocol": PROTOCOL, "name": "acme-sidecar-panel"}
        if method == "connect":
            descriptor = params.get("descriptor") or {}
            if "vid" not in descriptor or "pid" not in descriptor:
                raise ProtocolError("driver", "connect 缺少 descriptor.vid/pid")
            self.connected = True
            return None
        if method == "capabilities":
            return CAPABILITIES
        if method == "begin_session":
            self.require_connected()
            return None
        if method == "submit":
            return self.submit(params)
        if method == "command":
            return self.command(params)
        if method == "disconnect":
            self.connected = False
            return None
        raise ProtocolError("unsupported", "未知方法 %r" % method)

    def require_connected(self):
        if not self.connected:
            raise ProtocolError("not_ready", "设备尚未连接")

    def submit(self, params):
        self.require_connected()
        frame = params.get("frame") or {}
        data = frame.get("data")
        if not isinstance(data, str):
            raise ProtocolError("driver", "submit 缺少 frame.data")
        raw = base64.b64decode(data, validate=True)
        if not raw:
            raise ProtocolError("capability", "空帧")
        self.frames += 1
        self.bytes += len(raw)
        return {
            "bytes": len(raw),
            "packets": 1,
            "elapsed_us": 0,
            "acknowledged": False,
        }

    def command(self, params):
        name = params.get("name")
        payload = base64.b64decode(params.get("payload") or "", validate=True)
        if name == "echo":
            return {"reply": base64.b64encode(payload).decode("ascii")}
        if name == "stats":
            text = "%d frames / %d bytes" % (self.frames, self.bytes)
            return {"reply": base64.b64encode(text.encode()).decode("ascii")}
        if name == "fail":
            raise ProtocolError("driver", "示例按命令要求失败")
        raise ProtocolError("unsupported", "未知命令 %r" % name)


class ProtocolError(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code
        self.message = message


def main():
    panel = Panel()
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except json.JSONDecodeError as error:
            print("panel.py: 请求不是合法 JSON: %s" % error, file=sys.stderr)
            continue
        request_id = request.get("id")
        try:
            result = panel.handle(request)
            reply = {"id": request_id, "result": result}
        except ProtocolError as error:
            reply = {
                "id": request_id,
                "error": {"code": error.code, "message": error.message},
            }
        except Exception as error:  # 插件自己的 bug 不能让宿主挂死等超时
            reply = {
                "id": request_id,
                "error": {"code": "driver", "message": "内部错误: %s" % error},
            }
        print(json.dumps(reply, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    main()
