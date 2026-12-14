mod bundle;
mod framework;
mod init;
mod mcp;
mod media;
mod proxy;
mod server;

use clap::{Parser, Subcommand};
use serde::Serialize;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::Duration;
use tokio::sync::broadcast;

/// 判断 PATH 中是否有可执行文件（用于生成 README 里的包管理器命令）。
pub fn has_command(name: &str) -> bool {
    let path = match std::env::var_os("PATH") {
        Some(p) => p,
        None => return false,
    };
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
            .split(';')
            .map(|s| s.to_ascii_lowercase())
            .collect()
    } else {
        Vec::new()
    };
    std::env::split_paths(&path).any(|dir| {
        let base = dir.join(name);
        if base.is_file() {
            return true;
        }
        exts.iter().any(|ext| {
            dir.join(format!("{}{}", name, ext)).is_file()
        })
    })
}

/* ======================== 日志宏（仅 stderr，不落文件） ======================== */

#[macro_export]
macro_rules! log_debug {
    ($($arg:tt)*) => { eprintln!("[DEBUG] {}", format!($($arg)*)) };
}

#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => { eprintln!("[INFO] {}", format!($($arg)*)) };
}

#[macro_export]
macro_rules! log_warn {
    ($($arg:tt)*) => { eprintln!("[WARN] {}", format!($($arg)*)) };
}

#[macro_export]
macro_rules! log_error {
    ($($arg:tt)*) => { eprintln!("[ERROR] {}", format!($($arg)*)) };
}

/* ======================== 媒体数据结构（移植自 smtc2web lib.rs） ======================== */

#[derive(Default, Clone, Serialize, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_art: Option<String>,
    pub position: Option<String>,
    pub duration: Option<String>,
    pub pct: Option<f64>,
    pub is_playing: bool,
    pub last_update: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font_family: String,
}

pub fn format_duration(seconds: u64) -> String {
    let minutes = seconds / 60;
    let secs = seconds % 60;
    format!("{:02}:{:02}", minutes, secs)
}

pub type Shared = Arc<RwLock<Song>>;

pub static CURRENT_APP_ID: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

pub static CURRENT_APP_DISPLAY_NAME: LazyLock<Mutex<String>> =
    LazyLock::new(|| Mutex::new(String::new()));

/* ======================== CLI（严格保留 smtc2web dev 的参数名） ======================== */

#[derive(Parser)]
#[command(
    name = "smtc2web-dev",
    version,
    about = "smtc2web 主题命令行工具：预览服务器、项目初始化与打包",
    // 直接运行 `smtc2web-dev <目录>` 时是预览服务器；子命令是可选的。
    subcommand_negates_reqs = true,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    #[command(flatten)]
    serve: ServeArgs,
}

#[derive(Subcommand)]
enum Command {
    /// 用主流前端框架初始化一个 smtc2web 主题项目
    Init(InitArgs),

    /// 把构建好的主题目录打包成可上传的 zip 主题文件
    Bundle(BundleArgs),

    /// 启动 MCP（Model Context Protocol）服务端（stdio），供 AI 客户端调用
    Mcp(mcp::McpArgs),
}

/// 预览服务器参数。
#[derive(Parser)]
struct ServeArgs {
    /// 监听端口
    #[arg(short = 'P', long, default_value_t = 3031)]
    port: u16,

    /// 监听地址
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    /// 不自动打开浏览器
    #[arg(long)]
    no_open: bool,

    /// 强制使用 Vite 模式（等价于 --framework vite）
    #[arg(long)]
    vite: bool,

    /// 底层框架 dev server 的内部端口
    #[arg(long = "vite-port", default_value_t = 5173)]
    vite_port: u16,

    /// 底层框架：auto / none / vite / next / nuxt / astro / svelte / webpack / vue-cli / angular / script
    #[arg(long, default_value = "auto")]
    framework: String,

    /// 媒体进程过滤规则（默认读取 smtc2web 的 config.toml，再退回 "*"）
    #[arg(long)]
    process_filter: Option<String>,

    /// 主题目录（需包含 theme.toml）
    #[arg(default_value = ".")]
    path: PathBuf,
}

/// `init` 子命令参数。
#[derive(Parser)]
#[command(
    about = "用主流前端框架初始化一个 smtc2web 主题项目",
    after_help = INIT_AFTER_HELP
)]
pub struct InitArgs {
    /// 框架模板（默认 vue）
    #[arg(
        long,
        value_name = "FRAMEWORK",
        value_parser = ["vue", "react", "svelte", "next", "astro", "nuxt"],
        default_value = "vue"
    )]
    template: String,

    /// 项目目录（默认为当前目录）
    #[arg(value_name = "DIR")]
    path: Option<PathBuf>,

    /// 主题名写入 theme.toml 的 name 字段（默认取项目目录名）
    #[arg(long)]
    name: Option<String>,

    /// 主题作者，默认取当前系统用户名
    #[arg(long)]
    author: Option<String>,

    /// 不执行框架脚手架，只生成 smtc2web 主题文件
    #[arg(long)]
    no_scaffold: bool,

    /// 在目标目录内直接执行脚手架（目录里的已有文件不会被删除）
    #[arg(long)]
    in_place: bool,

    /// 覆盖已存在的示例文件（覆盖前会备份到 .smtc2web-init-backup/）
    #[arg(long)]
    overwrite: bool,

    /// 初始化完成后立即启动预览服务器
    #[arg(long)]
    dev: bool,

    /// 直接传给脚手架命令的额外参数，用 `--` 分隔
    #[arg(last = true, value_name = "ARGS")]
    extra_args: Vec<String>,
}

const INIT_AFTER_HELP: &str = "\
框架模板（用 --template 选择，默认 vue）:
  vue      Vue 3 + Vite
  react    React + Vite
  svelte   Svelte + Vite
  next     Next.js（App Router）
  astro    Astro
  nuxt     Nuxt

示例:
  smtc2web-dev init                                  在当前目录生成 Vue 主题
  smtc2web-dev init my-theme --template react         在新目录 my-theme 中生成 React 主题
  smtc2web-dev init --template next --name 我的主题    指定写入 theme.toml 的主题名
  smtc2web-dev init . --template vue --in-place       在已有 Vite 项目中补全主题文件
  smtc2web-dev init --dev                            初始化并立即启动预览服务器";

/// `bundle` 子命令参数。
#[derive(Parser)]
#[command(
    about = "把构建好的主题目录打包成可上传的 zip 主题文件",
    after_help = BUNDLE_AFTER_HELP
)]
pub struct BundleArgs {
    /// 主题目录（需包含 theme.toml，通常是项目构建后的 dist/ 等目录）
    #[arg(value_name = "DIR", default_value = ".")]
    path: PathBuf,

    /// 输出的 zip 文件（省略时为主题名-版本.zip；以 .zip 结尾时视作文件，否则视作目录）
    #[arg(short, long, value_name = "PATH")]
    output: Option<PathBuf>,

    /// 覆盖已存在的输出文件
    #[arg(long)]
    force: bool,

    /// 额外排除的 glob 模式（相对主题目录，可重复，例如 --exclude "*.map"）
    #[arg(long, value_name = "GLOB")]
    exclude: Vec<String>,

    /// 不排除任何文件，保留点文件和常见开发产物
    #[arg(long)]
    no_default_excludes: bool,
}

const BUNDLE_AFTER_HELP: &str = "\
始终排除: .smtc2web-init-backup/、.smtc2web-bundle.toml
默认排除（--no-default-excludes 可关闭）:
  .git/  .github/  node_modules/  .DS_Store  Thumbs.db
  *.map  package.json  package-lock.json  yarn.lock  pnpm-lock.yaml  bun.lock  bun.lockb

在主题目录放一个 .smtc2web-bundle.toml 可以自定义排除规则:
  exclude = [\"*.ts\", \"src\"]   # 额外排除（glob）
  no_default_excludes = true    # 可选：关闭默认排除

示例:
  smtc2web-dev bundle                    打包当前目录
  smtc2web-dev bundle dist               打包 dist 目录
  smtc2web-dev bundle dist -o build/     输出到 build/<主题名>-<版本>.zip
  smtc2web-dev bundle dist --force       覆盖已存在的 zip";

/* ======================== 主题信息 ======================== */

pub(crate) fn parse_theme_info(theme_dir: &Path) -> Option<(String, String, String)> {
    let theme_toml = theme_dir.join("theme.toml");
    let content = std::fs::read_to_string(&theme_toml).ok()?;
    let toml_value: toml::Value = toml::from_str(&content).ok()?;
    let theme_section = toml_value
        .get("smtc2web")
        .and_then(|s| s.get("theme"))
        .unwrap_or(&toml_value);

    Some((
        theme_section
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown")
            .to_string(),
        theme_section
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("0.0.0")
            .to_string(),
        theme_section
            .get("author")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown")
            .to_string(),
    ))
}

/// 复用 smtc2web 主程序的进程过滤规则（只读这一个字段，不移植整个 config.rs）
pub(crate) fn config_process_filter() -> Option<String> {
    let path = dirs::config_dir()?.join("smtc2web").join("config.toml");
    let content = std::fs::read_to_string(path).ok()?;
    let value: toml::Value = toml::from_str(&content).ok()?;
    value
        .get("process_filter")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/* ======================== 媒体线程（移植自 dev.rs dev_media_worker） ======================== */

pub(crate) fn media_worker(state: Shared, process_filter: String) {
    #[cfg(target_os = "windows")]
    {
        if let Err(e) = media::smtc::run_event_driven(state, &process_filter) {
            eprintln!("错误: Dev media event worker failed: {}", e);
            log_error!("Dev media event worker failed: {}", e);
        }
    }

    #[cfg(target_os = "linux")]
    {
        use media::MediaSession;
        let session = match media::PlatformSession::new(&process_filter) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("错误: 创建媒体会话失败: {}", e);
                log_error!("创建媒体会话失败: {}", e);
                return;
            }
        };

        media::poll_media_loop(&session, &state, &CURRENT_APP_ID, &CURRENT_APP_DISPLAY_NAME);
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (state, process_filter);
    }
}

async fn wait_child(dev: &mut Option<framework::DevServer>) {
    match dev {
        Some(d) => {
            let _ = d.child.wait().await;
        }
        None => std::future::pending::<()>().await,
    }
}

/* ======================== 主入口（移植自 dev.rs run） ======================== */

fn main() {
    let cli = Cli::parse();

    // 预览服务器需要 tokio 运行时；init 本身是同步的，但它的 `--dev` 会启动服务器，
    // 因此在 init 分支里按需创建运行时（不能嵌套在已有运行时里）。
    match cli.command {
        Some(Command::Init(args)) => run_init(args),
        Some(Command::Bundle(args)) => run_bundle(args),
        Some(Command::Mcp(args)) => mcp::run(args),
        None => run_server(cli.serve),
    }
}

/// 在独立的 tokio 运行时上启动预览服务器并阻塞到它退出。
fn run_server(args: ServeArgs) {
    let rt = tokio::runtime::Runtime::new().expect("无法创建 tokio 运行时");
    rt.block_on(serve(args));
}

/// 执行 `init`：生成主题项目，可选地初始化后直接启动预览。
fn run_init(args: InitArgs) {
    let template_id = args.template.as_str();
    let Some(template) = init::Template::by_id(template_id) else {
        eprintln!("错误: 未知的框架模板 '{}'", template_id);
        std::process::exit(2);
    };

    let dir = args.path.unwrap_or_else(|| PathBuf::from("."));
    let overwrite: Vec<&'static str> = if args.overwrite {
        template.files.iter().map(|f| f.path).collect()
    } else {
        Vec::new()
    };

    println!("smtc2web-dev init - 初始化 {} 主题", template.id);
    println!("  目录: {}", dir.display());
    println!();

    let result = init::run(
        &dir,
        &init::InitOptions {
            template,
            name: args.name.as_deref(),
            author: args.author.as_deref(),
            overwrite: &overwrite,
            in_place: args.in_place,
            no_scaffold: args.no_scaffold,
            extra_args: &args.extra_args,
        },
    );

    let outcome = match result {
        Ok(o) => o,
        Err(e) => {
            eprintln!();
            eprintln!("错误: {}", e);
            std::process::exit(1);
        }
    };

    println!();
    println!("{} 主题初始化完成", "=".repeat(40));
    println!("  目录:   {}", outcome.dir.display());
    println!("  框架:   {}", outcome.template.id);
    println!(
        "  脚手架: {}",
        if outcome.scaffolded {
            "已生成"
        } else {
            "未执行（仅补全 smtc2web 主题文件）"
        }
    );
    println!("  文件:   {} 个", outcome.written.len());
    if !outcome.overwritten.is_empty() {
        println!("  覆盖:   {} 个文件", outcome.overwritten.len());
        for path in &outcome.overwritten {
            println!("          - {}", path);
        }
    }
    if let Some(backup) = &outcome.backup_dir {
        println!("  备份:   原文件已备份到 {}", backup.display());
    }
    println!();
    println!("下一步:");
    if !outcome.scaffolded && !args.no_scaffold {
        println!("  1. 手动执行脚手架命令（见上方日志），或重新运行本命令");
        println!("  2. 安装依赖并启动预览:");
    } else {
        println!("  1. 安装依赖并启动预览:");
    }
    println!("       cd {}", outcome.dir.display());
    println!("       {}", package_manager_commands().1);
    println!("       smtc2web-dev --dev");

    if args.dev {
        println!();
        println!("--dev 已指定，正在启动预览服务器...");
        run_server(ServeArgs {
            port: 3031,
            host: "127.0.0.1".to_string(),
            no_open: false,
            vite: false,
            vite_port: 5173,
            framework: "auto".to_string(),
            process_filter: None,
            path: outcome.dir,
        });
    }
}

/* ======================== bundle ======================== */

/// 执行 `bundle`：把主题目录打包成 zip 并打印结果。
fn run_bundle(args: BundleArgs) {
    println!("smtc2web-dev bundle - 打包主题");
    println!("  目录: {}", args.path.display());
    println!();

    let result = bundle::run(
        &args.path,
        &bundle::BundleOptions {
            output: args.output.as_deref(),
            force: args.force,
            excludes: &args.exclude,
            no_default_excludes: args.no_default_excludes,
        },
    );

    let outcome = match result {
        Ok(o) => o,
        Err(e) => {
            eprintln!();
            eprintln!("错误: {}", e);
            std::process::exit(1);
        }
    };

    println!();
    println!("{} 主题打包完成", "=".repeat(40));
    println!("  主题:   {} v{}", outcome.name, outcome.version);
    println!("  文件:   {}", outcome.output.display());
    println!("  内容:   {} 个文件", outcome.files);
    println!("  压缩后: {}", human_size(outcome.bytes));
    println!();
    println!("把 zip 上传到 smtc2web 的主题页即可发布。");
}

/// 把字节数格式化成人类可读的大小。
fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

/// 推断用户常用的包管理器，返回 `(命令名, 安装命令)`。
pub fn package_manager_commands() -> (&'static str, &'static str) {
    static CMD: std::sync::OnceLock<(&'static str, &'static str)> = std::sync::OnceLock::new();
    *CMD.get_or_init(|| {
        const CANDIDATES: [(&str, &str); 4] = [
            ("pnpm", "pnpm install"),
            ("yarn", "yarn install"),
            ("bun", "bun install"),
            ("npm", "npm install"),
        ];
        CANDIDATES
            .into_iter()
            .find(|(cmd, _)| has_command(cmd))
            .unwrap_or(("npm", "npm install"))
    })
}

async fn serve(args: ServeArgs) {
    println!("smtc2web-dev - 主题开发服务器");

    // 1. 验证主题目录
    let theme_dir = match std::fs::canonicalize(&args.path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("错误: 无效的主题目录 '{}': {}", args.path.display(), e);
            std::process::exit(1);
        }
    };
    if !theme_dir.join("theme.toml").exists() {
        eprintln!("错误: 未找到 theme.toml: {}", theme_dir.display());
        std::process::exit(1);
    }

    // 2. 主题信息
    if let Some((name, version, author)) = parse_theme_info(&theme_dir) {
        println!("{} {} v{} by {}", "=".repeat(40), name, version, author);
    }

    // 3. 框架检测
    let launch = if args.vite {
        framework::resolve(&theme_dir, "vite")
    } else {
        framework::resolve(&theme_dir, &args.framework)
    };

    // 4. 媒体
    let state: Shared = Arc::default();
    let process_filter = args
        .process_filter
        .clone()
        .or_else(config_process_filter)
        .unwrap_or_else(|| "*".to_string());
    std::thread::spawn({
        let s = state.clone();
        move || media_worker(s, process_filter)
    });

    // 5. 热重载通道
    let (reload_tx, _) = broadcast::channel::<()>(16);

    // 6. 监听地址
    let address: IpAddr = match args.host.parse() {
        Ok(a) => a,
        Err(_) => {
            eprintln!("警告: 无效的监听地址 '{}', 使用 127.0.0.1", args.host);
            IpAddr::from([127, 0, 0, 1])
        }
    };

    // 7. 框架 dev server
    let mut dev = if let Some(ref launch) = launch {
        println!();
        println!("检测到 {} 项目, 启动 dev server...", launch.name());
        framework::start(&theme_dir, launch, args.vite_port).await
    } else {
        None
    };

    let proxy_port = if let Some(d) = dev.as_mut() {
        framework::wait_ready(d).await;
        if d.child.try_wait().ok().flatten().is_some() {
            eprintln!("警告: 框架 dev server 启动失败, 回退到静态模式");
            None
        } else {
            Some(d.port.clone())
        }
    } else {
        None
    };

    // 8. HTTP 服务器
    let mut server = match server::start(server::ServerConfig {
        address,
        port: args.port,
        theme_dir: theme_dir.clone(),
        state,
        reload_tx: reload_tx.clone(),
        proxy_port: proxy_port.clone(),
    })
    .await
    {
        Ok(s) => s,
        Err(e) => {
            eprintln!("错误: 无法监听 {}:{}: {}", address, args.port, e);
            if let Some(d) = dev.as_mut() {
                let _ = d.child.kill().await;
            }
            std::process::exit(1);
        }
    };

    // 9. 文件监控（静态模式）
    let _watcher = if server.proxy_mode {
        None
    } else {
        server::start_file_watcher(&theme_dir, reload_tx)
    };

    // 10. 信息输出 & 打开浏览器
    let local_addr = format!("{}:{}", address, server.addr.port());
    println!();
    println!("  Dev server: http://{}", local_addr);
    println!("  Theme:      {}", theme_dir.display());
    if let Some(port) = &proxy_port {
        println!(
            "  Framework:  http://localhost:{} (反向代理, 含 WebSocket HMR)",
            port.load(Ordering::Relaxed)
        );
    } else {
        println!("  文件监控已启用");
    }
    println!();

    if !args.no_open
        && let Err(e) = open::that(format!("http://{}", local_addr))
    {
        eprintln!("警告: 打开浏览器失败: {}", e);
        log_warn!("打开浏览器失败: {}", e);
    }

    // 11. 等待退出
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            println!();
            println!("收到退出信号, 正在关闭...");
            log_info!("收到退出信号, 正在关闭...");
        }
        _ = wait_child(&mut dev) => {
            println!();
            println!("框架进程已退出, 正在关闭...");
            log_info!("框架进程已退出, 正在关闭...");
        }
    }

    // 12. 清理
    if let Some(d) = dev.as_mut() {
        let _ = d.child.kill().await;
    }
    server.shutdown();
    let handle = server.handle;
    let _ = tokio::time::timeout(Duration::from_secs(3), handle).await;
    println!("开发服务器已关闭");
    log_info!("开发服务器已关闭");
}
