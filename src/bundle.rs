//! `bundle` 子命令：把构建好的主题目录打包成可上传的 zip 主题文件。
//!
//! 流程：
//! 1. 读取 `theme.toml` 校验这是一个 smtc2web 主题，取出名称/版本用于默认文件名；
//! 2. 递归收集目录下的文件，套用排除规则（内置默认 + 用户 glob + `--exclude`）；
//! 3. 用 deflate 压缩写入 zip，每个条目都带 `theme.toml`，所以 zip 本身就是一个独立主题；
//! 4. 如果目录里已有 `dist/` 等构建产物，会提示可能打包了源码而不是构建结果。

use crate::{i18n::tr, log_info, log_warn, tf};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

/// 打包选项。
pub struct BundleOptions<'a> {
    /// 输出位置：`.zip` 结尾视为文件，否则视为目录（目录内用默认文件名）。
    pub output: Option<&'a Path>,
    /// 覆盖已存在的文件。
    pub force: bool,
    /// 额外的排除 glob（命令行 `--exclude`）。
    pub excludes: &'a [String],
    /// 保留点文件和常见开发产物。
    pub no_default_excludes: bool,
}

/// 打包结果。
pub struct BundleOutcome {
    /// 写入的 zip 文件。
    pub output: PathBuf,
    /// 主题名 / 版本（来自 theme.toml）。
    pub name: String,
    pub version: String,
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

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct BundleConfig {
    /// 额外排除的 glob（相对主题目录）。
    exclude: Vec<String>,
    /// 可选：关闭默认排除。
    no_default_excludes: bool,
}

pub fn run(dir: &Path, opts: &BundleOptions<'_>) -> Result<BundleOutcome, String> {
    let dir = std::fs::canonicalize(dir)
        .map_err(|e| tf!("bundle.invalid_dir", "path" => dir.display(), "e" => e))?;
    let manifest = dir.join("theme.toml");
    if !manifest.is_file() {
        return Err(tf!("bundle.no_manifest", "path" => manifest.display()));
    }
    let (name, version) = read_theme(&manifest)?;

    // 1. 排除规则：内置 → 配置文件 → 命令行。
    let config = read_config(&dir);
    let mut excludes = Vec::new();
    if !opts.no_default_excludes && !config.as_ref().is_some_and(|c| c.no_default_excludes) {
        excludes.extend(DEFAULT_EXCLUDED.iter().map(|s| s.to_string()));
    }
    if let Some(config) = &config {
        excludes.extend(config.exclude.iter().cloned());
    }
    excludes.extend(opts.excludes.iter().cloned());
    let excludes: Vec<Rule> = excludes.iter().map(|p| Rule::new(p)).collect();

    // 2. 收集文件（不包含 node_modules 等大目录，也不跟随符号链接）。
    let mut files = Vec::new();
    collect(&dir, &dir, &excludes, &mut files)?;
    // zip 里使用 `/` 分隔且按字典序排列，保证同样的输入得到可复现的包。
    files.sort();

    if files.is_empty() {
        return Err(tr("bundle.no_files").to_string());
    }
    if !files.iter().any(|f| f == "theme.toml") {
        return Err(tr("bundle.manifest_excluded").to_string());
    }
    warn_if_bundling_sources(&dir);

    // 3. 输出路径：默认 <主题名>-<版本>.zip，放在当前目录。
    let file_name = format!("{}-{}.zip", safe_file_stem(&name), safe_file_stem(&version));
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
    // 输出到主题目录内部时，不要把自己（以及上次残留的临时文件）打进包里。
    let output_rel = output
        .strip_prefix(&dir)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"));
    let tmp_rel = output_rel.as_ref().map(|p| format!("{}.part", p));

    // 4. 写入 zip：先写临时文件，成功后再改名，避免失败时留下半个包。
    let tmp = output.with_extension("zip.part");
    let file = std::fs::File::create(&tmp)
        .map_err(|e| tf!("bundle.create_failed", "path" => tmp.display(), "e" => e))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let write_result = (|| -> Result<(), String> {
        for rel in &files {
            if Some(rel) == output_rel.as_ref() || Some(rel) == tmp_rel.as_ref() {
                continue;
            }
            zip.start_file(rel, options)
                .map_err(|e| tf!("bundle.write_failed", "path" => rel, "e" => e))?;
            if let Err(e) = std::fs::File::open(dir.join(rel))
                .and_then(|mut f| std::io::copy(&mut f, &mut zip))
            {
                return Err(tf!("bundle.read_failed", "path" => dir.join(rel).display(), "e" => e));
            }
            log_info!("{}", tf!("bundle.bundling", "path" => rel));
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
        files: files.len(),
        bytes,
    })
}

/// 读取 theme.toml，兼容 `[smtc2web.theme]` 节和顶层写法。
fn read_theme(manifest: &Path) -> Result<(String, String), String> {
    let content = std::fs::read_to_string(manifest)
        .map_err(|e| tf!("bundle.read_failed", "path" => manifest.display(), "e" => e))?;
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

/// 主题名/版本可能包含路径分隔符等字符，文件名里统一替换掉。
fn safe_file_stem(value: &str) -> String {
    let stem: String = value
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let stem = stem.trim().trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        "theme".to_string()
    } else {
        stem.to_string()
    }
}

/// 把相对输出路径解析成绝对路径（与 init 的 `clean` 规则一致）。
fn absolute(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(clean(path));
    }
    let cwd = std::env::current_dir().map_err(|e| tf!("bundle.cwd_failed", "e" => e))?;
    Ok(clean(&cwd.join(path)))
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
                force: false,
                excludes: &[],
                no_default_excludes: false,
            },
        )
        .unwrap();

        assert_eq!(outcome.name, "demo");
        assert_eq!(outcome.version, "1.2.3");
        assert_eq!(zip_entries(&out), ["assets/index.js", "index.html", "theme.toml"]);
        assert!(!dir.join("out/demo.zip.part").exists(), "临时文件应被改名");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_output_name_uses_theme_name_and_version() {
        let dir = temp_dir("default-name");
        write(&dir, "theme.toml", "name = \"my/theme\"\nversion = \"0.2.0\"\n");
        write(&dir, "index.html", "<html></html>");

        let outcome = run(
            &dir,
            &BundleOptions {
                output: None,
                force: false,
                excludes: &[],
                no_default_excludes: false,
            },
        )
        .unwrap();
        // 顶层写法也能读取；名称里的 `/` 被替换，文件落在当前目录。
        assert_eq!(outcome.name, "my/theme");
        assert_eq!(outcome.output, std::env::current_dir().unwrap().join("my-theme-0.2.0.zip"));
        assert!(outcome.output.is_file());
        let _ = std::fs::remove_file(&outcome.output);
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
                force: false,
                excludes: &[],
                no_default_excludes: false,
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
                excludes: &[],
                no_default_excludes: false,
            },
        )
        .unwrap();
        assert_eq!(zip_entries(&out), ["index.html", "theme.toml"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn requires_theme_toml() {
        let dir = temp_dir("no-manifest");
        write(&dir, "index.html", "<html></html>");
        let err = run(
            &dir,
            &BundleOptions {
                output: None,
                force: false,
                excludes: &[],
                no_default_excludes: false,
            },
        )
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
                no_default_excludes: false,
            },
        )
        .unwrap();
        assert_eq!(zip_entries(&out), ["index.html", "theme.toml"]);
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
                excludes: &[],
                no_default_excludes: true,
            },
        )
        .unwrap();
        assert_eq!(zip_entries(&out), ["a.map", "package.json", "theme.toml"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
