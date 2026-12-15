//! `bundle` 子命令：把构建好的主题目录打包成可上传的 zip 主题文件。
//!
//! 流程：
//! 1. 解析主题来源（Vite 等项目把 `theme.toml` 放在 `public/`，构建后才进产物根目录）：
//!    显式 `--dist` / 配置 `dist` → 根部已有 `theme.toml` 的目录 → 自动探测
//!    `dist/`、`build/`、`out/`、`.output/public/`；
//! 2. 读取 `theme.toml` 校验这是一个 smtc2web 主题（必须含 `[smtc2web.theme]` 节），
//!    主题名用于默认文件名（不带版本号，升级时导入同名包可原地替换）；
//! 3. 递归收集来源目录下的文件，套用排除规则（内置默认 + 用户 glob + `--exclude`）；
//! 4. 用 deflate 压缩写入 zip。smtc2web 导入 zip 时要求"有且只有一个根文件夹"，
//!    且 `<根文件夹>/theme.toml` 必须存在，所以每个条目都统一加上与 zip 文件同名的
//!    根目录前缀，解压后的目录名与 zip 名一致；
//! 5. 如果目录里已有 `dist/` 等构建产物，会提示可能打包了源码而不是构建结果。

use crate::{i18n::tr, log_info, log_warn, tf};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

/// 打包选项。
#[derive(Default)]
pub struct BundleOptions<'a> {
    /// 输出位置：`.zip` 结尾视为文件，否则视为目录（目录内用默认文件名）。
    pub output: Option<&'a Path>,
    /// 覆盖已存在的文件。
    pub force: bool,
    /// 额外的排除 glob（命令行 `--exclude`）。
    pub excludes: &'a [String],
    /// 保留点文件和常见开发产物。
    pub no_default_excludes: bool,
    /// 显式指定要打包的构建产物目录（相对主题目录），跳过自动探测。
    pub dist: Option<&'a Path>,
}

/// 打包结果。
pub struct BundleOutcome {
    /// 写入的 zip 文件。
    pub output: PathBuf,
    /// 主题名 / 版本（来自 theme.toml）。
    pub name: String,
    pub version: String,
    /// 实际打包的来源目录（主题目录本身，或探测到的构建产物目录）。
    pub source: PathBuf,
    /// zip 内的根文件夹名（smtc2web 要求压缩包内有且只有一个根文件夹）。
    pub root: String,
    /// 打进 zip 的文件数量。
    pub files: usize,
    /// zip 文件大小（字节）。
    pub bytes: u64,
}

/// 无论用户怎么设置都排除的文件：初始化备份目录和打包配置本身。
const ALWAYS_EXCLUDED: &[&str] = &[".smtc2web-init-backup", ".smtc2web-bundle.toml"];

/// 默认排除的开发期文件/目录（`/` 结尾表示目录，作用于任意层级）。
const DEFAULT_EXCLUDED: &[&str] = &[
    ".git",
    ".github",
    "node_modules",
    ".DS_Store",
    "Thumbs.db",
    "*.map",
    "package.json",
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
];

/// 主题目录里的可选配置文件。
const CONFIG_FILE: &str = ".smtc2web-bundle.toml";

/// 编译进目录树但只是开发依赖的目录：打包后它们在主题里没有用处，出现时给出提示。
const DEV_ONLY_DIRS: &[&str] = &["node_modules", "src", ".git"];

/// 根部没有 `theme.toml` 时，按顺序探测这些常见的构建产物目录。
/// 覆盖各框架脚手架的默认输出：Vite/Astro → `dist`，webpack/CRA → `build`，
/// Next 静态导出 → `out`，Nuxt generate → `.output/public`。
const OUTPUT_DIR_CANDIDATES: &[&str] = &["dist", "build", "out", ".output/public"];

/// 用于识别"未构建的 Vite 源码项目"的清单位置。
const PUBLIC_MANIFEST: &str = "public/theme.toml";

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct BundleConfig {
    /// 额外排除的 glob（相对主题目录）。
    exclude: Vec<String>,
    /// 可选：关闭默认排除。
    no_default_excludes: bool,
    /// 可选：显式指定要打包的构建产物目录（相对主题目录）。
    dist: Option<String>,
}

pub fn run(dir: &Path, opts: &BundleOptions<'_>) -> Result<BundleOutcome, String> {
    let dir = std::fs::canonicalize(dir)
        .map_err(|e| tf!("bundle.invalid_dir", "path" => dir.display(), "e" => e))?;
    let config = read_config(&dir);

    // 1. 定位主题目录：优先 `--dist` / 配置文件指定的构建产物目录；否则根部有
    //    theme.toml 就直接打包本目录，再退回自动探测 dist/ 等常见产物目录。
    let source = resolve_source(&dir, opts.dist, config.as_ref())?;
    let (name, version) = read_theme(&source.join("theme.toml"))?;

    // 2. 排除规则：内置 → 配置文件 → 命令行。
    let mut excludes = Vec::new();
    if !opts.no_default_excludes && !config.as_ref().is_some_and(|c| c.no_default_excludes) {
        excludes.extend(DEFAULT_EXCLUDED.iter().map(|s| s.to_string()));
    }
    if let Some(config) = &config {
        excludes.extend(config.exclude.iter().cloned());
    }
    excludes.extend(opts.excludes.iter().cloned());
    let excludes: Vec<Rule> = excludes.iter().map(|p| Rule::new(p)).collect();

    // 3. 收集文件（不包含 node_modules 等大目录，也不跟随符号链接）。
    let mut files = Vec::new();
    collect(&source, &source, &excludes, &mut files)?;
    // zip 里使用 `/` 分隔且按字典序排列，保证同样的输入得到可复现的包。
    files.sort();

    if files.is_empty() {
        return Err(tr("bundle.no_files").to_string());
    }
    if !files.iter().any(|f| f == "theme.toml") {
        return Err(tr("bundle.manifest_excluded").to_string());
    }
    warn_if_bundling_sources(&source);

    // 4. 输出路径：默认 <主题名>.zip，放在当前目录。
    //    刻意不带版本号：smtc2web 用 zip 文件名作为安装后的主题目录名，
    //    名字稳定才能在升级时原地替换；版本信息展示走 theme.toml 的 version。
    let file_name = format!("{}.zip", safe_theme_folder(&name));
    let output = match opts.output {
        Some(path) if is_zip_file(path) => path.to_path_buf(),
        Some(path) => path.join(file_name),
        None => PathBuf::from(file_name),
    };
    let output = absolute(&output)?;
    if output.exists() && !opts.force {
        return Err(tf!("bundle.output_exists", "path" => output.display()));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| tf!("bundle.create_dir_failed", "path" => parent.display(), "e" => e))?;
    }

    // 5. zip 内的根文件夹：smtc2web 导入时要求"有且只有一个根文件夹"，
    //    并用 zip 文件名（去扩展名）作为安装后的主题目录名，
    //    所以根文件夹取同名，手动解压也不会和包名对不上。
    let stem = output
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !theme_folder_ok(&stem) {
        log_warn!("{}", tf!("bundle.zip_name_warning", "name" => &stem));
    }
    let root = safe_theme_folder(&stem);

    // 输出到主题目录内部时，不要把自己（以及上次残留的临时文件）打进包里。
    // 临时文件的条目名也从真实路径推导，不按字符串拼 ".part"：扩展名写法不同
    // 时 with_extension 的结果与拼接结果对不上。
    let tmp = output.with_extension("zip.part");
    let output_rel = relative_entry(&source, &output);
    let tmp_rel = relative_entry(&source, &tmp);

    // 6. 写入 zip：先写临时文件，成功后再改名，避免失败时留下半个包。
    let file = std::fs::File::create(&tmp)
        .map_err(|e| tf!("bundle.create_failed", "path" => tmp.display(), "e" => e))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let write_result = (|| -> Result<(), String> {
        for rel in &files {
            if same_entry(rel, output_rel.as_deref()) || same_entry(rel, tmp_rel.as_deref()) {
                continue;
            }
            // smtc2web 拒绝把条目直接放在 zip 根目录的包，统一加上根文件夹前缀。
            let entry = format!("{root}/{rel}");
            zip.start_file(&entry, options)
                .map_err(|e| tf!("bundle.write_failed", "path" => entry, "e" => e))?;
            if let Err(e) = std::fs::File::open(source.join(rel))
                .and_then(|mut f| std::io::copy(&mut f, &mut zip))
            {
                return Err(tf!("bundle.read_failed", "path" => source.join(rel).display(), "e" => e));
            }
            log_info!("{}", tf!("bundle.bundling", "path" => entry));
        }
        zip.finish()
            .map_err(|e| tf!("bundle.zip_finish_failed", "e" => e))?;
        Ok(())
    })();

    if let Err(e) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // Windows 上目标存在时 rename 会失败，--force 时先删掉。
    if output.exists() {
        std::fs::remove_file(&output)
            .map_err(|e| tf!("bundle.overwrite_failed", "path" => output.display(), "e" => e))?;
    }
    std::fs::rename(&tmp, &output)
        .map_err(|e| tf!("bundle.write_output_failed", "path" => output.display(), "e" => e))?;

    let bytes = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
    Ok(BundleOutcome {
        output,
        name,
        version,
        source,
        root,
        files: files.len(),
        bytes,
    })
}

/// 解析实际要打包的目录，优先级从高到低：
/// 1. 命令行 `--dist` / 配置文件 `dist = "..."` 显式指定的目录（必须含 `theme.toml`）；
/// 2. 根部已有 `theme.toml`（静态主题，或用户直接指定了产物目录）；
/// 3. 自动探测 `dist` / `build` / `out` / `.output/public` 下含 `theme.toml` 的目录
///    （Vite 等项目把清单放在 `public/`，构建后才会复制到产物根目录）；
/// 4. 只有 `public/theme.toml` 时给出"先构建"的提示。
fn resolve_source(
    dir: &Path,
    explicit: Option<&Path>,
    config: Option<&BundleConfig>,
) -> Result<PathBuf, String> {
    let config_dist = config.and_then(|c| c.dist.as_deref()).map(Path::new);
    if let Some(dist) = explicit.or(config_dist) {
        let dist = if dist.is_absolute() {
            clean(dist)
        } else {
            clean(&dir.join(dist))
        };
        if !dist.join("theme.toml").is_file() {
            return Err(tf!("bundle.dist_missing_manifest", "path" => dist.display()));
        }
        return Ok(dist);
    }
    if dir.join("theme.toml").is_file() {
        return Ok(dir.to_path_buf());
    }
    for candidate in OUTPUT_DIR_CANDIDATES {
        let path = dir.join(candidate);
        if path.join("theme.toml").is_file() {
            log_info!("{}", tf!("bundle.using_output_dir", "path" => path.display()));
            return Ok(path);
        }
    }
    if dir.join(PUBLIC_MANIFEST).is_file() {
        return Err(tf!("bundle.build_first", "path" => dir.display()));
    }
    Err(tf!(
        "bundle.no_manifest",
        "path" => dir.join("theme.toml").display()
    ))
}

/// 读取 theme.toml，兼容 `[smtc2web.theme]` 节和顶层写法。
///
/// smtc2web 导入 zip 时会对文件内容做字面检查（必须含 `[smtc2web.theme]`），
/// 这里提前拦截，避免打出安装时才会被拒绝的包。
fn read_theme(manifest: &Path) -> Result<(String, String), String> {
    let content = std::fs::read_to_string(manifest)
        .map_err(|e| tf!("bundle.read_failed", "path" => manifest.display(), "e" => e))?;
    if !content.contains("[smtc2web.theme]") {
        return Err(tr("bundle.manifest_no_section").to_string());
    }
    let value: toml::Value = toml::from_str(&content)
        .map_err(|e| tf!("bundle.invalid_toml", "e" => e))?;
    let theme = value
        .get("smtc2web")
        .and_then(|s| s.get("theme"))
        .unwrap_or(&value);

    let name = theme
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| tr("bundle.missing_name").to_string())?;
    let version = theme
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("0.0.0")
        .to_string();
    Ok((name, version))
}

/// 读取 `.smtc2web-bundle.toml`；不存在或格式错误时退回默认规则。
fn read_config(dir: &Path) -> Option<BundleConfig> {
    let path = dir.join(CONFIG_FILE);
    let content = std::fs::read_to_string(&path).ok()?;
    match toml::from_str::<BundleConfig>(&content) {
        Ok(config) => Some(config),
        Err(e) => {
            log_warn!("{}", tf!("bundle.ignore_config", "path" => CONFIG_FILE, "e" => e));
            None
        }
    }
}

/// 递归收集相对路径（`/` 分隔），不跟随符号链接目录。
fn collect(
    root: &Path,
    dir: &Path,
    excludes: &[Rule],
    out: &mut Vec<String>,
) -> Result<(), String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| tf!("bundle.read_dir_failed", "path" => dir.display(), "e" => e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if rel.is_empty() || is_excluded(&rel, excludes) {
            continue;
        }
        // symlink_metadata 不会跟随链接：符号链接按普通文件处理，
        // 避免指向目录外（或循环）的链接把无关文件打进包里。
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            collect(root, &path, excludes, out)?;
        } else if meta.file_type().is_symlink() {
            // 只打包指向文件的链接，链接到目录时跳过（打包目标内容容易出错）。
            if path.is_file() {
                out.push(rel);
            }
        } else if meta.is_file() {
            out.push(rel);
        }
    }
    Ok(())
}

fn is_excluded(rel: &str, rules: &[Rule]) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if ALWAYS_EXCLUDED.contains(&rel) || ALWAYS_EXCLUDED.contains(&name) {
        return true;
    }
    rules.iter().any(|rule| rule.matches(rel, name))
}

/// 简单的 glob 排除规则（不引入额外依赖，语义与 .gitignore 接近）：
///
/// - 末尾 `/`：只排除目录及其下所有文件（`dist/` 排除 `dist/`、`a/dist/`，不排除同名文件）；
/// - 不含 `/`：按任意层级匹配文件或目录名（`*.map`、`node_modules`）；
/// - 含 `/`：从不带通配符的前缀匹配相对路径（`src/assets` 排除它及其下文件）；
/// - `*` 匹配一段路径内任意字符，`?` 匹配任意单个字符，`**` 匹配任意层级。
struct Rule {
    pattern: Vec<char>,
    dir_only: bool,
    anchored: bool,
}

impl Rule {
    fn new(pattern: &str) -> Self {
        let mut pattern = pattern.trim().trim_start_matches("./").to_string();
        let dir_only = pattern.ends_with('/');
        if dir_only {
            pattern.pop();
        }
        Self {
            pattern: pattern.chars().collect(),
            dir_only,
            anchored: pattern.contains('/'),
        }
    }

    fn matches(&self, rel: &str, name: &str) -> bool {
        if self.anchored {
            let path: String = self.pattern.iter().collect();
            if rel == path || rel.starts_with(&format!("{}/", path)) {
                return true;
            }
        }
        self.matches_rel(rel, name)
    }

    /// 只看规则本身是否命中这个相对路径（不处理"命中祖先目录"）。
    fn matches_rel(&self, rel: &str, name: &str) -> bool {
        if self.dir_only {
            // 目录规则：路径本身或它的任意祖先目录等于模式。
            let target = if rel == name {
                ""
            } else {
                rel.strip_suffix(name).unwrap_or("").trim_end_matches('/')
            };
            let mut candidate = target;
            loop {
                // 目录段可以按任意层级匹配（`node_modules/`、`*/node_modules/`、`a/b/`），
                // 命中的目录连同其下所有文件一起排除。
                if glob_match(&self.pattern, candidate)
                    || glob_match(&self.pattern, rel)
                    || glob_match(&self.pattern, name)
                {
                    return true;
                }
                match candidate.rsplit_once('/') {
                    Some((parent, _)) => candidate = parent,
                    None => return false,
                }
            }
        } else if self.anchored {
            glob_match(&self.pattern, rel)
        } else {
            glob_match(&self.pattern, name)
        }
    }
}

/// 支持 `*`、`?`、`**` 的递归 glob 匹配（`*` 不跨 `/`）。
///
/// 除整体匹配外，也会尝试去掉开头若干路径段后再匹配：这样 `node_modules`
/// 这类目录规则能命中任意层级的目录，`**` 也可以省略写成 `a/*/c.css`。
fn glob_match(pattern: &[char], text: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    if match_here(pattern, &text) {
        return true;
    }
    let mut segments: Vec<Vec<char>> = text.split(|c| *c == '/').map(<[char]>::to_vec).collect();
    while segments.len() > 1 {
        segments.remove(0);
        let joined: Vec<char> = segments.join(&'/');
        if match_here(pattern, &joined) {
            return true;
        }
    }
    false
}

fn match_here(pattern: &[char], text: &[char]) -> bool {
    let Some((&head, rest)) = pattern.split_first() else {
        return text.is_empty();
    };
    if head == '*' {
        // `**/`：可以跨层级；单个 `*`：只能匹配到下一个 `/` 为止。
        let (double, rest) = if rest.first() == Some(&'*') {
            let rest = &rest[1..];
            (true, rest.strip_prefix(&['/']).unwrap_or(rest))
        } else {
            (false, rest)
        };
        for i in 0..=text.len() {
            if !double && text[..i].contains(&'/') {
                break;
            }
            if match_here(rest, &text[i..]) {
                return true;
            }
        }
        return false;
    }
    let matched = !text.is_empty()
        && match head {
            '?' => text[0] != '/',
            c => text[0] == c,
        };
    matched && match_here(rest, &text[1..])
}

/// 目录里没有构建产物、却还带着源码目录时，提醒用户可能打包错了。
fn warn_if_bundling_sources(dir: &Path) {
    let has_build_output = ["index.html", "assets", "_next", ".output", ".nuxt"]
        .iter()
        .any(|name| dir.join(name).exists());
    if has_build_output {
        return;
    }
    let present: Vec<&str> = DEV_ONLY_DIRS
        .iter()
        .copied()
        .filter(|d| dir.join(d).is_dir())
        .collect();
    if !present.is_empty() {
        eprintln!(
            "{}",
            tf!("bundle.sources_note", "dirs" => present.join(" / "))
        );
        eprintln!("{}", tr("bundle.sources_hint"));
    }
}

/// 输出路径是否指向 zip 文件（`.zip` 结尾，大小写不敏感）。
fn is_zip_file(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => ext.eq_ignore_ascii_case("zip"),
        None => false,
    }
}

/// 判断名字能否直接用作 smtc2web 的主题文件夹名。
///
/// 规则对齐 smtc2web `theme_manager.rs` 的 `validate_theme_folder`：
/// zip 上传时文件名（去扩展名）会被当作安装目录名，不合法会直接拒绝导入。
fn theme_folder_ok(name: &str) -> bool {
    let invalid = name.is_empty()
        || name.len() > 100
        || matches!(name, "." | ".." | "default")
        || name.ends_with([' ', '.'])
        || name
            .chars()
            .any(|c| c.is_control() || !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ')));
    !invalid && !crate::init::is_windows_reserved_name(name)
}

/// 把主题名/版本等任意文本整理成 smtc2web 接受的文件夹/文件名。
fn safe_theme_folder(value: &str) -> String {
    let mapped: String = value
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let mut out = mapped
        .trim()
        .trim_end_matches([' ', '.', '-'])
        .to_string();
    if out.is_empty() {
        out = "theme".to_string();
    } else if out == "default" || crate::init::is_windows_reserved_name(&out) {
        out = format!("theme-{out}");
    }
    if out.len() > 100 {
        while out.len() > 100 {
            out.pop();
        }
        out = out
            .trim_end_matches([' ', '.', '-'])
            .trim()
            .to_string();
        if out.is_empty() {
            out = "theme".to_string();
        }
    }
    debug_assert!(theme_folder_ok(&out), "safe_theme_folder 生成了非法名: {out}");
    out
}

/// 把相对输出路径解析成绝对路径（与 init 的 `clean` 规则一致）。
fn absolute(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(clean(path));
    }
    let cwd = std::env::current_dir().map_err(|e| tf!("bundle.cwd_failed", "e" => e))?;
    Ok(clean(&cwd.join(path)))
}

/// Windows 上 `std::fs::canonicalize` 的结果带 `\\?\`（或 `\\?\UNC\`）前缀，而词法
/// 拼出来的绝对路径没有；两者直接 `strip_prefix` 会失配。比较前先把前缀去掉。
fn strip_verbatim(path: &Path) -> PathBuf {
    if let Some(s) = path.to_str() {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// 输出文件落在主题目录内时，返回它在包里的相对条目名（`/` 分隔），否则 `None`。
///
/// `source` 经过 `canonicalize`，而 `output` 只是词法拼出的绝对路径，Windows 上
/// 两者写法可能不同：8.3 短名（GitHub Windows Runner 的 `%TEMP%` 就是
/// `C:\Users\RUNNER~1\...`）、目录名大小写、junction 与符号链接，都会让词法
/// `strip_prefix` 失配。失配等于自检整体失效——刚写出的 zip 会被打进自己包里
/// （条目 `demo/demo.zip`）。所以直接剥离失败时改用 `canonicalize` 父目录再拼回
/// 文件名重试，短名、大小写、链接这几类差异都会被 `canonicalize` 归一。
fn relative_entry(source: &Path, output: &Path) -> Option<String> {
    let root = strip_verbatim(source);
    let direct = strip_verbatim(output)
        .strip_prefix(&root)
        .ok()
        .map(|p| p.to_path_buf());
    let rel = match direct {
        Some(rel) => rel,
        None => {
            let parent = output.parent()?;
            let name = output.file_name()?;
            let canonical_parent = strip_verbatim(&std::fs::canonicalize(parent).ok()?);
            canonical_parent
                .join(name)
                .strip_prefix(&root)
                .ok()?
                .to_path_buf()
        }
    };
    let rel = rel.to_string_lossy().replace('\\', "/");
    (!rel.is_empty()).then_some(rel)
}

/// 判断遍历到的条目是否就是输出文件（或它的临时文件）本身。
/// `files` 里的名字来自目录项，也就是磁盘上的真实写法；输出名来自调用方的拼写，
/// Windows 文件系统不区分大小写，两者可能只差在大小写，因此该平台忽略 ASCII 差异。
fn same_entry(rel: &str, target: Option<&str>) -> bool {
    let Some(target) = target else {
        return false;
    };
    if cfg!(windows) {
        rel.eq_ignore_ascii_case(target)
    } else {
        rel == target
    }
}

fn clean(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::RootDir)) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/* ======================== 测试 ======================== */
#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "smtc2web-bundle-test-{}-{}",
            std::process::id(),
            name
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, rel: &str, content: &str) {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn zip_entries(path: &Path) -> Vec<String> {
        let file = std::fs::File::open(path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().unwrap().to_string())
            .collect()
    }

    #[test]
    fn glob_semantics() {
        let g = |p: &str, t: &str| glob_match(&p.chars().collect::<Vec<_>>(), t);
        assert!(g("*.map", "a.js.map"));
        assert!(!g("*.map", "assets/a.map/x"));
        assert!(g("assets/*", "assets/index.js"));
        assert!(g("**/*.css", "a/b/c.css"));
        assert!(g("a?c.js", "abc.js"));
        assert!(g("dist/_next/**", "dist/_next/static/x.js"));
        assert!(!g("dist", "dist/a.js"));
        // 去掉开头路径段只是为了支持目录规则，所以 `*` 的语义按"任意层级"理解：
        // 规则 `*.map` 会排除 `assets/index.js.map`，但不会排除 `assets/map/index.js`。
        assert!(!g("*.map", "assets/map/index.js"));
    }

    #[test]
    fn exclude_rules() {
        let rule = |p: &str| Rule::new(p);
        let hit = |r: &Rule, rel: &str| r.matches(rel, rel.rsplit('/').next().unwrap());

        assert!(hit(&rule("node_modules/"), "node_modules/react/index.js"));
        assert!(hit(&rule("node_modules/"), "a/node_modules/index.js"));
        assert!(!hit(&rule("node_modules/"), "node_modules.js"), "目录规则不命中同名文件");
        assert!(hit(&rule("*.map"), "assets/index.js.map"));
        assert!(!hit(&rule("*.map"), "assets/map/index.js"));
        // 带路径的规则只匹配根目录。
        assert!(hit(&rule("src/assets"), "src/assets/logo.png"));
        assert!(!hit(&rule("src/assets"), "app/src/assets/logo.png"));
        // 带路径的目录规则：命中任意层级的该目录，并排除其下所有文件。
        assert!(hit(&rule("a/.git/"), "a/.git/config"));
        assert!(!hit(&rule("a/.git/"), "b/.git/config"));
        assert!(hit(&rule("**/node_modules/"), "a/b/node_modules/index.js"));
        assert!(hit(&rule("*/node_modules/"), "a/b/node_modules/index.js"));
    }

    #[test]
    fn bundles_theme_with_default_excludes() {
        let dir = temp_dir("basic");
        write(&dir, "theme.toml", "[smtc2web.theme]\nname = \"demo\"\nversion = \"1.2.3\"\n");
        write(&dir, "index.html", "<html></html>");
        write(&dir, "assets/index.js", "js");
        write(&dir, "assets/index.js.map", "map");
        write(&dir, "package.json", "{}");
        write(&dir, "node_modules/lib/a.js", "a");
        write(&dir, ".git/config", "git");
        write(&dir, ".smtc2web-init-backup/1/x", "bak");
        // 不含分隔符的规则匹配任意文件/目录名（与 .gitignore 一致）。
        write(&dir, ".smtc2web-bundle.toml", "exclude = [\"secret*\"]");
        write(&dir, "secret.txt", "s");

        let out = dir.join("out").join("demo.zip");
        let outcome = run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(outcome.name, "demo");
        assert_eq!(outcome.version, "1.2.3");
        assert_eq!(outcome.root, "demo");
        // smtc2web 要求 zip 内有且只有一个根文件夹，条目统一带 `<包名>/` 前缀。
        assert_eq!(
            zip_entries(&out),
            ["demo/assets/index.js", "demo/index.html", "demo/theme.toml"]
        );
        assert!(!dir.join("out/demo.zip.part").exists(), "临时文件应被改名");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_output_name_is_theme_name_only() {
        let dir = temp_dir("default-name");
        write(&dir, "theme.toml", "[smtc2web.theme]\nname = \"my/theme\"\nversion = \"0.2.0\"\n");
        write(&dir, "index.html", "<html></html>");

        let outcome = run(&dir, &BundleOptions::default()).unwrap();
        // 名称里的非法字符被替换；默认包名只含主题名、不带版本号，
        // 这样升级时导入同名 zip 会原地替换 smtc2web 里的主题目录。
        assert_eq!(outcome.name, "my/theme");
        assert_eq!(outcome.version, "0.2.0");
        assert_eq!(
            outcome.output,
            std::env::current_dir().unwrap().join("my-theme.zip")
        );
        assert!(outcome.output.is_file());
        assert_eq!(
            zip_entries(&outcome.output),
            ["my-theme/index.html", "my-theme/theme.toml"]
        );
        let _ = std::fs::remove_file(&outcome.output);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_detects_build_output_when_manifest_lives_in_public() {
        let dir = temp_dir("vite-project");
        // 源码项目：清单在 public/，构建后才出现在 dist/ 根目录。
        write(&dir, "public/theme.toml", "[smtc2web.theme]\nname = \"demo\"\nversion = \"1.0.0\"\n");
        write(&dir, "src/main.ts", "source");
        write(&dir, "package.json", "{}");
        write(&dir, "vite.config.ts", "//");
        write(&dir, "node_modules/lib/a.js", "a");
        write(&dir, "dist/theme.toml", "[smtc2web.theme]\nname = \"demo\"\nversion = \"1.0.0\"\n");
        write(&dir, "dist/index.html", "<html></html>");
        write(&dir, "dist/assets/app.js", "js");

        let out = dir.join("demo.zip");
        let outcome = run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(outcome.source, dir.canonicalize().unwrap().join("dist"));
        assert_eq!(outcome.root, "demo");
        // 打包的是 dist/ 的内容，不是源码目录。
        assert_eq!(
            zip_entries(&out),
            ["demo/assets/app.js", "demo/index.html", "demo/theme.toml"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unbuilt_public_project_hints_to_build() {
        let dir = temp_dir("unbuilt");
        write(&dir, "public/theme.toml", "[smtc2web.theme]\nname = \"demo\"\n");
        write(&dir, "src/App.vue", "<template/>");
        let err = run(&dir, &BundleOptions::default())
            .err()
            .expect("只有 public/theme.toml 时应提示先构建");
        assert!(err.contains("build"), "错误里应包含构建提示: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_dist_overrides_root_manifest() {
        let dir = temp_dir("explicit-dist");
        write(&dir, "theme.toml", "[smtc2web.theme]\nname = \"root-theme\"\n");
        write(&dir, "index.html", "root");
        write(&dir, "static/theme.toml", "[smtc2web.theme]\nname = \"built-theme\"\nversion = \"2.0.0\"\n");
        write(&dir, "static/index.html", "built");

        let out = dir.join("built.zip");
        let outcome = run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                dist: Some(Path::new("static")),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(outcome.name, "built-theme");
        assert_eq!(zip_entries(&out), ["built/index.html", "built/theme.toml"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dist_without_manifest_errors() {
        let dir = temp_dir("dist-no-manifest");
        write(&dir, "public/theme.toml", "[smtc2web.theme]\nname = \"demo\"\n");
        let err = run(
            &dir,
            &BundleOptions {
                dist: Some(Path::new("dist")),
                ..Default::default()
            },
        )
        .err()
        .expect("--dist 指向的目录缺清单时应报错");
        assert!(err.contains("theme.toml"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_file_can_set_dist() {
        let dir = temp_dir("config-dist");
        write(&dir, ".smtc2web-bundle.toml", "dist = \"pkg\"\n");
        write(&dir, "public/theme.toml", "[smtc2web.theme]\nname = \"ignored\"\n");
        write(&dir, "pkg/theme.toml", "[smtc2web.theme]\nname = \"cfg\"\nversion = \"1.0.0\"\n");
        write(&dir, "pkg/index.html", "x");

        let out = dir.join("cfg.zip");
        let outcome = run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(outcome.name, "cfg");
        assert_eq!(zip_entries(&out), ["cfg/index.html", "cfg/theme.toml"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_without_smtc2web_section_is_rejected() {
        let dir = temp_dir("no-section");
        // smtc2web 导入时会字面检查 [smtc2web.theme]，缺了它的包无法安装。
        write(&dir, "theme.toml", "name = \"demo\"\nversion = \"1.0.0\"\n");
        write(&dir, "index.html", "x");
        let err = run(&dir, &BundleOptions::default())
            .err()
            .expect("缺 [smtc2web.theme] 节时应报错");
        assert!(err.contains("[smtc2web.theme]"), "错误里应指明缺失的配置节: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_root_folder_is_sanitized() {
        let dir = temp_dir("root-sanitize");
        write(&dir, "theme.toml", "[smtc2web.theme]\nname = \"demo\"\n");
        write(&dir, "index.html", "x");
        // 用户自定义的包名含非法字符：根文件夹名清理成 smtc2web 可接受的写法。
        let out = dir.join("bad #name.zip");
        let outcome = run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(outcome.root, "bad -name");
        assert_eq!(
            zip_entries(&out),
            ["bad -name/index.html", "bad -name/theme.toml"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_to_overwrite_without_force() {
        let dir = temp_dir("exists");
        write(&dir, "theme.toml", "[smtc2web.theme]\nname = \"demo\"\n");
        write(&dir, "index.html", "<html></html>");
        let out = dir.join("demo.zip");
        std::fs::write(&out, "old").unwrap();

        let err = run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                ..Default::default()
            },
        )
        .err()
        .expect("已存在时应报错");
        assert!(err.contains("--force"));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "old");

        run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                force: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            zip_entries(&out),
            ["demo/index.html", "demo/theme.toml"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 回归：输出路径的写法与 `canonicalize` 的结果不一致时，仍然不能把自己打进包里。
    /// CI 的 Windows Runner 上 `%TEMP%` 是 8.3 短名（`C:\Users\RUNNER~1\...`），
    /// 词法 `strip_prefix` 与之失配，旧实现因此多打出条目 `demo/demo.zip`。
    /// 这里用大小写不同的拼写复现同一类失配（Windows 忽略大小写，同一份文件可写）。
    #[cfg(windows)]
    #[test]
    fn self_exclusion_survives_path_spelling() {
        let dir = temp_dir("spelling");
        write(&dir, "theme.toml", "[smtc2web.theme]\nname = \"demo\"\n");
        write(&dir, "index.html", "<html></html>");
        let spelled = std::path::PathBuf::from(dir.to_string_lossy().to_uppercase());
        // 先探一下环境是否接受变体拼写的写入：只认原样路径的沙箱会失败，那就跳过；
        // CI 的 Windows Runner 是真文件系统，不会有这个问题。
        if std::fs::write(spelled.join("probe"), "x").is_err() {
            eprintln!("跳过：环境不接受变体拼写 {spelled:?}");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let _ = std::fs::remove_file(spelled.join("probe"));
        // 旧包按大写拼写写入：目录遍历拿到的条目名是磁盘上的 "DEMO.ZIP"，
        // 而下面传给 bundle 的输出名是小写 "demo.zip"，两者只差大小写。
        std::fs::write(dir.join("DEMO.ZIP"), "old").unwrap();

        run(
            &dir,
            &BundleOptions {
                output: Some(&spelled.join("demo.zip")),
                force: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            zip_entries(&spelled.join("demo.zip")),
            ["demo/index.html", "demo/theme.toml"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn requires_theme_toml() {
        let dir = temp_dir("no-manifest");
        write(&dir, "index.html", "<html></html>");
        let err = run(&dir, &BundleOptions::default())
            .err()
            .expect("缺少 theme.toml 时应报错");
        assert!(err.contains("theme.toml"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_and_cli_excludes_are_applied() {
        let dir = temp_dir("config");
        write(&dir, "theme.toml", "[smtc2web.theme]\nname = \"demo\"\n");
        write(&dir, "index.html", "<html></html>");
        write(&dir, "src/App.vue", "<template/>");
        write(&dir, "assets/big.js", "x");
        write(&dir, ".smtc2web-bundle.toml", "exclude = [\"src\"]\n");

        let out = dir.join("demo.zip");
        run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                force: true,
                excludes: &["assets".to_string()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(zip_entries(&out), ["demo/index.html", "demo/theme.toml"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_default_excludes_keeps_everything() {
        let dir = temp_dir("keep-all");
        write(&dir, "theme.toml", "[smtc2web.theme]\nname = \"demo\"\n");
        write(&dir, "package.json", "{}");
        write(&dir, "a.map", "m");
        let out = dir.join("demo.zip");
        run(
            &dir,
            &BundleOptions {
                output: Some(&out),
                force: true,
                no_default_excludes: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            zip_entries(&out),
            ["demo/a.map", "demo/package.json", "demo/theme.toml"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_folder_names_follow_smtc2web_rules() {
        assert!(theme_folder_ok("my-theme"));
        assert!(theme_folder_ok("主题_01"));
        assert!(theme_folder_ok("Some Theme"));
        assert!(!theme_folder_ok("default"), "与内置主题目录冲突");
        assert!(!theme_folder_ok("a/b"));
        assert!(!theme_folder_ok("CON"));
        assert!(!theme_folder_ok(""), "空名非法");
        assert!(!theme_folder_ok(&"x".repeat(101)), "超长名非法");

        assert_eq!(safe_theme_folder("My/Theme:v2"), "My-Theme-v2");
        assert_eq!(safe_theme_folder("  spaced name. "), "spaced name");
        assert_eq!(safe_theme_folder("default"), "theme-default");
        assert_eq!(safe_theme_folder("con"), "theme-con");
        assert_eq!(safe_theme_folder("***"), "theme");
        let long = safe_theme_folder(&"x".repeat(150));
        assert!(theme_folder_ok(&long), "清理后的名字必须可用: {long}");
    }
}
