#!/usr/bin/env node
"use strict";

// 主包 @smtc2web/dev 的启动器：
// 根据当前平台找到对应的预编译二进制包，把参数原样转发给它。
const { spawn } = require("node:child_process");
const path = require("node:path");
const { constants } = require("node:os");

const PLATFORM = process.platform; // linux | win32 | ...
const ARCH = process.arch; // x64 | arm64 | ...
const PKG = `@smtc2web/dev-${PLATFORM}-${ARCH}`;
const BIN = PLATFORM === "win32" ? "smtc2web-dev.exe" : "smtc2web-dev";

let binPath;
try {
  binPath = path.join(path.dirname(require.resolve(`${PKG}/package.json`)), BIN);
} catch {
  console.error(
    `smtc2web-dev: 没有适用于当前平台 ${PLATFORM}-${ARCH} 的预编译二进制。\n` +
      "支持的平台：linux-x64, linux-arm64, win32-x64, win32-arm64。\n" +
      "也可以改用源码安装：cargo install --git https://github.com/smtc2web/smtc2web-dev.git"
  );
  process.exit(1);
}

// 某些包管理器/产物会丢失可执行位，启动前尽力补回（Windows 上无影响）。
try {
  require("node:fs").chmodSync(binPath, 0o755);
} catch {
  /* 只读文件系统等场景忽略 */
}

const child = spawn(binPath, process.argv.slice(2), { stdio: "inherit" });

for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(signal, () => {
    if (!child.killed) child.kill(signal);
  });
}

child.on("error", (err) => {
  console.error(`smtc2web-dev: 启动失败：${err.message}`);
  process.exit(1);
});

child.on("exit", (code, signal) => {
  // 子进程被信号终止时，按 shell 惯例用 128+信号编号退出，
  // 避免对自身重发信号又被本进程的 handler 捕获。
  if (signal) {
    process.exit(128 + (constants.signals[signal] ?? 0));
  } else {
    process.exit(code ?? 0);
  }
});
