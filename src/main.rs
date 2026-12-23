mod bundle;
mod framework;
mod i18n;
mod init;
mod mcp;
mod media;
mod proxy;
mod server;

use crate::i18n::tr;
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

/// `/api/now/stream` SSE 广播的已序列化 `Song` JSON 负载。
pub type NowPayload = Arc<Vec<u8>>;

pub static CURRENT_APP_ID: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

pub static CURRENT_APP_DISPLAY_NAME: LazyLock<Mutex<String>> =
    LazyLock::new(|| Mutex::new(String::new()));

/* ======================== CLI（严格保留 smtc2web dev 的参数名） ======================== */

#[derive(Parser)]
#[command(
    name = "smtc2web-dev",
    version,
    about = tr("cli.about"),
    after_help = tr("cli.lang_after_help"),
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
    #[command(about = tr("cli.cmd.init"))]
    Init(InitArgs),

    #[command(about = tr("cli.cmd.bundle"))]
    Bundle(BundleArgs),

    #[command(about = tr("cli.cmd.mcp"))]
    Mcp(mcp::McpArgs),
}

/// 预览服务器参数。
#[derive(Parser)]
struct ServeArgs {
    #[arg(short = 'P', long, default_value_t = 3031, help = tr("cli.serve.port"))]
    port: u16,

    #[arg(long, default_value = "127.0.0.1", help = tr("cli.serve.host"))]
    host: String,

    #[arg(long, help = tr("cli.serve.no_open"))]
    no_open: bool,

    #[arg(long, help = tr("cli.serve.vite"))]
    vite: bool,

    #[arg(
        long = "vite-port",
        default_value_t = 5173,
        help = tr("cli.serve.vite_port")
    )]
    vite_port: u16,

    #[arg(long, default_value = "auto", help = tr("cli.serve.framework"))]
    framework: String,

    #[arg(long, help = tr("cli.serve.process_filter"))]
    process_filter: Option<String>,

    #[arg(default_value = ".", help = tr("cli.serve.path"))]
    path: PathBuf,
}

/// `init` 子命令参数。
#[derive(Parser)]
#[command(about = tr("cli.cmd.init"), after_help = tr("cli.init.after_help"))]
pub struct InitArgs {
    #[arg(
        long,
        value_name = "FRAMEWORK",
        value_parser = ["vue", "react", "svelte", "next", "astro", "nuxt"],
        default_value = "vue",
        help = tr("cli.init.template")
    )]
    template: String,

    #[arg(value_name = "DIR", help = tr("cli.init.path"))]
    path: Option<PathBuf>,

    #[arg(long, help = tr("cli.init.name"))]
    name: Option<String>,

    #[arg(long, help = tr("cli.init.author"))]
    author: Option<String>,

    #[arg(
        long = "type",
        value_name = "TYPE",
        value_parser = ["sse", "json"],
        default_value = "sse",
        help = tr("cli.init.type")
    )]
    theme_type: String,

    #[arg(long, help = tr("cli.init.no_scaffold"))]
    no_scaffold: bool,

    #[arg(long, help = tr("cli.init.in_place"))]
    in_place: bool,

    #[arg(long, help = tr("cli.init.overwrite"))]
    overwrite: bool,

    #[arg(long, help = tr("cli.init.dev"))]
    dev: bool,

    #[arg(last = true, value_name = "ARGS", help = tr("cli.init.extra_args"))]
    extra_args: Vec<String>,
}

/// `bundle` 子命令参数。
#[derive(Parser)]
#[command(about = tr("cli.cmd.bundle"), after_help = tr("cli.bundle.after_help"))]
pub struct BundleArgs {
    #[arg(value_name = "DIR", default_value = ".", help = tr("cli.bundle.path"))]
    path: PathBuf,

    #[arg(short, long, value_name = "PATH", help = tr("cli.bundle.output"))]
    output: Option<PathBuf>,

    #[arg(long, help = tr("cli.bundle.force"))]
    force: bool,

    #[arg(long, value_name = "GLOB", help = tr("cli.bundle.exclude"))]
    exclude: Vec<String>,

    #[arg(long, help = tr("cli.bundle.no_default_excludes"))]
    no_default_excludes: bool,

    #[arg(long, value_name = "DIR", help = tr("cli.bundle.dist"))]
    dist: Option<PathBuf>,
}

/* ======================== 主题信息 ======================== */

/// 定位主题清单：静态主题放在项目根目录；框架脚手架放在 `public/theme.toml`，
/// 构建后才进入产物根目录。开发预览时两种位置都应识别。
pub(crate) fn theme_manifest_path(theme_dir: &Path) -> Option<PathBuf> {
    let root = theme_dir.join("theme.toml");
    if root.is_file() {
        return Some(root);
    }
    let public = theme_dir.join("public").join("theme.toml");
    public.is_file().then_some(public)
}

pub(crate) fn parse_theme_info(theme_dir: &Path) -> Option<(String, String, String)> {
    let theme_toml = theme_manifest_path(theme_dir)?;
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

pub(crate) fn media_worker(
    state: Shared,
    process_filter: String,
    now_tx: Option<broadcast::Sender<NowPayload>>,
) {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        if let Err(e) = media::run(&state, &process_filter, now_tx.as_ref()) {
            eprintln!("{}", tf!("msg.media_worker_failed", "e" => e));
            log_error!("{}", tf!("msg.media_worker_failed_log", "e" => e));
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (state, process_filter, now_tx);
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
    let args = i18n::init();
    let cli = Cli::parse_from(args);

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
    let rt = tokio::runtime::Runtime::new()
        .unwrap_or_else(|e| panic!("{}: {}", tr("msg.tokio_runtime"), e));
    rt.block_on(serve(args));
}

/// 执行 `init`：生成主题项目，可选地初始化后直接启动预览。
fn run_init(args: InitArgs) {
    let template_id = args.template.as_str();
    let Some(template) = init::Template::by_id(template_id) else {
        eprintln!("{}", tf!("msg.unknown_template", "template" => template_id));
        std::process::exit(2);
    };
    let Some(theme_type) = init::ThemeType::parse(&args.theme_type) else {
        eprintln!("{}", tf!("msg.unknown_theme_type", "type" => args.theme_type));
        std::process::exit(2);
    };

    let dir = args.path.unwrap_or_else(|| PathBuf::from("."));
    let overwrite: Vec<&'static str> = if args.overwrite {
        template.files.iter().map(|f| f.path).collect()
    } else {
        Vec::new()
    };

    println!(
        "{}",
        tf!("init.banner", "template" => template.id, "type" => theme_type.as_str())
    );
    println!("{}", tf!("init.dir", "path" => dir.display()));
    println!();

    let result = init::run(
        &dir,
        &init::InitOptions {
            template,
            name: args.name.as_deref(),
            author: args.author.as_deref(),
            theme_type,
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
            eprintln!("{}", tf!("msg.error_suffix", "e" => e));
            std::process::exit(1);
        }
    };

    println!();
    println!("{}", tf!("init.done", "bar" => "=".repeat(40)));
    println!("{}", tf!("init.field_dir", "path" => outcome.dir.display()));
    println!("{}", tf!("init.field_framework", "id" => outcome.template.id));
    println!(
        "{}",
        tf!("init.field_type", "type" => outcome.theme_type.as_str())
    );
    if outcome.git_initialized {
        println!("{}", tf!("init.field_git", "status" => tr("init.git_created")));
    } else if outcome.git_existing {
        println!("{}", tf!("init.field_git", "status" => tr("init.git_existing")));
    }
    println!(
        "{}",
        tf!(
            "init.field_scaffold",
            "status" => if outcome.scaffolded { tr("init.scaffold_generated") } else { tr("init.scaffold_skipped") }
        )
    );
    println!("{}", tf!("init.field_files", "n" => outcome.written.len()));
    if !outcome.overwritten.is_empty() {
        println!("{}", tf!("init.field_overwritten", "n" => outcome.overwritten.len()));
        for path in &outcome.overwritten {
            println!("          - {}", path);
        }
    }
    if let Some(backup) = &outcome.backup_dir {
        println!("{}", tf!("init.field_backup", "path" => backup.display()));
    }
    println!();
    println!("{}", tr("init.next_steps"));
    if !outcome.scaffolded && !args.no_scaffold {
        println!("{}", tr("init.next_manual"));
        println!("{}", tr("init.next_install_2"));
    } else {
        println!("{}", tr("init.next_install_1"));
    }
    println!("       cd {}", outcome.dir.display());
    println!("       {}", package_manager_commands().1);
    println!("       smtc2web-dev --dev");

    if args.dev {
        println!();
        println!("{}", tr("init.dev_starting"));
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
    println!("{}", tr("bundle.banner"));
    println!("{}", tf!("init.dir", "path" => args.path.display()));
    println!();

    let result = bundle::run(
        &args.path,
        &bundle::BundleOptions {
            output: args.output.as_deref(),
            force: args.force,
            excludes: &args.exclude,
            no_default_excludes: args.no_default_excludes,
            dist: args.dist.as_deref(),
        },
    );

    let outcome = match result {
        Ok(o) => o,
        Err(e) => {
            eprintln!();
            eprintln!("{}", tf!("msg.error_suffix", "e" => e));
            std::process::exit(1);
        }
    };

    println!();
    println!("{}", tf!("bundle.done", "bar" => "=".repeat(40)));
    println!("{}", tf!("bundle.field_theme", "name" => outcome.name, "version" => outcome.version));
    println!("{}", tf!("bundle.field_output", "path" => outcome.output.display()));
    if std::fs::canonicalize(&args.path).map(|d| d != outcome.source).unwrap_or(true) {
        println!("{}", tf!("bundle.field_source", "path" => outcome.source.display()));
    }
    println!("{}", tf!("bundle.field_root", "root" => outcome.root));
    println!("{}", tf!("bundle.field_files", "n" => outcome.files));
    println!("{}", tf!("bundle.field_size", "size" => human_size(outcome.bytes)));
    println!();
    println!("{}", tr("bundle.publish"));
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
    println!("{}", tr("serve.banner"));

    // 1. 验证主题目录
    let theme_dir = match std::fs::canonicalize(&args.path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{}", tf!("serve.invalid_dir", "path" => args.path.display(), "e" => e));
            std::process::exit(1);
        }
    };
    if theme_manifest_path(&theme_dir).is_none() {
        eprintln!(
            "{}",
            tf!("serve.no_manifest", "path" => theme_dir.display())
        );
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
    let (now_tx, _) = broadcast::channel::<NowPayload>(16);
    let process_filter = args
        .process_filter
        .clone()
        .or_else(config_process_filter)
        .unwrap_or_else(|| "*".to_string());
    std::thread::spawn({
        let s = state.clone();
        let now_tx = now_tx.clone();
        move || media_worker(s, process_filter, Some(now_tx))
    });

    // 5. 热重载通道
    let (reload_tx, _) = broadcast::channel::<()>(16);

    // 6. 监听地址
    let address: IpAddr = match args.host.parse() {
        Ok(a) => a,
        Err(_) => {
            eprintln!("{}", tf!("serve.invalid_host", "host" => args.host));
            IpAddr::from([127, 0, 0, 1])
        }
    };

    // 7. 框架 dev server
    let mut dev = if let Some(ref launch) = launch {
        println!();
        println!("{}", tf!("serve.detected", "name" => launch.name()));
        framework::start(&theme_dir, launch, args.vite_port).await
    } else {
        None
    };

    let proxy_port = if let Some(d) = dev.as_mut() {
        framework::wait_ready(d).await;
        if d.child.try_wait().ok().flatten().is_some() {
            eprintln!("{}", tr("serve.fallback_static"));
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
        now_tx,
        proxy_port: proxy_port.clone(),
    })
    .await
    {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", tf!("serve.bind_failed", "address" => address, "port" => args.port, "e" => e));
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
            "{}",
            tf!("serve.framework_line", "port" => port.load(Ordering::Relaxed))
        );
    } else {
        println!("{}", tr("serve.watching"));
    }
    println!();

    if !args.no_open
        && let Err(e) = open::that(format!("http://{}", local_addr))
    {
        eprintln!("{}", tf!("serve.open_failed", "e" => e));
        log_warn!("{}", tf!("serve.open_failed", "e" => e));
    }

    // 11. 等待退出
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {
            println!();
            println!("{}", tr("serve.shutdown_signal"));
            log_info!("{}", tr("serve.shutdown_signal"));
        }
        _ = wait_child(&mut dev) => {
            println!();
            println!("{}", tr("serve.shutdown_child"));
            log_info!("{}", tr("serve.shutdown_child"));
        }
    }

    // 12. 清理
    if let Some(d) = dev.as_mut() {
        let _ = d.child.kill().await;
    }
    server.shutdown();
    let handle = server.handle;
    let _ = tokio::time::timeout(Duration::from_secs(3), handle).await;
    println!("{}", tr("serve.shutdown_done"));
    log_info!("{}", tr("serve.shutdown_done"));
}

/* ======================== 测试 ======================== */

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "smtc2web-dev-manifest-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn manifest_prefers_root_then_public() {
        let dir = temp_dir("prefer");
        // 只有 public/theme.toml：解析到 public。
        std::fs::create_dir_all(dir.join("public")).unwrap();
        std::fs::write(dir.join("public/theme.toml"), "[smtc2web.theme]\nname=\"p\"\n").unwrap();
        assert_eq!(theme_manifest_path(&dir), Some(dir.join("public/theme.toml")));

        // 根目录也有：优先根目录。
        std::fs::write(dir.join("theme.toml"), "[smtc2web.theme]\nname=\"r\"\n").unwrap();
        assert_eq!(theme_manifest_path(&dir), Some(dir.join("theme.toml")));

        // 从 public/theme.toml 读取主题信息。
        std::fs::remove_file(dir.join("theme.toml")).unwrap();
        let (name, _, _) = parse_theme_info(&dir).expect("public 清单应可解析");
        assert_eq!(name, "p");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn manifest_missing_returns_none() {
        let dir = temp_dir("missing");
        assert_eq!(theme_manifest_path(&dir), None);
        assert!(parse_theme_info(&dir).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
