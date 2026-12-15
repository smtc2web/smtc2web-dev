# @smtc2web/dev

smtc2web 主题命令行工具：`init` 初始化主题项目、`bundle` 打包主题、默认命令启动实时预览服务器。

## 安装

```bash
npm install -g @smtc2web/dev
# 或
pnpm add -g @smtc2web/dev
```

安装后会得到 `smtc2web-dev` 命令。也可以通过 `npx @smtc2web/dev --help` 直接运行。

本包按平台分发预编译二进制，支持：

| 平台 | 包 |
| --- | --- |
| Linux x64 | `@smtc2web/dev-linux-x64` |
| Linux arm64 | `@smtc2web/dev-linux-arm64` |
| Windows x64 | `@smtc2web/dev-win32-x64` |
| Windows arm64 | `@smtc2web/dev-win32-arm64` |

正在播放信息在 Windows（系统 SMTC）与 Linux（MPRIS / D-Bus）上采集；
macOS 上 `init` / `bundle` / `mcp` 一切正常，只有 `/api/now` 没有播放数据。

其他平台请从源码安装：

```bash
cargo install --git https://github.com/smtc2web/smtc2web-dev.git
```

## 用法

```bash
smtc2web-dev init vue my-theme   # 生成主题
cd my-theme && pnpm install
smtc2web-dev --dev               # 启动预览
smtc2web-dev bundle dist         # 打包主题
```

完整文档见 <https://github.com/smtc2web/smtc2web-dev#readme>。
