# smtc2web-dev

一个为 smtc2web 环境开发的命令行工具：

- **`init`**：用主流前端框架初始化一个 smtc2web 主题项目；
- **预览服务器**（默认命令）：把主题目录跑起来，并实时注入正在播放的媒体信息。

## 安装

```bash
cargo install --git https://github.com/smtc2web/smtc2web-dev.git
```

## 快速开始

```bash
# 1. 用 Vue 3 + Vite 生成一个主题（也可以选 react / svelte / next / astro / nuxt）
smtc2web-dev init vue my-theme
cd my-theme

# 2. 安装依赖
pnpm install        # 或 npm install / yarn / bun

# 3. 启动预览（同时启动框架 dev server，并反向代理 /api/now）
smtc2web-dev --dev
```

浏览器打开 <http://127.0.0.1:3031> 即可看到页面随当前播放的媒体实时更新。

## init

用框架**官方脚手架**生成基础项目，再补上 smtc2web 需要的文件：

| 模板 | 脚手架 | 示例代码入口 |
| --- | --- | --- |
| `vue`（默认） | `create-vite`（`vue-ts`） | `src/App.vue` |
| `react` | `create-vite`（`react-ts`） | `src/App.tsx` |
| `svelte` | `create-vite`（`svelte-ts`） | `src/App.svelte` |
| `next` | `create-next-app`（App Router） | `app/page.tsx` |
| `astro` | `create-astro`（minimal） | `src/pages/index.astro` |
| `nuxt` | `create-nuxt`（minimal） | `app/app.vue` |

生成的内容：

- `theme.toml`：主题清单，含 smtc2web 必需的 `[smtc2web.theme]` 配置节；
- `src/lib/smtc2web.ts`：读取 `GET /api/now` 的客户端（`watchNow` / `fetchNow` / `applyFontFamily`），是主题获取播放数据的唯一入口；
- 各框架的示例组件与样式：背景透明、贴合浏览器源尺寸，可直接改成自己的样子；
- `README.md`、以及 `package.json` 里的 `smtc2web:dev` 脚本。

### 用法

```bash
smtc2web-dev init                       # 在当前目录生成 Vue 主题
smtc2web-dev init react my-theme        # 在新目录生成 React 主题
smtc2web-dev init next --name 我的主题   # 指定写进 theme.toml 的主题名
smtc2web-dev init --dev                 # 初始化后立即启动预览服务器
```

常用选项：

| 选项 | 说明 |
| --- | --- |
| `--name <NAME>` | 主题名（`theme.toml` 的 `name`），默认 `my-theme` |
| `--author <AUTHOR>` | 作者，默认取当前系统用户名 |
| `--no-scaffold` | 不跑脚手架，只生成 smtc2web 文件 |
| `--in-place` | 在目标目录内直接跑脚手架（适用于目录里已有文件的情况） |
| `--overwrite` | 覆盖已存在的示例文件，原文件备份到 `.smtc2web-init-backup/<时间戳>/` |
| `--dev` | 初始化完成后直接启动预览服务器 |
| `-- <ARGS>` | 原样追加给脚手架命令的额外参数 |

### 行为说明

- **默认在临时目录生成再合并**，避免脚手架把已有文件写乱；目录已经存在时尤其推荐这种用法。
- **不会覆盖你的代码**：已存在的文件默认跳过（`--overwrite` 才覆盖，且会先备份）。
  唯一例外是本次脚手架刚生成的示例文件，它们会被 smtc2web 版本替换。
- **重复执行是安全的**：目录里已经有 `theme.toml` 时会跳过脚手架，只补全缺失的文件，
  不会改动你已经改过的 `theme.toml` / 示例代码。
- **失败可降级**：脚手架装不上或没网时，仍然会生成可以打开的 smtc2web 主题文件，
  并提示你稍后手动执行脚手架命令。
- 脚手架不会自动安装依赖，`init` 结束后按提示执行一次包管理器安装即可。

## 预览服务器

```bash
smtc2web-dev [PATH] [OPTIONS]
```

- 有框架项目时：启动框架 dev server（Vite / Next / Nuxt …），并把除 `/api/now` 外的请求反向代理过去（含 WebSocket HMR）；
- 只有 `index.html` 时：以静态模式提供文件，并通过 SSE 在文件变化时自动刷新页面；
- 无论哪种模式都会提供 `GET /api/now`，返回当前播放信息（字段与 smtc2web 一致）。

## 帮助

```log
smtc2web 主题命令行工具：预览服务器与项目初始化

Usage: smtc2web-dev [OPTIONS] [PATH]
       smtc2web-dev <COMMAND>

Commands:
  init  用主流前端框架初始化一个 smtc2web 主题项目
  help  Print this message or the help of the given subcommand(s)

Arguments:
  [PATH]  主题目录（需包含 theme.toml） [default: .]

Options:
  -P, --port <PORT>
          监听端口 [default: 3031]
      --host <HOST>
          监听地址 [default: 127.0.0.1]
      --no-open
          不自动打开浏览器
      --vite
          强制使用 Vite 模式（等价于 --framework vite）
      --vite-port <VITE_PORT>
          底层框架 dev server 的内部端口 [default: 5173]
      --framework <FRAMEWORK>
          底层框架：auto / none / vite / next / nuxt / astro / svelte / webpack / vue-cli / angular / script [default: auto]
      --process-filter <PROCESS_FILTER>
          媒体进程过滤规则（默认读取 smtc2web 的 config.toml，再退回 "*"）
  -h, --help
          Print help
  -V, --version
          Print version
```

```log
Usage: smtc2web-dev init [OPTIONS] [FRAMEWORK] [DIR] [-- <ARGS>...]

Arguments:
  [FRAMEWORK]  框架模板（省略时用 vue） [possible values: vue, react, svelte, next, astro, nuxt]
  [DIR]        项目目录（默认为当前目录）
  [ARGS]...    直接传给脚手架命令的额外参数，用 `--` 分隔

Options:
      --name <NAME>      主题名写入 theme.toml 的 name 字段
      --author <AUTHOR>  主题作者，默认取当前系统用户名
      --no-scaffold      不执行框架脚手架，只生成 smtc2web 主题文件
      --in-place         在目标目录内直接执行脚手架（目录里的已有文件不会被删除）
      --overwrite        覆盖已存在的示例文件（覆盖前会备份到 .smtc2web-init-backup/）
      --dev              初始化完成后立即启动预览服务器
  -h, --help             Print help
```
