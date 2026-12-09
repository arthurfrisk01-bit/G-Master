#!/usr/bin/env bash
# 插件接入体检（SOP §7 的 L1）：一条命令跑完三条契约命令，留下证据。
#
#   ./scripts/check-plugin.sh <plugin-id> [--plugin-dir DIR] [--evidence DIR]
#
# 只做无硬件验证；真机（L3）仍要按 SOP §7.3 手动跑。任何一步失败，脚本以非零退出。
set -uo pipefail
cd "$(dirname "$0")/.."

ID="${1:-}"
if [[ -z "$ID" ]]; then
  echo "用法: $0 <plugin-id> [--plugin-dir DIR] [--evidence DIR]" >&2
  exit 2
fi
shift

PLUGIN_DIR="plugins"
EVIDENCE=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --plugin-dir) PLUGIN_DIR="${2:?--plugin-dir 需要路径}"; shift 2 ;;
    --evidence) EVIDENCE="${2:?--evidence 需要路径}"; shift 2 ;;
    *) echo "未知参数: $1" >&2; exit 2 ;;
  esac
done

COOLER="${COOLER:-target/debug/cooler}"
if [[ ! -x "$COOLER" ]]; then
  COOLER="${COOLER:-target/release/cooler}"
fi
if [[ ! -x "$COOLER" ]]; then
  echo "找不到 cooler 可执行文件；先 cargo build -p cooler-cli" >&2
  exit 2
fi

[[ -z "$EVIDENCE" ]] && EVIDENCE="$PLUGIN_DIR/$ID/evidence"
mkdir -p "$EVIDENCE"

fail=0
step() { printf '\n== %s\n' "$1"; }
pass() { printf 'PASS  %s\n' "$1"; }
bad()  { printf 'FAIL  %s\n' "$1"; fail=1; }

step "L1.1 plugin list"
if "$COOLER" plugin list --plugin-dir "$PLUGIN_DIR" 2>&1 | tee "$EVIDENCE/list.txt" | grep -q "$ID"; then
  pass "清单被宿主发现"
else
  bad "清单没有被发现（看 $EVIDENCE/list.txt）"
fi

step "L1.2 probe（不推帧）"
if "$COOLER" plugin probe "$ID" --plugin-dir "$PLUGIN_DIR" --json > "$EVIDENCE/probe.json" 2> "$EVIDENCE/probe.err"; then
  pass "握手 + 能力（只读，不写设备）"
else
  bad "probe 失败（看 $EVIDENCE/probe.err）"
fi

step "L1.3 probe --frames 5"
if "$COOLER" plugin probe "$ID" --plugin-dir "$PLUGIN_DIR" --frames 5 --json \
    > "$EVIDENCE/probe-frames.json" 2> "$EVIDENCE/probe-frames.err"; then
  pass "5 帧回执"
else
  bad "probe --frames 失败（看 $EVIDENCE/probe-frames.err）"
fi

printf '\n== 结果\n'
if [[ $fail -eq 0 ]]; then
  echo "L1 通过。证据在 $EVIDENCE/"
  echo "下一步：SOP §7.2 故障注入、§7.3 真机 runtime 240 帧。"
  exit 0
fi
echo "L1 未通过；证据在 $EVIDENCE/" >&2
exit 1
