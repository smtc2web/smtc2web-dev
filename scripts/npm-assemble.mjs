#!/usr/bin/env node
// 组装 npm 发布目录：npm-dist/
//   npm-dist/pkg-<platform>/  各平台二进制包
//   npm-dist/main/            主包（含启动器与 optionalDependencies）
//
// 版本来源：环境变量 NPM_VERSION（CI 里传标签名，如 v0.1.2），
// 缺省时回退到 Cargo.toml 的 package.version。两者不一致会直接报错。

import { cp, mkdir, rm, writeFile, chmod } from "node:fs/promises";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const npmSrc = path.join(root, "npm");
const outDir = path.join(root, "npm-dist");
const artifactsDir = path.join(root, "artifacts");

const PLATFORMS = [
  { key: "linux-x64", pkg: "@smtc2web/dev-linux-x64", os: "linux", cpu: "x64", binary: "smtc2web-dev" },
  { key: "linux-arm64", pkg: "@smtc2web/dev-linux-arm64", os: "linux", cpu: "arm64", binary: "smtc2web-dev" },
  { key: "win32-x64", pkg: "@smtc2web/dev-win32-x64", os: "win32", cpu: "x64", binary: "smtc2web-dev.exe" },
  { key: "win32-arm64", pkg: "@smtc2web/dev-win32-arm64", os: "win32", cpu: "arm64", binary: "smtc2web-dev.exe" },
];

const REPO = { type: "git", url: "git+https://github.com/smtc2web/smtc2web-dev.git" };

function readCargoVersion() {
  const toml = readFileSync(path.join(root, "Cargo.toml"), "utf8");
  const start = toml.indexOf("[package]");
  if (start === -1) throw new Error("Cargo.toml 缺少 [package] 段");
  const section = toml.slice(start + "[package]".length);
  const nextSection = section.search(/^\[/m);
  const pkgSection = nextSection === -1 ? section : section.slice(0, nextSection);
  const m = pkgSection.match(/^\s*version\s*=\s*"([^"]+)"/m);
  if (!m) throw new Error("Cargo.toml 的 [package] 段缺少 version");
  return m[1];
}

const cargoVersion = readCargoVersion();
const rawVersion = (process.env.NPM_VERSION || cargoVersion).trim();
const version = rawVersion.replace(/^v/, "");

if (version !== cargoVersion) {
  console.error(
    `版本不一致：标签/${"NPM_VERSION"} 为 "${version}"，但 Cargo.toml 为 "${cargoVersion}"。\n` +
      "发布前请把 Cargo.toml（以及 Cargo.lock）的版本同步为即将发布的版本。"
  );
  process.exit(1);
}

function writeJson(file, obj) {
  return writeFile(file, JSON.stringify(obj, null, 2) + "\n");
}

await rm(outDir, { recursive: true, force: true });
await mkdir(outDir, { recursive: true });

const license = path.join(root, "LICENSE");

// ---- 平台包 ----
for (const p of PLATFORMS) {
  const srcBinary = path.join(artifactsDir, `binary-${p.key}`, p.binary);
  if (!existsSync(srcBinary)) {
    console.error(`缺少构建产物：${srcBinary}（应来自 build 任务上传的 binary-${p.key}）`);
    process.exit(1);
  }

  const dir = path.join(outDir, `pkg-${p.key}`);
  await mkdir(dir, { recursive: true });
  await cp(srcBinary, path.join(dir, p.binary));
  // GitHub Actions 下载 artifact 会丢失可执行位，显式补回，
  // 否则安装后启动会报 EACCES。npm tarball 会保留 0755。
  await chmod(path.join(dir, p.binary), 0o755);
  if (existsSync(license)) await cp(license, path.join(dir, "LICENSE"));

  await writeJson(path.join(dir, "package.json"), {
    name: p.pkg,
    version,
    description: `smtc2web-dev 的 ${p.os}-${p.cpu} 预编译二进制（由 @smtc2web/dev 自动选用）`,
    os: [p.os],
    cpu: [p.cpu],
    files: [p.binary],
    license: "MIT",
    repository: REPO,
    preferUnplugged: true,
  });
  console.log(`已组装 ${p.pkg}@${version} <- ${srcBinary}`);
}

// ---- 主包 ----
const mainDir = path.join(outDir, "main");
await mkdir(path.join(mainDir, "bin"), { recursive: true });
const mainPkg = JSON.parse(readFileSync(path.join(npmSrc, "package.json"), "utf8"));
mainPkg.version = version;
mainPkg.optionalDependencies = Object.fromEntries(PLATFORMS.map((p) => [p.pkg, version]));

await cp(path.join(npmSrc, "bin", "smtc2web-dev.js"), path.join(mainDir, "bin", "smtc2web-dev.js"));
await chmod(path.join(mainDir, "bin", "smtc2web-dev.js"), 0o755);
if (existsSync(path.join(npmSrc, "README.md"))) {
  await cp(path.join(npmSrc, "README.md"), path.join(mainDir, "README.md"));
}
if (existsSync(license)) await cp(license, path.join(mainDir, "LICENSE"));
await writeJson(path.join(mainDir, "package.json"), mainPkg);

console.log(`已组装 ${mainPkg.name}@${version}（optionalDependencies: ${PLATFORMS.length} 个平台包）`);
console.log("完成，输出目录：npm-dist/");
