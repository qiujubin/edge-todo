#!/bin/sh
# 边芽服务端一键部署（在服务器上、于本文件所在目录执行）
# 用法：sh deploy.sh
set -e
DIR=/data/disk/edgesprout
mkdir -p "$DIR"
cp edgesprout-server "$DIR/"
chmod +x "$DIR/edgesprout-server"
cp edgesprout.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now edgesprout
sleep 1
systemctl status edgesprout --no-pager | head -6
echo "--- 本地探活:"
curl -s http://127.0.0.1:8540/api/ping && echo
echo "--- token（客户端配置用）:"
cat "$DIR/token.txt"
