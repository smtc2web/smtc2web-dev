//! `init` 子命令：用主流前端框架初始化一个 smtc2web 主题项目。
//!
//! 流程：
//! 1. 调用框架官方的脚手架命令（create-vite / create-next-app / …）生成基础项目；
//!    `--in-place` 时直接在目标目录执行，否则在临时目录执行后合并进来；
//! 2. 写入 `public/theme.toml`，构建时复制到产物根目录，让 smtc2web 能识别这个主题；
//! 3. 用读取 `/api/now` 的示例代码替换脚手架的默认示例，并删除被替代的文件；
//! 4. 补上 README、AGENTS.md 与 package.json 脚本。
//!
//! 用户已有的文件默认不会被改动，除非显式 `--overwrite`（覆盖前先备份）。
//! 所有模板文件都在编译期嵌入二进制，因此安装后的单个可执行文件也能离线生成主题。

use crate::{i18n::tr, log_info, log_warn, tf};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/* ======================== 模板 ======================== */

/// 一个需要生成到项目里的文件。
pub struct TemplateFile {
    /// 相对项目根目录的路径，同时是 id。
    pub path: &'static str,
    kind: FileKind,
    /// 这个文件取代的脚手架示例文件（仅在脚手架成功时删除）。
    replaces: &'static [&'static str],
}

enum FileKind {
    /// 用 `{{name}}` / `{{author}}` 填充后写入，目录不存在时自动创建。
    Render(&'static str),
    /// smtc2web 识别主题所必需的清单文件。
    Manifest,
    /// 按 `--type <sse|json>` 选择 JSON 轮询或 SSE 实时推送客户端。
    ApiClient,
}

/// 主题获取播放数据的方式（`init --type <sse|json>`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeType {
    /// 使用 `GET /api/now/stream` 的 SSE 事件（旧版 smtc2web 回退到轮询）。
    #[default]
    Sse,
    /// 使用 `GET /api/now` 的 JSON 轮询。
    Json,
}

impl ThemeType {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sse" => Some(Self::Sse),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sse => "sse",
            Self::Json => "json",
        }
    }
}

/// 初始化模板。
pub struct Template {
    /// CLI 中使用的名字。
    pub id: &'static str,
    /// 官方脚手架命令（不含 npx 前缀）。
    command: &'static [&'static str],
    /// 示例代码入口说明的翻译键（`init.doc.*`），会写进 README 与 AGENTS.md。
    doc_key: &'static str,
    pub files: &'static [TemplateFile],
}

const fn render_file_replacing(
    path: &'static str,
    content: &'static str,
    replaces: &'static [&'static str],
) -> TemplateFile {
    TemplateFile {
        path,
        kind: FileKind::Render(content),
        replaces,
    }
}

/// 生成模板文件表：`templates/<框架名>/<path>`，外加所有框架共用的 theme.toml、API 客户端与样式。
///
/// `path => [replaced, ...]` 可声明该文件取代的脚手架示例，初始化时会被删除。
macro_rules! template_files {
    ($framework:ident $client:literal $style:literal; $($path:literal $(=> [$($replaces:literal),* $(,)?])?),+ $(,)?) => {
        &[
            // theme.toml 是 smtc2web 识别主题的关键；放在 public/ 下，构建时会被复制到产物根目录。
            TemplateFile { path: "public/theme.toml", kind: FileKind::Manifest, replaces: &[] },
            shared_file($style, SHARED_STYLE),
            shared_api_client($client),
            $(
                render_file_replacing(
                    $path,
                    include_str!(concat!(
                        env!("CARGO_MANIFEST_DIR"), "/templates/", stringify!($framework), "/", $path
                    )),
                    &[$($($replaces),*)?],
                )
            ),*
        ] as &[TemplateFile]
    };
}

/// 所有框架共用的 JSON 轮询 API 客户端。
const SHARED_API_CLIENT_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/templates/common/src/lib/smtc2web.ts"
));

/// `--type sse` 时生成的 SSE 推送 API 客户端。
const SHARED_API_CLIENT_SSE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/templates/common/src/lib/smtc2web.sse.ts"
));

/// 单页应用共用的基础样式。
const SHARED_STYLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/templates/common/src/style.css"
));

/// 放置共享文件的文件（指定落盘位置）。
const fn shared_file(dest: &'static str, content: &'static str) -> TemplateFile {
    TemplateFile {
        path: dest,
        kind: FileKind::Render(content),
        replaces: &[],
    }
}

/// API 客户端落盘位置；内容在初始化时按 `--type` 选择。
const fn shared_api_client(dest: &'static str) -> TemplateFile {
    TemplateFile {
        path: dest,
        kind: FileKind::ApiClient,
        replaces: &[],
    }
}

/// 支持的框架模板。值顺序决定 `--template` 的帮助信息顺序。
pub const TEMPLATES: &[Template] = &[
    Template {
        id: "vue",
        // create-vite 9 起用 `--no-immediate` 表示"只生成项目、不安装依赖"。
        command: &[
            "create-vite@latest",
            ".",
            "--template",
            "vue-ts",
            "--no-interactive",
            "--no-immediate",
        ],
        doc_key: "init.doc.vue",
        files: template_files!(
            vue "src/lib/smtc2web.ts" "src/style.css";
            "index.html" => [
                "src/components/HelloWorld.vue",
                "src/assets",
                "public/vite.svg",
            ],
            "src/main.ts",
            "src/App.vue"
        ),
    },
    Template {
        id: "react",
        command: &[
            "create-vite@latest",
            ".",
            "--template",
            "react-ts",
            "--no-interactive",
            "--no-immediate",
        ],
        doc_key: "init.doc.react",
        files: template_files!(
            react "src/lib/smtc2web.ts" "src/style.css";
            "src/main.tsx" => ["src/index.css", "src/assets", "public/vite.svg"],
            "index.html",
            "src/main.tsx",
            "src/App.tsx" => ["src/App.css"]
        ),
    },
    Template {
        id: "svelte",
        command: &[
            "create-vite@latest",
            ".",
            "--template",
            "svelte-ts",
            "--no-interactive",
            "--no-immediate",
        ],
        doc_key: "init.doc.svelte",
        files: template_files!(
            svelte "src/lib/smtc2web.ts" "src/style.css";
            "src/main.ts" => ["src/app.css", "src/lib/Counter.svelte", "src/assets", "public/vite.svg"],
            "index.html",
            "src/main.ts",
            "src/App.svelte"
        ),
    },
    Template {
        id: "next",
        // create-next-app 16 里 --eslint / --tailwind / --turbopack 默认开启，
        // 主题只需要最少的依赖，因此显式关闭；--disable-git 避免在现有仓库里嵌套仓库。
        command: &[
            "create-next-app@latest",
            ".",
            "--app",
            "--ts",
            "--no-eslint",
            "--no-tailwind",
            "--no-turbopack",
            "--import-alias",
            "@/*",
            "--use-npm",
            "--skip-install",
            "--disable-git",
            "--no-agent-feedback",
            "--yes",
        ],
        doc_key: "init.doc.next",
        files: template_files!(
            next "src/lib/smtc2web.ts" "src/style.css";
            "app/page.tsx" => [
                "app/page.module.css",
                "public/next.svg",
                "public/vercel.svg",
                "public/file.svg",
                "public/globe.svg",
                "public/window.svg",
            ],
            "app/page.tsx",
            "app/layout.tsx",
            "app/globals.css"
        ),
    },
    Template {
        id: "astro",
        // create-astro 必须显式给出目录参数，否则会把第一个 `--flag` 当成目录名。
        command: &[
            "create-astro@latest",
            ".",
            "--template",
            "minimal",
            "--no-install",
            "--no-git",
            "--no-ai",
            "--skip-houston",
        ],
        doc_key: "init.doc.astro",
        files: template_files!(
            astro "src/lib/smtc2web.ts" "src/style.css";
            "src/pages/index.astro" => ["src/pages/index.module.css"],
            "src/pages/index.astro"
        ),
    },
    Template {
        id: "nuxt",
        // 参数取自 create-nuxt 自己的 headless 命令，保证零交互。
        command: &[
            "create-nuxt@latest",
            ".",
            "--template=minimal",
            "--packageManager=npm",
            "--no-gitInit",
            "--no-modules",
            "--no-install",
        ],
        doc_key: "init.doc.nuxt",
        files: template_files!(
            nuxt "app/lib/smtc2web.ts" "app/style.css";
            "app/app.vue"
        ),
    },
];

impl Template {
    pub fn by_id(id: &str) -> Option<&'static Template> {
        TEMPLATES.iter().find(|t| t.id == id)
    }

    /// Localized description of the example entry point.
    pub fn doc(&self) -> &'static str {
        tr(self.doc_key)
    }

    /// 完整的脚手架命令（不含可执行文件），例如
    /// `["--yes", "create-vite@latest", ".", "--template", "vue-ts", ...]`。
    fn npx_args(&self) -> Vec<String> {
        let mut args = vec!["--yes".to_string()];
        // 脚手架在主题目录内执行，"." 表示"就在当前目录"。
        args.extend(self.command.iter().map(|s| s.to_string()));
        args
    }
}

fn npx_program() -> &'static str {
    if cfg!(windows) { "npx.cmd" } else { "npx" }
}

/* ======================== 入口 ======================== */

/// 初始化结果。
pub struct InitOutcome {
    pub dir: PathBuf,
    pub template: &'static Template,
    /// 生成的主题数据获取方式。
    pub theme_type: ThemeType,
    /// 脚手架是否成功执行；false 表示降级为"仅生成 smtc2web 文件"。
    pub scaffolded: bool,
    /// 实际写入的文件（相对路径）。
    pub written: Vec<&'static str>,
    /// 被覆盖的"已有项目"文件（相对路径）。
    pub overwritten: Vec<&'static str>,
    /// 被替换掉的原文件，已备份到此目录，用户可自行差异比较。
    pub backup_dir: Option<PathBuf>,
    /// 本次是否成功执行了 `git init`。
    pub git_initialized: bool,
    /// 初始化前目录里是否已经存在 Git 仓库。
    pub git_existing: bool,
}

/// `init` 的全部选项。
pub struct InitOptions<'a> {
    pub template: &'static Template,
    pub name: Option<&'a str>,
    pub author: Option<&'a str>,
    /// 主题数据获取方式：SSE 或 JSON 轮询。
    pub theme_type: ThemeType,
    /// 允许覆盖的已有文件（模板内相对路径）。
    pub overwrite: &'a [&'static str],
    /// true 时直接在目标目录执行脚手架；false 时在临时目录执行后合并，
    /// 避免脚手架写乱目标目录里已有的文件。
    pub in_place: bool,
    pub no_scaffold: bool,
    /// 追加到脚手架命令末尾的额外参数（来自命令行 `-- ...`）。
    pub extra_args: &'a [String],
}

pub fn run(dir: &Path, opts: &InitOptions<'_>) -> Result<InitOutcome, String> {
    let template = opts.template;
    let dir = absolute(dir)?;
    let overwrite = opts.overwrite;
    std::fs::create_dir_all(&dir)
        .map_err(|e| tf!("init.create_dir_failed", "path" => dir.display(), "e" => e))?;

    let var = |value: Option<&str>, fallback: &str| {
        value
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback)
            .to_string()
    };
    // 未指定 --name 时默认用项目目录名；目录名不可用（根目录/非法名）时退回 my-theme。
    let dir_name = dir
        .file_name()
        .map(|n| n.to_string_lossy().trim().to_string())
        .filter(|s| validate_theme_name(s).is_ok())
        .unwrap_or_else(|| "my-theme".to_string());
    let theme_name = var(opts.name, &dir_name);
    let author = var(opts.author, &whoami());
    validate_theme_name(&theme_name)?;
    let vars = [("name", theme_name.as_str()), ("author", author.as_str())];

    // 1. 脚手架：已有项目的目录默认不重新生成，避免覆盖用户代码。
    let existing = dir.join("public/theme.toml").is_file();
    let tmp_guard = if !opts.no_scaffold && !existing && !opts.in_place {
        TempDir::new(&dir)?
    } else {
        None
    };

    let mut before_scaffold: Option<std::collections::HashSet<PathBuf>> = None;
    let scaffolded = if existing {
        eprintln!("{}", tr("init.existing_theme"));
        false
    } else if opts.no_scaffold {
        false
    } else {
        let target = tmp_guard.as_ref().map_or(dir.as_path(), |t| t.path.as_path());
        // 记录执行前的文件快照：脚手架可能以 0 退出但什么也没生成
        // （例如 create-vite 在非空目录里直接取消），也用于判断哪些文件是本次新生成的。
        let before = file_snapshot(target);
        before_scaffold = Some(before.clone());
        match scaffold(template, target, opts.extra_args) {
            // 以"目录里是否多出了文件"判断脚手架是否真的生成内容：
            // 脚手架可能以 0 退出却什么也没做（例如 create-vite 在非空目录里取消）。
            Ok(()) if before != file_snapshot(target) => true,
            Ok(()) => {
                eprintln!("{}", tr("init.scaffold_no_files"));
                eprintln!("{}", tr("init.scaffold_hint"));
                false
            }
            Err(e) => {
                eprintln!("{}", tf!("init.scaffold_failed", "e" => e));
                eprintln!("{}", tr("init.scaffold_continue"));
                false
            }
        }
    };

    // 把临时目录里的脚手架产物并入主题目录（in_place 时没有临时目录）。
    let had_existing_project = if let Some(guard) = &tmp_guard {
        let merged = merge_into(&guard.path, &dir);
        if let Err(e) = merged {
            log_warn!("{}", tf!("init.merge_failed", "e" => e));
        }
        true
    } else {
        false
    };

    // 2. 写入主题文件（含 theme.toml）。
    //    脚手架刚生成的默认示例要用 smtc2web 版本替换，按来源判断：
    //    - 临时目录模式：并入主题目录的文件一定来自脚手架；
    //    - --in-place 模式：只有本次执行前不存在的文件才算脚手架产物，
    //      用户原有的文件必须保留。
    let scaffolded_files: std::collections::HashSet<PathBuf> = if scaffolded {
        template
            .files
            .iter()
            .map(|f| dir.join(f.path))
            .filter(|p| {
                p.exists()
                    && match (&tmp_guard, &before_scaffold) {
                        (Some(_), _) => true,
                        (None, Some(before)) => !before.contains(p),
                        (None, None) => false,
                    }
            })
            .collect()
    } else {
        Default::default()
    };

    let mut written = Vec::new();
    let mut overwritten = Vec::new();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup_root = dir.join(".smtc2web-init-backup").join(stamp.to_string());

    for file in template.files {
        let dest = dir.join(file.path);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| tf!("init.create_dir_failed", "path" => parent.display(), "e" => e))?;
        }

        // 已存在的处理规则：
        // - 本次刚由脚手架生成的默认示例（from_scaffold）→ 用 smtc2web 版本替换；
        // - --overwrite 声明覆盖 → 替换，但先备份用户文件；
        // - 其余情况一律保留用户文件（包括重复 init 时的 theme.toml，
        //   用户可能已经改过名称/作者）。
        let explicit = overwrite.contains(&file.path);
        let from_scaffold = scaffolded_files.contains(&dest);
        if dest.exists() && !explicit && !from_scaffold {
            log_info!("{}", tf!("init.skip_existing", "path" => file.path));
            continue;
        }

        // 只备份用户自己的文件；脚手架默认示例无需备份。
        if dest.exists() && explicit && !from_scaffold {
            let backup_path = backup_root.join(file.path);
            if let Some(parent) = backup_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::copy(&dest, &backup_path)
                .map_err(|e| tf!("init.backup_failed", "path" => file.path, "e" => e))?;
            overwritten.push(file.path);
        }

        let content = match file.kind {
            FileKind::Manifest => render_manifest(&vars),
            FileKind::Render(src) => render(src, &vars),
            FileKind::ApiClient => match opts.theme_type {
                ThemeType::Sse => render(SHARED_API_CLIENT_SSE, &vars),
                ThemeType::Json => render(SHARED_API_CLIENT_JSON, &vars),
            },
        };
        std::fs::write(&dest, content)
            .map_err(|e| tf!("init.write_failed", "path" => dest.display(), "e" => e))?;
        written.push(file.path);
        log_info!("{}", tf!("init.writing", "path" => file.path));
    }

    // 3. 删除被替代的脚手架示例文件（只在脚手架生成了它们时删除）。
    if scaffolded && !existing {
        for replaced in template.files.iter().flat_map(|f| f.replaces) {
            remove_path(&dir.join(replaced));
        }
        prune_empty_dirs(&dir);
    }

    // 4. 调整 package.json：规范 name 字段并注入 smtc2web 脚本。
    let fallback_name = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "smtc2web-theme".to_string());
    if let Err(e) = patch_package_json(&dir, existing, &fallback_name) {
        log_warn!("{}", tf!("init.patch_package_failed", "e" => e));
    }

    // 5. 写入 .gitignore，忽略依赖、构建产物和源码地图（脚手架生成的会合并进去）。
    //    `--overwrite` 明确要求覆盖时，和其他文件一样先备份原文件。
    let mut written_gitignore = false;
    let gitignore = dir.join(".gitignore");
    let replace_gitignore = overwrite.contains(&".gitignore");
    if replace_gitignore && gitignore.exists() {
        let backup_path = backup_root.join(".gitignore");
        if let Some(parent) = backup_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::copy(&gitignore, &backup_path)
            .map_err(|e| tf!("init.backup_gitignore_failed", "e" => e))?;
        overwritten.push(".gitignore");
    }
    match merge_gitignore(&gitignore, replace_gitignore) {
        Ok(true) => written_gitignore = true,
        Ok(false) => {}
        Err(e) => log_warn!("{}", tf!("init.update_gitignore_failed", "e" => e)),
    }

    // 6. 生成 README 与 AGENTS.md（已有项目且已有同名文件时保留用户的）。
    let readme = dir.join("README.md");
    if !readme.exists() || !had_existing_project {
        let _ = std::fs::write(
            &readme,
            render_theme_readme(template, &vars, opts.theme_type),
        );
        written.push("README.md");
    }
    // AGENTS.md 不会被脚手架生成，用户也常让代理改它；只在缺失时补齐，避免重复 init 覆盖用户内容。
    let agents = dir.join("AGENTS.md");
    if !agents.exists() {
        let _ = std::fs::write(
            &agents,
            render_theme_agents(template, &vars, opts.theme_type),
        );
        written.push("AGENTS.md");
    }
    if written_gitignore {
        written.push(".gitignore");
    }

    // 7. 清理没有产生备份的空备份目录。
    let backup_dir = if overwritten.is_empty() {
        let _ = std::fs::remove_dir_all(backup_root.parent().unwrap_or(&backup_root));
        None
    } else {
        Some(backup_root)
    };

    // 8. 自动创建 Git 仓库；已有仓库时保持原样。
    let git_existing = dir.join(".git").exists();
    let git_initialized = if git_existing {
        false
    } else {
        match init_git_repo(&dir) {
            Ok(()) => true,
            Err(e) => {
                log_warn!("{}", tf!("init.git_init_failed", "e" => e));
                false
            }
        }
    };

    Ok(InitOutcome {
        dir,
        template,
        theme_type: opts.theme_type,
        scaffolded,
        written,
        overwritten,
        backup_dir,
        git_initialized,
        git_existing,
    })
}

/// 在主题目录中执行 `git init`。失败时由调用方降级为警告，不中断初始化。
fn init_git_repo(dir: &Path) -> Result<(), String> {
    let status = std::process::Command::new("git")
        .arg("init")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| tf!("init.exec_failed", "program" => "git", "e" => e))?;
    if status.success() {
        log_info!("{}", tr("init.git_initialized"));
        Ok(())
    } else {
        let code = status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| tr("init.unknown_exit").to_string());
        Err(tf!("init.exit_code", "program" => "git", "code" => code))
    }
}

/* ======================== 脚手架 ======================== */

/// 在 `dir` 中执行官方脚手架命令。
fn scaffold(template: &'static Template, dir: &Path, extra: &[String]) -> Result<(), String> {
    let program = npx_program();
    let mut args = template.npx_args();
    args.extend(extra.iter().cloned());
    eprintln!(
        "{}",
        tf!(
            "init.running_scaffold",
            "program" => program,
            "args" => args
                .iter()
                .map(|a| if a.contains(' ') {
                    format!("\"{}\"", a)
                } else {
                    a.clone()
                })
                .collect::<Vec<_>>()
                .join(" ")
        )
    );

    let mut cmd = std::process::Command::new(program);
    cmd.args(&args).current_dir(dir);

    // 清掉交互相关变量，并给子进程一个可写的缓存/配置目录：
    // 部分脚手架（create-next-app、create-astro）会写入 $HOME 下的缓存，
    // 在受限环境或 CI 中可能不可写。
    cmd.stdin(Stdio::null())
        .env_remove("CI")
        .env("npm_config_yes", "true")
        .env("ADBLOCK", "1")
        .env("DISABLE_OPENCOLLECTIVE", "1");
    if let Some(cache) = user_cache_dir() {
        cmd.env("npm_config_cache", cache.join("smtc2web-dev").join("npm"));
        cmd.env("XDG_CACHE_HOME", cache.join("smtc2web-dev"));
    }

    let status = cmd
        .status()
        .map_err(|e| tf!("init.exec_failed", "program" => program, "e" => e))?;

    if status.success() {
        return Ok(());
    }
    let code = status
        .code()
        .map(|c| c.to_string())
        .unwrap_or_else(|| tr("init.unknown_exit").to_string());
    Err(tf!("init.exit_code", "program" => program, "code" => code))
}

fn user_cache_dir() -> Option<PathBuf> {
    dirs::cache_dir()
}

/* ======================== 项目文件处理 ======================== */

/// 递归收集目录下的所有文件路径（跳过 node_modules）。
fn file_snapshot(dir: &Path) -> std::collections::HashSet<PathBuf> {
    fn walk(dir: &Path, out: &mut std::collections::HashSet<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name() == "node_modules" {
                    continue;
                }
                walk(&path, out);
            } else {
                out.insert(path);
            }
        }
    }
    let mut out = std::collections::HashSet::new();
    walk(dir, &mut out);
    out
}

/// 删除文件或目录；不存在时什么也不做。
fn remove_path(path: &Path) {
    if !path.exists() {
        return;
    }
    let result = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    if let Err(e) = result {
        log_warn!("{}", tf!("init.remove_failed", "path" => path.display(), "e" => e));
    }
}

/// 递归删除空目录（示例代码删掉后可能留下空的 assets/ 等目录）。
fn prune_empty_dirs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // 不碰 node_modules 和备份目录。
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == "node_modules" || name.starts_with('.') {
                continue;
            }
            prune_empty_dirs(&path);
            let is_empty = std::fs::read_dir(&path)
                .map(|mut d| d.next().is_none())
                .unwrap_or(false);
            if is_empty {
                let _ = std::fs::remove_dir(&path);
            }
        }
    }
}

/// 把临时目录里的内容合并到主题目录。
fn merge_into(from: &Path, to: &Path) -> Result<(), String> {
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let src = entry.path();
        let dest = to.join(entry.file_name());
        let Ok(meta) = entry.metadata() else { continue };

        if meta.is_dir() {
            std::fs::create_dir_all(&dest)
                .map_err(|e| tf!("init.mkdir_failed", "path" => dest.display(), "e" => e))?;
            merge_into(&src, &dest)?;
        } else if let Err(e) = std::fs::copy(&src, &dest) {
            log_warn!("{}", tf!("init.copy_failed", "path" => src.display(), "e" => e));
        }
    }
    Ok(())
}

/// 给 package.json 补上 smtc2web 相关脚本，并确保 `name` 字段合法。
fn patch_package_json(
    dir: &Path,
    existing_theme: bool,
    fallback_name: &str,
) -> Result<(), String> {
    let path = dir.join("package.json");
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&content) else {
        return Ok(());
    };
    let Some(obj) = json.as_object_mut() else {
        return Ok(());
    };

    // 脚手架可能生成以数字或大写开头的 name（npm 会拒绝），也可能因为我们
    // 在临时目录里执行而写成临时目录名，这里统一规范为项目目录名。
    let current = obj.get("name").and_then(|v| v.as_str()).unwrap_or("");
    // 我们在临时目录（.smtc2web-init-*）里执行脚手架时，脚手架会用临时目录名
    // 作为包名，这种名字需要换回真实的项目名。
    // 脚手架会把目录名规范化成包名，所以临时目录 `.smtc2web-init-...`
    // 会变成 `smtc2web-init-...`（前导点被去掉）。
    let is_placeholder = current.starts_with(".smtc2web-init")
        || current.starts_with("smtc2web-init")
        || current == "smtc2web-theme"
        || current.is_empty();
    // npm 包名只允许小写字母、数字以及 - _ . @ / 这些字符，且不能以 . 或 _ 开头。
    let valid = !current.is_empty()
        && !current.starts_with(['.', '_'])
        && current
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.' | '@' | '/'));
    let target = if is_placeholder || !valid {
        normalize_package_name(fallback_name)
    } else {
        normalize_package_name(current)
    };
    if current != target {
        obj.insert("name".to_string(), serde_json::Value::String(target));
    }

    // 只在初始化新主题时注入脚本，避免反复 init 时覆盖用户自定义的脚本。
    if !existing_theme {
        let scripts = obj
            .entry("scripts")
            .or_insert_with(|| serde_json::Value::Object(Default::default()));
        if let Some(scripts) = scripts.as_object_mut() {
            scripts
                .entry("smtc2web:dev")
                .or_insert_with(|| serde_json::Value::String("smtc2web-dev".to_string()));
            scripts
                .entry("smtc2web:init")
                .or_insert_with(|| serde_json::Value::String("smtc2web-dev init --in-place".to_string()));
        }
    }

    let mut out = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
    out.push('\n');
    std::fs::write(&path, out).map_err(|e| tf!("init.write_package_failed", "e" => e))
}

fn normalize_package_name(name: &str) -> String {
    let lowered: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '/') {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if lowered.is_empty() {
        "smtc2web-theme".to_string()
    } else {
        lowered
    }
}

/* ======================== .gitignore ======================== */

/// 主题项目的 .gitignore 模板。
const GITIGNORE_TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/templates/common/gitignore"
));

/// 把主题需要的忽略规则合并进 `.gitignore`。
///
/// 脚手架一般已经生成了 `.gitignore`（含 `node_modules`、`dist` 等），
/// 所以只追加缺失的规则，不覆盖用户自己的内容；`replace` 为 true 时整体替换。
///
/// 返回是否实际写入了文件（需要写才返回 true）。
fn merge_gitignore(path: &Path, replace: bool) -> Result<bool, String> {
    let content = if replace {
        GITIGNORE_TEMPLATE.to_string()
    } else {
        let existing = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(tf!("init.read_failed", "path" => path.display(), "e" => e)),
        };
        let mut out = existing.clone();
        let mut appended = Vec::new();
        // 脚手架常写 `node_modules`，模板写 `node_modules/`，比较时忽略结尾斜杠。
        let normalize = |line: &str| line.trim().trim_end_matches('/').to_string();
        for rule in GITIGNORE_TEMPLATE.lines() {
            let trimmed = rule.trim();
            // 空行、注释、节标题不参与去重比较。
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if existing.lines().any(|line| normalize(line) == normalize(trimmed)) {
                continue;
            }
            appended.push(rule);
        }
        if appended.is_empty() {
            return Ok(false);
        }
        if !out.is_empty() {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
        }
        out.push_str(tr("init.gitignore_header"));
        for rule in appended {
            out.push_str(rule);
            out.push('\n');
        }
        out
    };
    std::fs::write(path, content).map_err(|e| tf!("init.write_failed", "path" => path.display(), "e" => e))?;
    Ok(true)
}

/* ======================== 渲染 ======================== */

fn render(src: &str, vars: &[(&str, &str)]) -> String {
    let mut out = src.to_string();
    for (key, value) in vars {
        out = out.replace(&format!("{{{{{}}}}}", key), value);
    }
    out
}

/// theme.toml 模板（所有框架共用）。
const MANIFEST_TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/templates/common/theme.toml"
));

/// 渲染 theme.toml。
///
/// 用户传入的主题名/作者可能包含引号、反斜杠或换行，直接字符串替换会生成
/// 非法 TOML，导致 smtc2web 拒绝加载主题。这里先用占位符替换，
/// 再把每个占位行整体换成 `toml_edit` 序列化出的合法字符串字面量。
fn render_manifest(vars: &[(&str, &str)]) -> String {
    let mut out = MANIFEST_TEMPLATE.to_string();
    for (key, value) in vars {
        let field = match *key {
            "name" => "__SMTC2WEB_NAME__",
            "author" => "__SMTC2WEB_AUTHOR__",
            _ => continue,
        };
        let quoted = toml_edit::Formatted::new((*value).to_string()).to_string();
        out = out.replace(field, &quoted);
    }

    // description 默认由主题名推导，同样经 toml_edit 转义。
    let description = tf!("init.description", "name" => lookup(vars, "name"));
    out = out.replace(
        "__SMTC2WEB_DESCRIPTION__",
        &toml_edit::Formatted::new(description).to_string(),
    );

    debug_assert!(
        toml::from_str::<toml::Value>(&out).is_ok(),
        "生成的 theme.toml 不是合法 TOML: {}",
        out
    );
    out
}

fn lookup<'a>(vars: &[(&str, &'a str)], key: &str) -> &'a str {
    vars.iter()
        .find(|(k, _)| *k == key)
        .map_or("", |(_, v)| *v)
}

/// 校验主题名：smtc2web 会用目录名/主题名查找主题，必须安全。
pub fn validate_theme_name(name: &str) -> Result<(), String> {
    let invalid = name.is_empty()
        || name.len() > 100
        || name == "."
        || name == ".."
        || name == "default"
        || name.ends_with([' ', '.'])
        // 名称会用于推导目录名，不能包含路径分隔符或盘符冒号。
        || name.contains(['/', '\\', ':', '\0'])
        || name.chars().any(|c| c.is_control());
    if invalid || is_windows_reserved_name(name) {
        return Err(tf!("init.invalid_name", "name" => name));
    }
    Ok(())
}

pub(crate) fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let stem = stem.trim_end_matches([' ', '.']).to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

fn whoami() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "smtc2web".to_string())
}

fn absolute(dir: &Path) -> Result<PathBuf, String> {
    if dir.is_absolute() {
        return Ok(clean(dir));
    }
    let cwd = std::env::current_dir().map_err(|e| tf!("init.cwd_failed", "e" => e))?;
    Ok(clean(&cwd.join(dir)))
}

/// 去掉 `.` / `..`，避免生成带 `..` 的显示路径。
///
/// 必须保留根目录/盘符前缀，否则 `/tmp/my-theme` 会被压成相对路径
/// `tmp/my-theme`，进而在错误的位置创建目录。
fn clean(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // 根目录之上没有 `..`，保持根不变。
                if !matches!(out.components().next_back(), Some(Component::RootDir)) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/* ======================== 临时目录 ======================== */

/// 建在主题目录旁的临时目录（同一文件系统，便于移动）。
///
/// 名字刻意不以 `.` 开头：create-next-app 等脚手架会用目录名作为 npm 包名，
/// 以点开头的名字会被直接拒绝。结束时由 `Drop` 删除。
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(parent: &Path) -> Result<Option<Self>, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = parent.join(format!("smtc2web-init-{}-{}", std::process::id(), nanos));
        match std::fs::create_dir(&path) {
            Ok(()) => Ok(Some(Self { path })),
            // 目录里没有写权限也不致命：退回到直接在主题目录里生成。
            Err(e) => {
                log_warn!("{}", tf!("init.temp_failed", "e" => e));
                Ok(None)
            }
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/* ======================== README / AGENTS.md ======================== */

fn render_theme_readme(
    template: &'static Template,
    vars: &[(&str, &str)],
    theme_type: ThemeType,
) -> String {
    let get = |key: &str| {
        vars.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .unwrap_or_default()
    };
    let (pm_run, pm_install) = crate::package_manager_commands();
    // README 里的示例文件名与 `smtc2web-dev bundle` 的默认输出一致：主题名只保留安全字符。
    let slug: String = get("name")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches(['.', ' ', '-']);
    let slug = if slug.is_empty() { "theme" } else { slug };

    tf!(
        "readme.body",
        "name" => get("name"),
        "slug" => slug,
        "install" => pm_install,
        "run" => pm_run,
        "doc" => template.doc(),
        "api" => tr(match theme_type {
            ThemeType::Sse => "readme.api.sse",
            ThemeType::Json => "readme.api.json",
        }),
        "type" => theme_type.as_str(),
    )
}

/// 默认 AGENTS.md：给 AI 编码代理看的主题开发约定。
fn render_theme_agents(
    template: &'static Template,
    vars: &[(&str, &str)],
    theme_type: ThemeType,
) -> String {
    let name = vars
        .iter()
        .find(|(k, _)| *k == "name")
        .map(|(_, v)| *v)
        .unwrap_or_default();
    let (pm_run, pm_install) = crate::package_manager_commands();
    tf!(
        "agents.body",
        "name" => name,
        "install" => pm_install,
        "run" => pm_run,
        "doc" => template.doc(),
        "rules" => tr(match theme_type {
            ThemeType::Sse => "agents.rules.sse",
            ThemeType::Json => "agents.rules.json",
        }),
        "type" => theme_type.as_str(),
    )
}

/* ======================== 测试 ======================== */

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "smtc2web-init-test-{}-{}",
            std::process::id(),
            name
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn template_ids_are_unique_and_known() {
        let mut ids: Vec<_> = TEMPLATES.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TEMPLATES.len(), "模板 id 重复");
        for id in ["vue", "react", "svelte", "next", "astro", "nuxt"] {
            assert!(Template::by_id(id).is_some(), "缺少模板 {}", id);
        }
    }

    #[test]
    fn every_template_ships_its_declared_files() {
        for template in TEMPLATES {
            let paths: Vec<_> = template.files.iter().map(|f| f.path).collect();
            assert!(
                paths.contains(&"public/theme.toml"),
                "{} 缺少 public/theme.toml",
                template.id
            );
            assert!(
                paths.iter().any(|p| p.ends_with("lib/smtc2web.ts")),
                "{} 缺少 API 客户端",
                template.id
            );
            assert!(!template.command.is_empty(), "{} 缺少脚手架命令", template.id);
            // 脚手架命令里不能出现相对路径等容易踩坑的写法。
            assert!(
                template.command.contains(&"."),
                "{} 的脚手架命令缺少目标目录 \".\"",
                template.id
            );
        }
    }

    /// 模板源码里的相对导入（`./x`、`../x`、`~/x`、`@/x`）必须都能找到对应文件，
    /// 否则生成的项目会因找不到模块而构建失败。
    #[test]
    fn relative_imports_resolve_to_generated_files() {
        for template in TEMPLATES {
            let paths: Vec<&str> = template.files.iter().map(|f| f.path).collect();
            for file in template.files {
                let FileKind::Render(content) = file.kind else {
                    continue;
                };
                for import in relative_imports(content) {
                    let resolved = resolve_import(template, file.path, &import);
                    let exists = resolved
                        .iter()
                        .any(|candidate| paths.contains(&candidate.as_str()));
                    assert!(
                        exists,
                        "{} 的 {} 导入了 {}，但模板写入了 {:?}",
                        template.id, file.path, import, paths
                    );
                }
            }
        }
    }

    fn relative_imports(content: &str) -> Vec<String> {
        let mut out = Vec::new();
        for line in content.lines() {
            let line = line.trim();
            let Some(rest) = line
                .strip_prefix("import ")
                .or_else(|| line.strip_prefix("export "))
            else {
                continue;
            };
            let Some(from) = rest.find("from ") else { continue };
            let spec = rest[from + 5..].trim();
            let Some(spec) = spec.strip_prefix('"').and_then(|s| s.split('"').next()) else {
                continue;
            };
            // Astro/Vite 允许从项目根写 `/src/...`，也一并校验。
            if spec.starts_with(['.', '~', '@', '/']) && !spec.contains('*') {
                out.push(spec.to_string());
            }
        }
        // `@import "~/style.css";` 这类 CSS 导入
        for line in content.lines() {
            let line = line.trim();
            if let Some(spec) = line
                .strip_prefix("@import \"")
                .and_then(|s| s.split('\"').next())
                && spec.starts_with(['.', '~', '@'])
            {
                out.push(spec.to_string());
            }
        }
        out
    }

    /// 把导入说明符解析成主题目录内的候选相对路径。
    fn resolve_import(template: &Template, from: &str, spec: &str) -> Vec<String> {
        let base = Path::new(from).parent().unwrap_or(Path::new(""));
        let roots: &[&str] = match template.id {
            // Nuxt 的 `~` 指向 app/，`@` 同理。
            "nuxt" => &["app"],
            _ => &["src", "."],
        };
        let mut candidates = Vec::new();
        let raw = if let Some(rest) = spec.strip_prefix('/') {
            vec![Path::new(rest).to_path_buf()]
        } else if let Some(rest) = spec.strip_prefix("./") {
            vec![base.join(rest)]
        } else if let Some(rest) = spec
            .strip_prefix("~/")
            .or_else(|| spec.strip_prefix("@/"))
        {
            roots.iter().map(|r| Path::new(r).join(rest)).collect()
        } else if spec.starts_with("../") {
            vec![base.join(spec)]
        } else {
            Vec::new()
        };

        for raw in raw {
            // 模板路径一律用 `/` 分隔；Windows 上 Path::join 会给出 `\`，先归一化再比对。
            let raw = raw.to_string_lossy().replace('\\', "/");
            candidates.push(raw.clone());
            for ext in [".ts", ".js", ".tsx", ".jsx", ".vue", ".svelte", ".astro"] {
                candidates.push(format!("{}{}", raw, ext));
                candidates.push(format!("{}/index{}", raw, ext));
            }
            // Vue/JS 里 `~` 也可能指向 app/ 之外，补一个去掉前缀的候选。
            if let Some(stripped) = raw.strip_prefix("app/") {
                candidates.push(stripped.to_string());
            }
        }
        candidates
    }

    #[test]
    fn manifest_is_valid_toml_with_required_section() {
        let out = render_manifest(&[("name", "my-theme"), ("author", "tester")]);
        let value: toml::Value = toml::from_str(&out).expect("theme.toml 必须是合法 TOML");
        assert!(out.contains("[smtc2web.theme]"));
        let theme = value
            .get("smtc2web")
            .and_then(|s| s.get("theme"))
            .expect("缺少 [smtc2web.theme]");
        assert_eq!(theme.get("name").and_then(|v| v.as_str()), Some("my-theme"));
        assert_eq!(theme.get("author").and_then(|v| v.as_str()), Some("tester"));
        assert_eq!(theme.get("version").and_then(|v| v.as_str()), Some("0.1.0"));
    }

    #[test]
    fn manifest_escapes_quotes_in_theme_name() {
        let out = render_manifest(&[("name", "a\"b"), ("author", "x")]);
        let value: toml::Value = toml::from_str(&out).expect("引号必须被转义");
        let theme = value
            .get("smtc2web")
            .and_then(|s| s.get("theme"))
            .unwrap();
        assert_eq!(theme.get("name").and_then(|v| v.as_str()), Some("a\"b"));
    }

    #[test]
    fn rejects_unsafe_theme_names() {
        for name in ["", ".", "..", "default", "../evil", "a/b", "a\\b", "C:evil", "con", "COM1", "t.", "t "] {
            assert!(validate_theme_name(name).is_err(), "应拒绝: {:?}", name);
        }
        // 名称只用于展示（目录名另有约束），引号等字符由 theme.toml 转义处理。
        for name in ["my-theme", "主题_01", "theme.v2", "Some Theme", "My \"Theme\""] {
            assert!(validate_theme_name(name).is_ok(), "应接受: {:?}", name);
        }
    }

    #[test]
    fn clean_keeps_root_prefix() {
        assert_eq!(
            clean(Path::new("/tmp/../tmp/my-theme")),
            PathBuf::from("/tmp/my-theme")
        );
        assert_eq!(
            clean(Path::new("/workspace/./my-theme")),
            PathBuf::from("/workspace/my-theme")
        );
        assert_eq!(
            clean(Path::new("/workspace/my-theme/../other")),
            PathBuf::from("/workspace/other")
        );
        // 根目录之上的 `..` 不应把路径变成相对路径。
        assert_eq!(clean(Path::new("/../a")), PathBuf::from("/a"));
        assert_eq!(clean(Path::new("a/b/../c")), PathBuf::from("a/c"));
    }

    #[test]
    fn normalize_package_name_fixes_invalid_names() {
        assert_eq!(normalize_package_name("MyTheme"), "mytheme");
        assert_eq!(normalize_package_name("1st theme"), "1st-theme");
        assert_eq!(normalize_package_name("@scope/Theme"), "@scope/theme");
        assert_eq!(normalize_package_name(""), "smtc2web-theme");
    }

    #[test]
    fn init_only_writes_files_without_scaffold() {
        let dir = temp_dir("no-scaffold");
        let outcome = run(
            &dir,
            &InitOptions {
                template: Template::by_id("vue").unwrap(),
                name: Some("demo-theme"),
                author: Some("tester"),
                theme_type: ThemeType::Json,
                overwrite: &[],
                in_place: true,
                no_scaffold: true,
                extra_args: &[],
            },
        )
        .expect("init 应成功");

        assert!(!outcome.scaffolded);
        assert!(dir.join("public/theme.toml").is_file());
        assert!(dir.join("src/App.vue").is_file());
        assert!(dir.join("src/lib/smtc2web.ts").is_file());
        assert!(dir.join("AGENTS.md").is_file());
        // AGENTS.md 的占位符必须被替换，且包含主题开发约定。
        let agents = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
        assert!(!agents.contains("{name}"), "AGENTS.md 仍有未替换的占位符");
        assert!(agents.contains("/api/now"));
        // 重复 init 不得覆盖用户改过的 AGENTS.md。
        std::fs::write(dir.join("AGENTS.md"), "USER AGENTS").unwrap();
        run(
            &dir,
            &InitOptions {
                template: Template::by_id("vue").unwrap(),
                name: Some("demo-theme"),
                author: Some("tester"),
                theme_type: ThemeType::Json,
                overwrite: &[],
                in_place: true,
                no_scaffold: true,
                extra_args: &[],
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("AGENTS.md")).unwrap(),
            "USER AGENTS",
            "重复 init 应保留用户的 AGENTS.md"
        );
        // 模板占位符必须被替换
        let manifest = std::fs::read_to_string(dir.join("public/theme.toml")).unwrap();
        assert!(!manifest.contains("{{"), "theme.toml 仍有未替换的占位符");
        assert!(manifest.contains("demo-theme"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_name_defaults_to_directory_name() {
        let dir = temp_dir("name-from-dir");
        let outcome = run(
            &dir,
            &InitOptions {
                template: Template::by_id("vue").unwrap(),
                name: None,
                author: Some("tester"),
                theme_type: ThemeType::Json,
                overwrite: &[],
                in_place: true,
                no_scaffold: true,
                extra_args: &[],
            },
        )
        .unwrap();

        let expected = dir.file_name().unwrap().to_string_lossy().into_owned();
        let manifest = std::fs::read_to_string(dir.join("public/theme.toml")).unwrap();
        let value: toml::Value = toml::from_str(&manifest).unwrap();
        assert_eq!(
            value["smtc2web"]["theme"]["name"].as_str(),
            Some(expected.as_str()),
            "未指定 --name 时应使用目录名作为主题名"
        );
        assert!(outcome.written.contains(&"public/theme.toml"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_files_are_kept_unless_overwritten() {
        let dir = temp_dir("keep");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/App.vue"), "<template>mine</template>").unwrap();

        let template = Template::by_id("vue").unwrap();
        let opts = |overwrite| InitOptions {
            template,
            name: None,
            author: None,
            theme_type: ThemeType::Json,
            overwrite,
            in_place: true,
            no_scaffold: true,
            extra_args: &[],
        };
        run(&dir, &opts(&[])).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("src/App.vue")).unwrap(),
            "<template>mine</template>",
            "未声明 --overwrite 时不应覆盖用户文件"
        );

        run(&dir, &opts(&["src/App.vue"])).unwrap();
        let replaced = std::fs::read_to_string(dir.join("src/App.vue")).unwrap();
        assert!(replaced.contains("smtc2web"), "声明 --overwrite 后应写入模板");
        assert!(
            dir.join(".smtc2web-init-backup").is_dir(),
            "覆盖前应备份原文件"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `--in-place` 且脚手架被取消时，绝不能覆盖用户已有文件。
    /// 这是最容易造成数据丢失的路径，必须有测试兜底。
    #[test]
    fn in_place_never_clobbers_user_files_when_scaffold_fails() {
        let dir = temp_dir("in-place");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("package.json"), r#"{"name":"e2e"}"#).unwrap();
        std::fs::write(dir.join("src/App.vue"), "USER").unwrap();

        let outcome = run(
            &dir,
            &InitOptions {
                template: Template::by_id("vue").unwrap(),
                name: None,
                author: None,
                theme_type: ThemeType::Json,
                overwrite: &[],
                in_place: true,
                // 不跑真实脚手架，等价于"脚手架失败/取消"
                no_scaffold: true,
                extra_args: &[],
            },
        )
        .unwrap();

        assert_eq!(std::fs::read_to_string(dir.join("src/App.vue")).unwrap(), "USER");
        assert!(outcome.written.contains(&"public/theme.toml"));
        assert!(!outcome.written.contains(&"src/App.vue"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gitignore_is_created_with_theme_rules() {
        let dir = temp_dir("gitignore-new");
        let outcome = run(
            &dir,
            &InitOptions {
                template: Template::by_id("vue").unwrap(),
                name: None,
                author: None,
                theme_type: ThemeType::Json,
                overwrite: &[],
                in_place: true,
                no_scaffold: true,
                extra_args: &[],
            },
        )
        .unwrap();
        assert!(outcome.written.contains(&".gitignore"));
        let content = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
        for rule in ["node_modules/", "dist/", ".env", ".smtc2web-init-backup/"] {
            assert!(content.lines().any(|l| l.trim() == rule), "缺少规则 {}", rule);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gitignore_merges_without_touching_user_rules() {
        let dir = temp_dir("gitignore-merge");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".gitignore"), "node_modules\nmy-secret.txt\n").unwrap();

        assert!(merge_gitignore(&dir.join(".gitignore"), false).unwrap());
        let content = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
        assert!(content.starts_with("node_modules\nmy-secret.txt\n"), "用户内容必须保留在最前面");
        assert!(content.contains("dist/"));
        assert_eq!(
            content.matches("node_modules").count(),
            1,
            "已存在的规则不应重复追加"
        );

        // 再次执行不应产生变化（即使脚手架用的是不带 `/` 的写法）。
        let before = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
        merge_gitignore(&dir.join(".gitignore"), false).unwrap();
        assert_eq!(before, std::fs::read_to_string(dir.join(".gitignore")).unwrap());

        // replace 时整体替换。
        merge_gitignore(&dir.join(".gitignore"), true).unwrap();
        let replaced = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
        assert!(!replaced.contains("my-secret.txt"));
        assert!(replaced.contains("dist/"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_snapshot_detects_new_files() {
        let dir = temp_dir("snapshot");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.ts"), "a").unwrap();
        let before = file_snapshot(&dir);
        assert_eq!(before, file_snapshot(&dir), "未变化时快照应相等");
        std::fs::write(dir.join("src/b.ts"), "b").unwrap();
        assert!(before != file_snapshot(&dir), "新增文件后快照应变化");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_json_replaces_scaffold_temp_name() {
        let dir = temp_dir("pkg-temp-name");
        std::fs::create_dir_all(&dir).unwrap();
        // 脚手架在临时目录里执行时会用临时目录名当包名。
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"smtc2web-init-123-456","private":true}"#,
        )
        .unwrap();

        patch_package_json(&dir, true, "my-theme").unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("package.json")).unwrap())
                .unwrap();
        assert_eq!(json["name"], "my-theme");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_json_gets_scripts_and_valid_name() {
        let dir = temp_dir("pkg");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"My Theme","private":true,"scripts":{"dev":"vite"}}"#,
        )
        .unwrap();

        patch_package_json(&dir, false, "My Theme").unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("package.json")).unwrap())
                .unwrap();
        assert_eq!(json["name"], "my-theme");
        assert_eq!(json["scripts"]["smtc2web:dev"], "smtc2web-dev");
        assert_eq!(json["scripts"]["dev"], "vite", "原有脚本必须保留");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_theme_type_is_sse() {
        assert_eq!(ThemeType::default(), ThemeType::Sse);
    }

    #[test]
    fn init_selects_api_client_by_type() {
        for (theme_type, should_have_sse) in
            [(ThemeType::Json, false), (ThemeType::Sse, true)]
        {
            let dir = temp_dir(&format!("type-{}", theme_type.as_str()));
            run(
                &dir,
                &InitOptions {
                    template: Template::by_id("vue").unwrap(),
                    name: Some("typed-theme"),
                    author: Some("tester"),
                    theme_type,
                    overwrite: &[],
                    in_place: true,
                    no_scaffold: true,
                    extra_args: &[],
                },
            )
            .unwrap();

            let client = std::fs::read_to_string(dir.join("src/lib/smtc2web.ts")).unwrap();
            let readme = std::fs::read_to_string(dir.join("README.md")).unwrap();
            let agents = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
            assert!(
                client.contains("/api/now"),
                "{} 客户端应包含 /api/now",
                theme_type.as_str()
            );
            assert_eq!(
                client.contains("EventSource"),
                should_have_sse,
                "{} 客户端的 EventSource 生成条件不正确",
                theme_type.as_str()
            );
            assert_eq!(
                client.contains("/api/now/stream"),
                should_have_sse,
                "{} 客户端的 SSE 端点生成条件不正确",
                theme_type.as_str()
            );
            let api_doc = crate::i18n::tr(match theme_type {
                ThemeType::Sse => "readme.api.sse",
                ThemeType::Json => "readme.api.json",
            });
            let rules_doc = crate::i18n::tr(match theme_type {
                ThemeType::Sse => "agents.rules.sse",
                ThemeType::Json => "agents.rules.json",
            });
            assert!(
                readme.contains(api_doc),
                "{} 的 README 应说明对应的数据类型",
                theme_type.as_str()
            );
            assert!(
                agents.contains(rules_doc),
                "{} 的 AGENTS.md 应说明对应的数据类型",
                theme_type.as_str()
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn init_creates_git_repository_only_when_missing() {
        let dir = temp_dir("git-repo");
        let opts = InitOptions {
            template: Template::by_id("vue").unwrap(),
            name: None,
            author: None,
            theme_type: ThemeType::Json,
            overwrite: &[],
            in_place: true,
            no_scaffold: true,
            extra_args: &[],
        };

        let first = run(&dir, &opts).unwrap();
        assert!(first.git_initialized, "首次 init 应创建 Git 仓库");
        assert!(!first.git_existing);
        assert!(dir.join(".git").is_dir());

        let second = run(&dir, &opts).unwrap();
        assert!(!second.git_initialized, "已有仓库时不应重复 git init");
        assert!(second.git_existing, "第二次 init 应识别已有仓库");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
