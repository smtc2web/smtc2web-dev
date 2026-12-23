# smtc2web-dev

一个为 smtc2web 环境开发的命令行工具：

- **`init`**：用主流前端框架初始化一个 smtc2web 主题项目；
- **`bundle`**：把构建好的主题目录打包成可上传的 zip；
- **`mcp`**：以 MCP（Model Context Protocol）服务端模式运行，供 AI 客户端调用；
- **预览服务器**（默认命令）：把主题目录跑起来，并实时注入正在播放的媒体信息。

## 语言 / Language

命令行界面支持中文与英文；**英文是规范语言，也是无法识别语言时的默认语言**。
生效顺序：`--lang` / `-L` > `SMTC2WEB_LANG` > `LC_ALL` / `LC_MESSAGES` / `LANG` / `LANGUAGE`。
`zh*` 区域自动使用中文，其他区域（含 `C` / `POSIX`）使用英文。

```bash
smtc2web-dev --lang en --help              # 英文帮助
smtc2web-dev init --lang zh --help         # 中文帮助（子命令后也可指定）
SMTC2WEB_LANG=en smtc2web-dev init         # 用环境变量指定
smtc2web-dev -L zh bundle                  # 中文打包输出
```

语言参数在 clap 解析前处理，因此不会出现在 `--help` 的 Options 列表里；
帮助文本末尾会提示可用的切换方式。切换语言会影响帮助、日志、运行结果以及
`init` 生成的 README / AGENTS.md / theme.toml 描述；模板源码中的示例代码文字保持不变。

## 安装

通过 npm（自动选用当前平台的预编译二进制，支持 Linux x64/arm64、Windows x64/arm64）：

```bash
npm install -g @smtc2web/dev
# 或 pnpm add -g @smtc2web/dev
```

通过 Cargo 安装（已发布到 crates.io）：

```bash
cargo install smtc2web-dev
```

或直接从源码安装：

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

# 3. 启动预览（同时启动框架 dev server，提供 /api/now 与 SSE 并反向代理其余请求）
smtc2web-dev --dev

# 4. 构建并打包成可上传的 zip
pnpm build
smtc2web-dev bundle       # 自动探测 dist/，输出 <主题名>.zip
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

- `public/theme.toml`：主题清单，含 smtc2web 必需的 `[smtc2web.theme]` 配置节；构建时复制到产物根目录；
- `.gitignore`：忽略依赖、构建产物与环境变量等常见文件（脚手架已生成时合并，不覆盖你的规则）；
- `src/lib/smtc2web.ts`：读取播放数据的客户端（`watchNow` / `fetchNow` / `applyFontFamily`），是主题获取播放数据的唯一入口；`--type sse`（默认）生成 `GET /api/now/stream` 的 SSE 实时推送示例（旧版 smtc2web 自动回退轮询），`--type json` 生成 `GET /api/now` 轮询示例；
- 各框架的示例组件与样式：背景透明、贴合浏览器源尺寸，可直接改成自己的样子；
- `README.md` 与 `AGENTS.md`（给 AI 编码代理看的主题开发约定），以及 `package.json` 里的 `smtc2web:dev` 脚本；
- 自动执行 `git init` 创建 Git 仓库（已有仓库时保持原样，未安装 Git 时仅警告不中断）。

### 用法

```bash
smtc2web-dev init                                   # 在当前目录生成 Vue 主题（默认 SSE）
smtc2web-dev init my-theme --template react          # 在新目录生成 React 主题
smtc2web-dev init --template next --name 我的主题     # 指定写进 theme.toml 的主题名
smtc2web-dev init --type json                       # 改用 JSON 轮询示例代码（/api/now）
smtc2web-dev init --dev                             # 初始化后立即启动预览服务器
```

常用选项：

| 选项 | 说明 |
| --- | --- |
| `--template <FRAMEWORK>` | 框架模板：`vue`（默认）/ `react` / `svelte` / `next` / `astro` / `nuxt` |
| `--name <NAME>` | 主题名（`theme.toml` 的 `name`），默认取项目目录名 |
| `--author <AUTHOR>` | 作者，默认取当前系统用户名 |
| `--type <sse\|json>` | 播放数据获取方式：`sse`（默认，订阅 `/api/now/stream`，旧版自动回退轮询）或 `json`（轮询 `/api/now`） |
| `--no-scaffold` | 不跑脚手架，只生成 smtc2web 文件 |
| `--in-place` | 在目标目录内直接跑脚手架（适用于目录里已有文件的情况） |
| `--overwrite` | 覆盖已存在的示例文件，原文件备份到 `.smtc2web-init-backup/<时间戳>/` |
| `--dev` | 初始化完成后直接启动预览服务器 |
| `-- <ARGS>` | 原样追加给脚手架命令的额外参数 |

### 行为说明

- **默认在临时目录生成再合并**，避免脚手架把已有文件写乱；目录已经存在时尤其推荐这种用法。
- **不会覆盖你的代码**：已存在的文件默认跳过（`--overwrite` 才覆盖，且会先备份）。
  唯一例外是本次脚手架刚生成的示例文件，它们会被 smtc2web 版本替换。
- **重复执行是安全的**：目录里已经有 `public/theme.toml` 时会跳过脚手架，只补全缺失的文件，
  不会改动你已经改过的 `theme.toml` / 示例代码。
- **失败可降级**：脚手架装不上或没网时，仍然会生成可以打开的 smtc2web 主题文件，
  并提示你稍后手动执行脚手架命令。
- **自动初始化 Git 仓库**：初始化完成后会在主题目录执行 `git init`；目录里已有仓库时跳过。
- 脚手架不会自动安装依赖，`init` 结束后按提示执行一次包管理器安装即可。

## bundle

把**构建产物**打包成 zip 主题文件，可以直接上传到 smtc2web 的主题页：

```bash
pnpm build                # 先构建（Vite 输出 dist/，Next 用 out/，Nuxt 用 .output/public/）
smtc2web-dev bundle       # 在项目根执行即可：自动探测构建产物目录，输出 <主题名>.zip
```

Vite 等项目的 `theme.toml` 放在 `public/` 下、构建后才出现在产物根目录，
所以 bundle 按下面的顺序定位要打包的目录：

1. 命令行 `--dist <DIR>` 或 `.smtc2web-bundle.toml` 里的 `dist = "..."` 显式指定的目录；
2. 目录根部已有 `theme.toml`（静态主题，或直接对产物目录执行 `bundle dist`）；
3. 自动探测 `dist/`、`build/`、`out/`、`.output/public/` 下含 `theme.toml` 的目录；
4. 都没找到但存在 `public/theme.toml` 时，提示先构建。

常用选项：

| 选项 | 说明 |
| --- | --- |
| `[DIR]` | 要打包的目录，默认 `.`；根部没有 `theme.toml` 时自动探测其中的构建产物目录 |
| `--dist <DIR>` | 显式指定构建产物目录（相对 `DIR`），覆盖自动探测 |
| `-o, --output <PATH>` | 输出路径；以 `.zip` 结尾视为文件，否则视为目录（目录内用默认文件名） |
| `--force` | 覆盖已存在的 zip |
| `--exclude <GLOB>` | 额外排除的文件（可重复），例如 `--exclude "*.map"` |
| `--no-default-excludes` | 关闭默认排除，保留 `.git`、`node_modules`、锁定文件等 |

默认排除的内容（`--no-default-excludes` 可关闭）：

```text
.git/  .github/  node_modules/  .DS_Store  Thumbs.db
*.map  package.json  package-lock.json  yarn.lock  pnpm-lock.yaml  bun.lock  bun.lockb
```

另外始终排除 `.smtc2web-init-backup/` 和 `.smtc2web-bundle.toml`。

需要自定义时，在主题根目录放一个 `.smtc2web-bundle.toml`：

```toml
exclude = ["*.ts", "src"]   # 额外排除的 glob（相对主题目录）
no_default_excludes = true  # 可选：关闭默认排除
dist = "dist"               # 可选：构建产物目录
```

glob 规则与 `.gitignore` 接近：`*` 匹配任意层级中的任意字符、`?` 匹配单个字符、
`**` 匹配任意层级，末尾带 `/` 的规则只排除目录。

**zip 结构与 smtc2web 导入一致**：smtc2web 要求主题包"有且只有一个根文件夹"，
且 `<根文件夹>/theme.toml` 必须存在并包含 `[smtc2web.theme]` 配置节，安装后的
主题目录名取自 zip 文件名（去扩展名）。因此打包时所有条目统一放进一个与 zip
同名的根文件夹；默认包名只取主题名、**不带版本号**，升级时重新导入同名包即可
原地替换。例如 `my-theme.zip`：

```text
my-theme/
├── theme.toml
├── index.html
└── assets/app.js
```

## 预览服务器

```bash
smtc2web-dev [PATH] [OPTIONS]
```

- 有框架项目时：启动框架 dev server（Vite / Next / Nuxt …），并把除 `/api/now`、`/api/now/stream` 外的请求反向代理过去（含 WebSocket HMR）；
- 只有 `index.html` 时：以静态模式提供文件，并通过 SSE 在文件变化时自动刷新页面；
- 无论哪种模式都会提供 `GET /api/now` 与 SSE 端点 `GET /api/now/stream`（事件 `now`，data 与 `/api/now` 一致），返回当前播放信息（字段与 smtc2web 一致）。

### 播放信息来源与平台支持

正在播放的数据由 [mediacollector](https://github.com/smtc2web/mediacollector) 采集：
它在 Windows 上读取系统 SMTC，在 Linux 上读取 MPRIS（D-Bus），并统一成同一套会话、
播放状态与封面接口，本工具不再自己实现这两条协议。

| 平台 | 支持情况 | 采集节奏 |
| --- | --- | --- |
| Windows x64 / arm64 | ✅ SMTC | 订阅系统会话事件即时唤醒，另有轮询兜底 |
| Linux x64 / arm64 | ✅ MPRIS（D-Bus） | 播放中约 500 ms、空闲约 1 s 轮询一次 |
| macOS | ❌ 无播放数据 | `/api/now` 返回默认空 `Song`，其余功能不受影响 |

封面只在库已读出图片字节时内嵌成 `album_art` 的 data URI（单张上限 10 MiB）；
播放器只给出远程 `http(s)` 封面地址时不会抓取，此时 `album_art` 为空。

Linux 运行时依赖 `libdbus-1.so.3` 与一个 D-Bus 会话总线（桌面发行版默认就有）；
从源码编译（`cargo install smtc2web-dev`）还需要开发包与 `pkg-config`：

```bash
# Debian / Ubuntu
sudo apt install libdbus-1-dev pkg-config
```

npm 分发的 Linux 预编译包是 `*-linux-gnu` 动态链接二进制，没有把 D-Bus 静态打进去。

## MCP 服务

`mcp` 子命令以 stdio 方式启动一个 [MCP](https://modelcontextprotocol.io) 服务端，
供支持 MCP 的 AI 客户端（Claude Desktop、Cursor、Cline 等）调用本工具的能力。

```bash
smtc2web-dev mcp
```

客户端配置示例：

```json
{
  "mcpServers": {
    "smtc2web-dev": {
      "command": "smtc2web-dev",
      "args": ["mcp"]
    }
  }
}
```

暴露的工具：

| 工具 | 说明 |
| --- | --- |
| `list_templates` | 列出 init 支持的框架模板 |
| `init_theme` | 初始化主题项目（参数同 `init`） |
| `bundle_theme` | 把主题目录打包成 zip（参数同 `bundle`） |
| `get_theme_info` | 读取 `theme.toml` 的名称/版本/作者 |
| `get_now_playing` | 获取当前播放的媒体信息（同 `/api/now`） |

说明：

- 协议消息走 stdout、日志走 stderr，不会污染协议流；
- 启动时会拉起后台媒体线程，`get_now_playing` 读取其实时状态；
- `--process-filter` 可指定媒体进程过滤规则，默认读取 smtc2web 的 `config.toml`。

## 帮助

以下为 zh 区域（当前环境 `LANG=zh_CN.UTF-8`）下的输出；用 `--lang en` 或
`SMTC2WEB_LANG=en` 即可得到对应的英文帮助与提示。

```log
smtc2web 主题命令行工具：预览服务器、项目初始化与打包

Usage: smtc2web-dev [OPTIONS] [PATH]
       smtc2web-dev <COMMAND>

Commands:
  init    用主流前端框架初始化一个 smtc2web 主题项目
  bundle  把构建好的主题目录打包成可上传的 zip 主题文件
  mcp     启动 MCP（Model Context Protocol）服务端（stdio），供 AI 客户端调用
  help    Print this message or the help of the given subcommand(s)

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
Usage: smtc2web-dev init [OPTIONS] [DIR] [-- <ARGS>...]

Arguments:
  [DIR]      项目目录（默认为当前目录）
  [ARGS]...  直接传给脚手架命令的额外参数，用 `--` 分隔

Options:
      --template <FRAMEWORK>  框架模板（默认 vue） [default: vue] [possible values: vue, react, svelte, next, astro, nuxt]
      --name <NAME>           主题名写入 theme.toml 的 name 字段（默认取项目目录名）
      --author <AUTHOR>       主题作者，默认取当前系统用户名
      --type <TYPE>           主题数据类型：sse（EventSource /api/now/stream）或 json（/api/now 轮询）（默认 sse） [default: sse] [possible values: sse, json]
      --no-scaffold           不执行框架脚手架，只生成 smtc2web 主题文件
      --in-place              在目标目录内直接执行脚手架（目录里的已有文件不会被删除）
      --overwrite             覆盖已存在的示例文件（覆盖前会备份到 .smtc2web-init-backup/）
      --dev                   初始化完成后立即启动预览服务器
  -h, --help                  Print help
```

```log
Usage: smtc2web-dev bundle [OPTIONS] [DIR]

Arguments:
  [DIR]  主题目录（默认为当前目录）；目录根部没有 theme.toml 时自动探测构建产物目录（dist/ 等） [default: .]

Options:
  -o, --output <PATH>        输出的 zip 文件（省略时为主题名.zip；以 .zip 结尾时视作文件，否则视作目录）
      --force                覆盖已存在的输出文件
      --exclude <GLOB>       额外排除的 glob 模式（相对主题目录，可重复，例如 --exclude "*.map"）
      --no-default-excludes  不排除任何文件，保留点文件和常见开发产物
      --dist <DIR>           指定要打包的构建产物目录（相对主题目录），覆盖自动探测
  -h, --help                 Print help

始终排除: .smtc2web-init-backup/、.smtc2web-bundle.toml
默认排除（--no-default-excludes 可关闭）:
  .git/  .github/  node_modules/  .DS_Store  Thumbs.db
  *.map  package.json  package-lock.json  yarn.lock  pnpm-lock.yaml  bun.lock  bun.lockb

构建产物解析（theme.toml 放在 public/ 的项目，例如 Vite）:
  显式 --dist / 配置 dist > 自动探测 dist、build、out、.output/public

zip 结构: 所有条目都放在一个与 zip 同名的根文件夹下，
这是 smtc2web 导入主题要求的结构（<根文件夹>/theme.toml …）。
默认包名为 <主题名>.zip、不带版本号：smtc2web 用包名作安装目录名，
重新导入同名包即原地升级。

示例:
  smtc2web-dev bundle                    打包当前项目（自动探测 dist/）
  smtc2web-dev bundle dist               直接打包 dist 目录
  smtc2web-dev bundle --dist static      指定自定义的产物目录
  smtc2web-dev bundle dist -o build/     输出到 build/<主题名>.zip
  smtc2web-dev bundle dist --force       覆盖已存在的 zip
```