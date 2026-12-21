#!/usr/bin/env bash
# 在深圳节点（120.79.240.137）上安装/升级 G-Master 社区市场。
#
# 用法：
#   ./install.sh [gm-market 二进制路径]
#
# 需要 root；脚本同目录应包含：
#   g-master.teacross.cc.conf
#   gm-market.service
#
# 首次安装会：
#   1. 创建系统用户 gm-market 与 /var/lib/gm-market；
#   2. 安装二进制到 /opt/gm-market/gm-market；
#   3. 生成 /etc/gm-market.env（含管理员令牌，权限 600）；
#   4. 如证书不存在，先装临时 HTTP 配置并用 certbot webroot 签发；
#   5. 安装 nginx 站点与 systemd 单元，启动并检查健康接口。
set -euo pipefail

if [[ ${EUID:-$(id -u)} -ne 0 ]]; then
  echo "必须以 root 运行" >&2
  exit 1
fi

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
BINARY="${1:-$SCRIPT_DIR/gm-market}"
CONF_SRC="$SCRIPT_DIR/g-master.teacross.cc.conf"
UNIT_SRC="$SCRIPT_DIR/gm-market.service"
DOMAIN="g-master.teacross.cc"

for file in "$BINARY" "$CONF_SRC" "$UNIT_SRC"; do
  if [[ ! -f "$file" ]]; then
    echo "缺少文件：$file" >&2
    exit 1
  fi
done
if [[ ! -x "$BINARY" ]]; then
  echo "二进制不可执行：$BINARY（先 chmod +x）" >&2
  exit 1
fi

BACKUP="/root/gm-market-backup-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$BACKUP"
for file in \
  "/etc/nginx/conf.d/${DOMAIN}.conf" \
  "/etc/nginx/conf.d/${DOMAIN}.bootstrap.conf" \
  /etc/systemd/system/gm-market.service \
  /etc/gm-market.env; do
  if [[ -f "$file" ]]; then
    cp -a "$file" "$BACKUP/"
  fi
done
echo "备份目录：$BACKUP"

NOLOGIN="$(command -v nologin || true)"
if [[ -z "$NOLOGIN" ]]; then
  NOLOGIN=/bin/false
fi
if ! id gm-market >/dev/null 2>&1; then
  useradd --system --home-dir /var/lib/gm-market --shell "$NOLOGIN" --user-group gm-market
fi

install -d -m 0755 /opt/gm-market
install -d -m 0700 -o gm-market -g gm-market /var/lib/gm-market
install -d -m 0755 /var/www/certbot
install -m 0755 -o root -g root "$BINARY" /opt/gm-market/gm-market

if [[ ! -f /etc/gm-market.env ]]; then
  if command -v openssl >/dev/null 2>&1; then
    ADMIN_TOKEN="$(openssl rand -hex 32)"
  else
    ADMIN_TOKEN="$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  fi
  cat > /etc/gm-market.env <<EOF
GM_MARKET_BIND=127.0.0.1:18092
GM_MARKET_DATA_DIR=/var/lib/gm-market
GM_MARKET_ADMIN_TOKEN=${ADMIN_TOKEN}
EOF
  chmod 0600 /etc/gm-market.env
  echo "已生成 /etc/gm-market.env（管理员令牌在文件内，权限 600）"
else
  echo "沿用已存在的 /etc/gm-market.env"
fi

install -m 0644 "$UNIT_SRC" /etc/systemd/system/gm-market.service
systemctl daemon-reload
systemctl enable gm-market >/dev/null
systemctl restart gm-market

CERT="/etc/letsencrypt/live/${DOMAIN}/fullchain.pem"
if [[ ! -s "$CERT" ]]; then
  if ! command -v certbot >/dev/null 2>&1; then
    echo "缺少证书且未安装 certbot；请先安装 certbot 或手动签发 ${DOMAIN} 证书" >&2
    exit 1
  fi
  BOOTSTRAP="/etc/nginx/conf.d/${DOMAIN}.bootstrap.conf"
  cat > "$BOOTSTRAP" <<EOF
server {
    listen 80;
    listen [::]:80;
    server_name ${DOMAIN};

    location ^~ /.well-known/acme-challenge/ {
        root /var/www/certbot;
        default_type text/plain;
        try_files \$uri =404;
    }

    location / {
        return 503;
    }
}
EOF
  nginx -t
  systemctl reload nginx
  CERTBOT_EXTRA=()
  if [[ -n "${CERTBOT_EMAIL:-}" ]]; then
    CERTBOT_EXTRA=(--email "$CERTBOT_EMAIL")
  fi
  certbot certonly --webroot -w /var/www/certbot -d "$DOMAIN" \
    --non-interactive --agree-tos --keep-until-expiring ${CERTBOT_EXTRA[@]+"${CERTBOT_EXTRA[@]}"}
  rm -f "$BOOTSTRAP"
fi

install -m 0644 "$CONF_SRC" "/etc/nginx/conf.d/${DOMAIN}.conf"
nginx -t
systemctl reload nginx

for _ in $(seq 1 30); do
  if curl -fsS http://127.0.0.1:18092/v1/market/health >/dev/null 2>&1; then
    break
  fi
  sleep 0.5
done

if ! curl -fsS http://127.0.0.1:18092/v1/market/health >/dev/null 2>&1; then
  echo "gm-market 未通过本机健康检查；查看：journalctl -u gm-market -n 100 --no-pager" >&2
  exit 1
fi

echo
echo "安装完成。"
echo "  二进制：/opt/gm-market/gm-market"
echo "  数据目录：/var/lib/gm-market"
echo "  环境文件：/etc/gm-market.env（含管理员令牌）"
echo "  站点：https://${DOMAIN}/market"
echo "  API：https://${DOMAIN}/v1/market"
echo "  服务：systemctl status gm-market"
echo "  日志：journalctl -u gm-market -f"
echo
echo "查看管理员令牌：sudo sed -n 's/^GM_MARKET_ADMIN_TOKEN=//p' /etc/gm-market.env"
