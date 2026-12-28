#!/bin/bash
# 启动 LX Music 并在浏览器里打开。关闭这个窗口就会退出程序。
cd "$(dirname "$0")" || exit 1
(for _ in $(seq 50); do curl -fs http://127.0.0.1:19520/health >/dev/null && open http://127.0.0.1:19520 && break; sleep 0.2; done) &
exec ./lx-harness --headless --web --bind 127.0.0.1:19520
