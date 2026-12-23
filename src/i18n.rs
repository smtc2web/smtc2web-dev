//! Command-line internationalization.
//!
//! English is the canonical language and the fallback whenever the requested
//! language is unknown or a key is missing. Chinese is selected automatically
//! for `zh*` locales (via `--lang`, `SMTC2WEB_LANG`, or the system locale).
//!
//! All user-facing CLI text lives in the [`EN`] / [`ZH`] tables. Keep both
//! tables in sync: the tests at the bottom verify that every English key has a
//! Chinese counterpart.

use std::ffi::OsString;
use std::sync::OnceLock;

/// Supported UI languages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Language {
    /// Canonical language and fallback for unknown locales.
    #[default]
    En,
    Zh,
}

static LANGUAGE: OnceLock<Language> = OnceLock::new();

/// Detect the UI language from `--lang` / `-L`, then the environment, then the
/// system locale, and return argv with the language arguments removed.
///
/// The language flag is handled before clap runs so that translated help text
/// is already active, and so it works both before and after a subcommand
/// (clap is configured with `args_conflicts_with_subcommands`).
/// Must be called before clap builds its help text.
pub fn init() -> Vec<OsString> {
    let args: Vec<OsString> = std::env::args_os().collect();
    let detected = arg_language(&args)
        .or_else(env_language)
        .or_else(locale_language)
        .unwrap_or_default(); // English first: unknown locales fall back to English.
    let _ = LANGUAGE.set(detected);
    strip_lang_args(args)
}

fn language() -> Language {
    *LANGUAGE.get_or_init(Language::default)
}

/// Parse `--lang <LANG>`, `--lang=<LANG>`, `--language <LANG>` or `-L<LANG>`.
/// Arguments after a bare `--` belong to a scaffold command and are ignored.
fn arg_language(args: &[OsString]) -> Option<Language> {
    let mut trailing = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_string_lossy();
        if trailing {
            i += 1;
            continue;
        }
        if arg == "--" {
            trailing = true;
            i += 1;
            continue;
        }
        let value = if let Some(v) = arg.strip_prefix("--lang=") {
            Some(v.to_string())
        } else if let Some(v) = arg.strip_prefix("--language=") {
            Some(v.to_string())
        } else if arg == "--lang" || arg == "--language" || arg == "-L" {
            args.get(i + 1).map(|v| v.to_string_lossy().into_owned())
        } else if let Some(v) = arg.strip_prefix("-L") {
            if v.is_empty() {
                None
            } else {
                Some(v.to_string())
            }
        } else {
            None
        };
        if let Some(value) = value
            && let Some(lang) = parse_language(&value)
        {
            return Some(lang);
        }
        i += 1;
    }
    None
}

/// Remove the language flag (and its value) from argv before handing it to clap.
fn strip_lang_args(args: Vec<OsString>) -> Vec<OsString> {
    let mut out = Vec::with_capacity(args.len());
    let mut iter = args.into_iter().peekable();
    // Keep argv[0] (the program name) untouched.
    if let Some(program) = iter.next() {
        out.push(program);
    }
    let mut trailing = false;
    while let Some(arg) = iter.next() {
        let text = arg.to_string_lossy().into_owned();
        if trailing || text == "--" {
            if text == "--" {
                trailing = true;
            }
            out.push(arg);
            continue;
        }
        let takes_value = text == "--lang" || text == "--language" || text == "-L";
        let inline = text.starts_with("--lang=")
            || text.starts_with("--language=")
            || (text.starts_with("-L") && text.len() > 2);
        if takes_value {
            // Drop the value that follows, if any.
            if iter.peek().is_some() {
                let next = iter.peek().unwrap().to_string_lossy();
                if !next.starts_with('-') {
                    let _ = iter.next();
                }
            }
        } else if !inline {
            out.push(arg);
        }
    }
    out
}

fn env_language() -> Option<Language> {
    std::env::var("SMTC2WEB_LANG")
        .ok()
        .and_then(|v| parse_language(&v))
}

fn locale_language() -> Option<Language> {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Some(lang) = std::env::var(key).ok().and_then(|v| parse_language(&v)) {
            return Some(lang);
        }
    }
    None
}

/// Accept `zh`, `zh_CN.UTF-8`, `en-US`, `English`, `C`, etc.
fn parse_language(value: &str) -> Option<Language> {
    let value = value.trim().to_ascii_lowercase();
    if value.is_empty() {
        return None;
    }
    let stem = value.split(['.', '@']).next().unwrap_or(&value);
    if stem.starts_with("zh") {
        Some(Language::Zh)
    } else if stem.starts_with("en") || stem == "english" || stem == "c" || stem == "posix" {
        Some(Language::En)
    } else {
        None
    }
}

fn table(lang: Language) -> &'static [(&'static str, &'static str)] {
    match lang {
        Language::En => EN,
        Language::Zh => ZH,
    }
}

fn lookup(lang: Language, key: &str) -> Option<&'static str> {
    table(lang).iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// Translate `key` into the active language (English on miss).
pub fn tr(key: &str) -> &'static str {
    lookup(language(), key)
        .or_else(|| lookup(Language::En, key))
        .unwrap_or("(untranslated)")
}

/// Translate `key` and substitute `{name}` placeholders with `vars`.
pub fn tf(key: &str, vars: &[(&str, &str)]) -> String {
    substitute(tr(key), vars)
}

fn substitute(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (name, value) in vars {
        out = out.replace(&format!("{{{}}}", name), value);
    }
    out
}

/// Convenience macros: `tf!("key")`, `tf!("key", "name" => value)`.
#[macro_export]
macro_rules! tf {
    ($key:expr) => {
        $crate::i18n::tf($key, &[])
    };
    ($key:expr, $($name:expr => $value:expr),+ $(,)?) => {{
        $crate::i18n::tf($key, &[$(($name, &::std::format!("{}", $value))),+])
    }};
}

/// Canonical English strings. Every key must also appear in [`ZH`].
pub static EN: &[(&str, &str)] = &[
    /* ---------- clap help ---------- */
    (
        "cli.about",
        "CLI tool for smtc2web themes: preview server, project init and bundling",
    ),
    (
        "cli.cmd.init",
        "Initialize a smtc2web theme project with a mainstream frontend framework",
    ),
    (
        "cli.cmd.bundle",
        "Bundle a built theme directory into an uploadable zip file",
    ),
    (
        "cli.cmd.mcp",
        "Start the MCP (Model Context Protocol) server over stdio for AI clients",
    ),
    (
        "cli.lang",
        "UI language (zh | en; also reads SMTC2WEB_LANG or the system locale)",
    ),
    (
        "cli.lang_after_help",
        "Language: --lang zh|en, or SMTC2WEB_LANG; auto-detected from the system locale (English by default).",
    ),
    ("cli.serve.port", "Port to listen on"),
    ("cli.serve.host", "Address to listen on"),
    ("cli.serve.no_open", "Do not open the browser automatically"),
    (
        "cli.serve.vite",
        "Force Vite mode (same as --framework vite)",
    ),
    (
        "cli.serve.vite_port",
        "Internal port of the underlying framework dev server",
    ),
    (
        "cli.serve.framework",
        "Underlying framework: auto / none / vite / next / nuxt / astro / svelte / webpack / vue-cli / angular / script",
    ),
    (
        "cli.serve.process_filter",
        "Media process filter (defaults to smtc2web's config.toml, then \"*\")",
    ),
    (
        "cli.serve.path",
        "Theme directory (must contain theme.toml)",
    ),
    ("cli.init.template", "Framework template (default: vue)"),
    (
        "cli.init.path",
        "Project directory (default: current directory)",
    ),
    (
        "cli.init.name",
        "Theme name written to theme.toml's name field (default: directory name)",
    ),
    (
        "cli.init.author",
        "Theme author (default: current system username)",
    ),
    (
        "cli.init.type",
        "Theme data type: sse (EventSource /api/now/stream) or json (/api/now polling) (default: sse)",
    ),
    (
        "cli.init.no_scaffold",
        "Skip framework scaffolding and only generate smtc2web theme files",
    ),
    (
        "cli.init.in_place",
        "Run scaffolding directly in the target directory (existing files are not deleted)",
    ),
    (
        "cli.init.overwrite",
        "Overwrite existing example files (backed up to .smtc2web-init-backup/ first)",
    ),
    (
        "cli.init.dev",
        "Start the preview server immediately after initialization",
    ),
    (
        "cli.init.extra_args",
        "Extra arguments passed to the scaffold command, separated by `--`",
    ),
    (
        "cli.init.after_help",
        "\
Framework templates (select with --template, default vue):\
\n  vue      Vue 3 + Vite\
\n  react    React + Vite\
\n  svelte   Svelte + Vite\
\n  next     Next.js (App Router)\
\n  astro    Astro\
\n  nuxt     Nuxt\
\n\
\nExamples:\
\n  smtc2web-dev init                             Generate a Vue theme in the current directory\
\n  smtc2web-dev init my-theme --template react    Generate a React theme in a new my-theme directory\
\n  smtc2web-dev init --template next --name \"My Theme\"  Theme name written to theme.toml\
\n  smtc2web-dev init --type sse                  Generate an SSE theme using /api/now/stream\
\n  smtc2web-dev init . --template vue --in-place  Complete theme files in an existing Vite project\
\n  smtc2web-dev init --dev                       Initialize and immediately start the preview server",
    ),
    (
        "cli.bundle.path",
        "Theme directory (default: current directory); when it has no theme.toml, the build output (dist/ etc.) is auto-detected",
    ),
    (
        "cli.bundle.output",
        "Output zip file (defaults to <name>.zip; a path ending in .zip is treated as a file, otherwise as a directory)",
    ),
    ("cli.bundle.force", "Overwrite an existing output file"),
    (
        "cli.bundle.exclude",
        "Additional glob patterns to exclude (relative to the theme directory, repeatable, e.g. --exclude \"*.map\")",
    ),
    (
        "cli.bundle.no_default_excludes",
        "Disable default exclusions; keep dotfiles and common dev artifacts",
    ),
    (
        "cli.bundle.dist",
        "Build output directory to bundle (relative to the theme directory); overrides auto-detection",
    ),
    (
        "cli.bundle.after_help",
        "\
Always excluded: .smtc2web-init-backup/, .smtc2web-bundle.toml\
\nExcluded by default (disable with --no-default-excludes):\
\n  .git/  .github/  node_modules/  .DS_Store  Thumbs.db\
\n  *.map  package.json  package-lock.json  yarn.lock  pnpm-lock.yaml  bun.lock  bun.lockb\
\n\
\nBuild output resolution (for projects whose theme.toml lives in public/, e.g. Vite):\
\n  explicit --dist / config `dist` > auto-detect dist, build, out, .output/public\
\n\
\nZip layout: every entry is wrapped in a single root folder named after the zip file\
\n(the structure the smtc2web theme import requires: <root>/theme.toml, ...).\
\nThe default zip name is <theme-name>.zip without a version suffix: smtc2web installs\
\nthe theme under the zip's file name, so re-importing the same name upgrades in place.\
\n\
\nPut a .smtc2web-bundle.toml in the theme directory to customize:\
\n  exclude = [\"*.ts\", \"src\"]   # extra glob patterns to exclude\
\n  no_default_excludes = true    # optional: disable default exclusions\
\n  dist = \"dist\"                 # optional: build output directory\
\n\
\nExamples:\
\n  smtc2web-dev bundle                    Bundle the current project (auto-detects dist/)\
\n  smtc2web-dev bundle dist               Bundle the dist directory explicitly\
\n  smtc2web-dev bundle --dist static      Bundle a custom build output directory\
\n  smtc2web-dev bundle dist -o build/     Write to build/<name>.zip\
\n  smtc2web-dev bundle dist --force       Overwrite an existing zip",
    ),
    (
        "cli.mcp.process_filter",
        "Media process filter (defaults to smtc2web's config.toml, then \"*\")",
    ),
    /* ---------- main ---------- */
    (
        "msg.media_worker_failed",
        "Error: media event worker failed: {e}",
    ),
    (
        "msg.media_worker_failed_log",
        "Media event worker failed: {e}",
    ),
    ("msg.tokio_runtime", "Failed to create the tokio runtime"),
    (
        "msg.unknown_template",
        "Error: unknown framework template '{template}'",
    ),
    (
        "msg.unknown_theme_type",
        "Error: unknown theme type '{type}' (expected sse or json)",
    ),
    ("msg.error_suffix", "Error: {e}"),
    (
        "init.banner",
        "smtc2web-dev init - initializing {template} ({type}) theme",
    ),
    ("init.dir", "  Directory: {path}"),
    ("init.done", "{bar} Theme initialization complete"),
    ("init.field_dir", "  Directory: {path}"),
    ("init.field_framework", "  Framework: {id}"),
    ("init.field_type", "  Type:    {type}"),
    ("init.field_git", "  Git:     {status}"),
    ("init.git_created", "repository initialized"),
    ("init.git_existing", "existing repository kept"),
    ("init.field_scaffold", "  Scaffold: {status}"),
    ("init.scaffold_generated", "generated"),
    (
        "init.scaffold_skipped",
        "skipped (only smtc2web theme files were generated)",
    ),
    ("init.field_files", "  Files:   {n}"),
    ("init.field_overwritten", "  Overwritten: {n} files"),
    (
        "init.field_backup",
        "  Backup:  original files were backed up to {path}",
    ),
    ("init.next_steps", "Next steps:"),
    (
        "init.next_manual",
        "  1. Run the scaffold command manually (see above), or re-run this command",
    ),
    (
        "init.next_install_2",
        "  2. Install dependencies and start the preview:",
    ),
    (
        "init.next_install_1",
        "  1. Install dependencies and start the preview:",
    ),
    (
        "init.dev_starting",
        "--dev specified, starting the preview server...",
    ),
    ("bundle.banner", "smtc2web-dev bundle - bundling theme"),
    ("bundle.done", "{bar} Theme bundle complete"),
    ("bundle.field_theme", "  Theme:   {name} v{version}"),
    ("bundle.field_output", "  Output:  {path}"),
    ("bundle.field_source", "  Source:  {path} (auto-detected build output)"),
    ("bundle.field_root", "  Layout:  {root}/…"),
    ("bundle.field_files", "  Content: {n} files"),
    ("bundle.field_size", "  Compressed: {size}"),
    (
        "bundle.publish",
        "Upload the zip to the smtc2web theme page to publish.",
    ),
    ("serve.banner", "smtc2web-dev - theme development server"),
    (
        "serve.invalid_dir",
        "Error: invalid theme directory '{path}': {e}",
    ),
    ("serve.no_manifest", "Error: theme.toml not found in {path} (root or public/)"),
    (
        "serve.invalid_host",
        "Warning: invalid listen address '{host}', using 127.0.0.1",
    ),
    (
        "serve.detected",
        "Detected {name} project, starting dev server...",
    ),
    (
        "serve.fallback_static",
        "Warning: framework dev server failed to start, falling back to static mode",
    ),
    (
        "serve.bind_failed",
        "Error: cannot listen on {address}:{port}: {e}",
    ),
    (
        "serve.framework_line",
        "  Framework:  http://localhost:{port} (reverse proxy, including WebSocket HMR)",
    ),
    ("serve.watching", "  File watching enabled"),
    ("serve.open_failed", "Warning: failed to open browser: {e}"),
    (
        "serve.shutdown_signal",
        "Received exit signal, shutting down...",
    ),
    (
        "serve.shutdown_child",
        "Framework process exited, shutting down...",
    ),
    ("serve.shutdown_done", "Development server stopped"),
    /* ---------- init ---------- */
    (
        "init.create_dir_failed",
        "Failed to create directory {path}: {e}",
    ),
    (
        "init.existing_theme",
        "Note: public/theme.toml already exists; skipping scaffold and only completing theme files",
    ),
    (
        "init.scaffold_no_files",
        "Warning: scaffold produced no files (the directory may be non-empty); continuing to generate smtc2web theme files",
    ),
    (
        "init.scaffold_hint",
        "      Hint: use --in-place for an existing project, or choose an empty directory",
    ),
    (
        "init.scaffold_failed",
        "Warning: scaffold command failed: {e}",
    ),
    (
        "init.scaffold_continue",
        "      Continuing to generate smtc2web theme files; run the scaffold command manually and re-run init later if needed",
    ),
    ("init.merge_failed", "Failed to merge scaffold output: {e}"),
    ("init.skip_existing", "Skipping existing file: {path}"),
    ("init.backup_failed", "Failed to back up {path}: {e}"),
    ("init.write_failed", "Failed to write {path}: {e}"),
    ("init.writing", "Writing {path}"),
    (
        "init.patch_package_failed",
        "Failed to patch package.json: {e}",
    ),
    (
        "init.backup_gitignore_failed",
        "Failed to back up .gitignore: {e}",
    ),
    (
        "init.update_gitignore_failed",
        "Failed to update .gitignore: {e}",
    ),
    (
        "init.running_scaffold",
        "Running scaffold: {program} {args}",
    ),
    ("init.exec_failed", "Failed to run {program}: {e}"),
    ("init.unknown_exit", "unknown"),
    ("init.exit_code", "{program} exited with code {code}"),
    ("init.remove_failed", "Failed to remove {path}: {e}"),
    (
        "init.mkdir_failed",
        "Failed to create directory {path}: {e}",
    ),
    ("init.copy_failed", "Failed to copy {path}: {e}"),
    ("init.git_initialized", "Initialized Git repository"),
    (
        "init.git_init_failed",
        "Warning: failed to initialize Git repository: {e}",
    ),
    (
        "init.write_package_failed",
        "Failed to write package.json: {e}",
    ),
    ("init.read_failed", "Failed to read {path}: {e}"),
    ("init.gitignore_header", "# smtc2web theme\n"),
    ("init.description", "{name} - smtc2web theme"),
    ("init.invalid_name", "Invalid theme name: '{name}'"),
    (
        "init.cwd_failed",
        "Failed to get the current directory: {e}",
    ),
    (
        "init.temp_failed",
        "Failed to create a temp directory; generating in the current directory: {e}",
    ),
    (
        "init.doc.vue",
        "Entry point: `src/App.vue`; playback data is read in `src/lib/smtc2web.ts`.",
    ),
    (
        "init.doc.react",
        "Entry point: `src/App.tsx`; playback data is read in `src/lib/smtc2web.ts`.",
    ),
    (
        "init.doc.svelte",
        "Entry point: `src/App.svelte`; playback data is read in `src/lib/smtc2web.ts`.",
    ),
    (
        "init.doc.next",
        "Page: `app/page.tsx` (client component); playback data is read in `src/lib/smtc2web.ts` (imported as `@/src/lib/smtc2web`).",
    ),
    (
        "init.doc.astro",
        "Page: `src/pages/index.astro`; playback data is read in `src/lib/smtc2web.ts`.",
    ),
    (
        "init.doc.nuxt",
        "Page: `app/app.vue`; playback data is read in `app/lib/smtc2web.ts`.",
    ),
    (
        "readme.body",
        "\
# {name}\
\n\
\nA smtc2web theme project.\
\n\
\n## Development\
\n\
\n```bash\
\n# 1. Install dependencies\
\n{install}\
\n\
\n# 2. Start the preview: smtc2web-dev starts the framework dev server, serves /api/now and /api/now/stream, and proxies the rest\
\nsmtc2web-dev --dev\
\n\
\n# 3. Open http://127.0.0.1:3031 to see the currently playing media\
\n```\
\n\
\nPass `--no-open` to prevent the browser from opening automatically.\
\n\
\n## Build\
\n\
\n```bash\
\n{run} build\
\n```\
\n\
\n## Structure\
\n\
\n- `public/theme.toml`: theme manifest, copied to the build output root; smtc2web uses it to recognize the theme (a `[smtc2web.theme]` section is required).\
\n- {doc}\
\n- {api}\
\n\
\n## Publish\
\n\
\nBuild first, then bundle the build output into a ZIP. `bundle` auto-detects the\
\noutput directory (Vite: `dist/`, Next: `out/`, Nuxt: `.output/public/`) and wraps\
\nevery entry in a single root folder — the layout the smtc2web theme import requires.\
\nThe zip is named after the theme (no version), so re-importing a new release\
\nreplaces the same theme folder in smtc2web:\
\n\
\n```bash\
\nsmtc2web-dev bundle                         # writes {slug}.zip\
\nsmtc2web-dev bundle --dist dist -o build/   # explicit output dir, writes into build/\
\n```\
\n\
\nDevelopment files such as `node_modules/`, source maps and lockfiles are excluded by default;\
\nplace a `.smtc2web-bundle.toml` in the theme root to customize the rules.\
\n\
\nUpload the ZIP on the smtc2web theme page, or push to a Git repository and install it\
\nwith the theme page's \"Install from Git\" action.\
\n",
    ),
    (
        "agents.body",
        "\
# {name}\
\n\
\nA smtc2web theme project: a static page that smtc2web renders over the media\
\nit is currently playing. Read this file before changing any code.\
\n\
\n## Layout\
\n\
\n- {doc}\
\n- `public/theme.toml`: theme manifest. Keep the `[smtc2web.theme]` section;\
\n  smtc2web refuses themes without it.\
\n\
\n## Commands\
\n\
\n```bash\
\n# Install dependencies\
\n{install}\
\n\
\n# Dev preview: smtc2web-dev starts the framework dev server, serves /api/now and /api/now/stream, and proxies the rest\
\nsmtc2web-dev --dev\
\n\
\n# Production build\
\n{run} build\
\n\
\n# Zip the build output for publishing (auto-detects dist/ etc.)\
\nsmtc2web-dev bundle\
\n```\
\n\
\n## Rules\
\n\
\n{rules}- In production the page is served by smtc2web, so `fetch` must use relative\
\n  paths — never hardcode hostnames or ports.\
\n- The page overlays the player: keep the background transparent unless the\
\n  theme explicitly needs an opaque surface.\
\n- Run a production build to verify changes before finishing.\
\n",
    ),
    (
        "readme.api.json",
        "The theme polls `GET /api/now` for playback info (type: `json`); in production the page is served by smtc2web, so always use relative paths.",
    ),
    (
        "readme.api.sse",
        "The theme subscribes to playback info through the SSE endpoint `GET /api/now/stream` (type: `sse`), falling back to `GET /api/now` on old smtc2web versions; in production the page is served by smtc2web, so always use relative paths.",
    ),
    (
        "agents.rules.json",
        "- Playback data comes from `GET /api/now` only (type: `json`). Reuse the helpers in the\n  theme's `smtc2web.ts` client (`watchNow` / `fetchNow` / `applyFontFamily`)\n  instead of re-implementing polling.\n",
    ),
    (
        "agents.rules.sse",
        "- Playback data comes from the SSE endpoint `GET /api/now/stream` (type: `sse`), with `GET /api/now` only as fallback. Reuse the helpers in the\n  theme's `smtc2web.ts` client (`watchNow` / `fetchNow` / `applyFontFamily`)\n  instead of re-implementing SSE or polling.\n",
    ),
    /* ---------- bundle ---------- */
    (
        "bundle.invalid_dir",
        "Invalid theme directory '{path}': {e}",
    ),
    (
        "bundle.no_manifest",
        "theme.toml not found: {path}\n      Hint: bundle packages a build output directory (e.g. dist/); pass --dist <DIR> or run it inside the output directory",
    ),
    (
        "bundle.using_output_dir",
        "Using the build output directory: {path}",
    ),
    (
        "bundle.build_first",
        "theme.toml is only in public/ under {path}; bundling source files would produce a zip smtc2web cannot render\n      Hint: build the project first (npm run build / pnpm build / bun run build), then bundle again or pass --dist <DIR>",
    ),
    (
        "bundle.dist_missing_manifest",
        "The build output directory {path} has no theme.toml\n      Hint: build first, or check --dist / the `dist` config",
    ),
    (
        "bundle.manifest_no_section",
        "theme.toml is missing the [smtc2web.theme] section; smtc2web would refuse to import this theme",
    ),
    (
        "bundle.zip_name_warning",
        "Warning: '{name}' is not a valid smtc2web theme folder name (letters/digits/-_./space only, not \"default\"); rename the zip before uploading",
    ),
    (
        "bundle.no_files",
        "No files to bundle in the theme directory (were they all filtered out?)",
    ),
    (
        "bundle.manifest_excluded",
        "theme.toml was excluded; it must be included in the zip",
    ),
    (
        "bundle.output_exists",
        "Output file already exists: {path}\n      Hint: pass --force to overwrite, or use -o to choose another location",
    ),
    (
        "bundle.create_dir_failed",
        "Failed to create directory {path}: {e}",
    ),
    ("bundle.create_failed", "Failed to create {path}: {e}"),
    ("bundle.write_failed", "Failed to write {path}: {e}"),
    ("bundle.read_failed", "Failed to read {path}: {e}"),
    ("bundle.bundling", "Bundling {path}"),
    ("bundle.zip_finish_failed", "Failed to finish the zip: {e}"),
    ("bundle.overwrite_failed", "Failed to overwrite {path}: {e}"),
    ("bundle.write_output_failed", "Failed to write {path}: {e}"),
    ("bundle.invalid_toml", "theme.toml is not valid TOML: {e}"),
    (
        "bundle.missing_name",
        "theme.toml is missing [smtc2web.theme] name",
    ),
    ("bundle.ignore_config", "Ignoring invalid {path}: {e}"),
    (
        "bundle.read_dir_failed",
        "Failed to read directory {path}: {e}",
    ),
    (
        "bundle.sources_note",
        "Note: no build output such as index.html was found, but the directory still contains {dirs};",
    ),
    (
        "bundle.sources_hint",
        "      Usually build first, then bundle the output with `smtc2web-dev bundle dist`",
    ),
    (
        "bundle.cwd_failed",
        "Failed to get the current directory: {e}",
    ),
    /* ---------- framework / server ---------- */
    (
        "framework.unknown",
        "Warning: unknown framework '{fw}', using static mode",
    ),
    ("framework.starting", "Starting: {program} {args}"),
    (
        "framework.spawn_failed",
        "Error: failed to start {program}: {e}",
    ),
    (
        "framework.spawn_failed_log",
        "Failed to start {program}: {e}",
    ),
    (
        "framework.exited",
        "Warning: framework dev server exited (exit: {code})",
    ),
    (
        "framework.exited_log",
        "Framework dev server exited (exit: {code})",
    ),
    ("framework.ready", "Framework dev server ready: {url}"),
    (
        "framework.timeout",
        "Warning: framework dev server startup timed out",
    ),
    (
        "framework.timeout_log",
        "Framework dev server startup timed out",
    ),
    (
        "server.upstream_unavailable",
        "Upstream dev server unavailable (localhost:{port}): {e}",
    ),
    (
        "server.watcher_init_failed",
        "Warning: failed to initialize the file watcher: {e}",
    ),
    (
        "server.watcher_start_failed",
        "Warning: failed to start the file watcher: {e}",
    ),
    /* ---------- MCP ---------- */
    (
        "mcp.started",
        "{name} MCP server started (stdio), waiting for a client...",
    ),
    ("mcp.stopped", "{name} MCP server stopped"),
    (
        "mcp.tool.list_templates",
        "List the frontend framework templates supported by init.",
    ),
    (
        "mcp.tool.init_theme",
        "Initialize a smtc2web theme project with the given framework.",
    ),
    (
        "mcp.tool.bundle_theme",
        "Bundle a built theme directory into an uploadable zip file.",
    ),
    (
        "mcp.tool.get_theme_info",
        "Read the name, version and author from theme.toml in a theme directory.",
    ),
    (
        "mcp.tool.get_now_playing",
        "Get the currently playing media information (same as the preview server's /api/now, without cover art data).",
    ),
    ("mcp.arg.template", "Framework template, default: vue"),
    (
        "mcp.arg.dir",
        "Project directory, default: current directory",
    ),
    (
        "mcp.arg.name",
        "Theme name written to theme.toml, default: directory name",
    ),
    ("mcp.arg.author", "Theme author"),
    (
        "mcp.arg.type",
        "Theme data type: sse (EventSource /api/now/stream) or json (/api/now polling), default: sse",
    ),
    (
        "mcp.arg.no_scaffold",
        "Skip framework scaffolding and only generate theme files",
    ),
    (
        "mcp.arg.in_place",
        "Run scaffolding directly in the target directory",
    ),
    (
        "mcp.arg.overwrite",
        "Overwrite existing example files (with backup)",
    ),
    (
        "mcp.arg.bundle_dir",
        "Theme directory, default: current directory; when it has no theme.toml, build outputs such as dist/ are auto-detected",
    ),
    (
        "mcp.arg.bundle_dist",
        "Build output directory to bundle (overrides auto-detection)",
    ),
    (
        "mcp.arg.output",
        "Output path; a path ending in .zip is treated as a file, otherwise as a directory",
    ),
    ("mcp.arg.force", "Overwrite an existing zip"),
    (
        "mcp.arg.exclude",
        "Additional glob patterns to exclude (repeatable)",
    ),
    (
        "mcp.arg.no_default_excludes",
        "Disable default exclusions; keep dotfiles and dev artifacts",
    ),
    (
        "mcp.arg.theme_dir",
        "Theme directory, default: current directory",
    ),
    ("mcp.available_templates", "Available templates:"),
    (
        "mcp.unknown_template",
        "Unknown framework template '{template}'",
    ),
    (
        "mcp.init_done",
        "Theme initialization complete\nDirectory: {dir}\nFramework: {framework}\nType: {type}\nScaffold: {scaffold}\nFiles written: {n}",
    ),
    ("mcp.overwritten", "\nFiles overwritten: {n}"),
    ("mcp.backup", "\nBackup directory: {path}"),
    (
        "mcp.bundle_done",
        "Theme bundle complete\nTheme: {name} v{version}\nOutput: {path}\nLayout: {root}/\nFiles: {n}\nSize: {size} bytes",
    ),
    (
        "mcp.no_manifest",
        "theme.toml not found or could not be parsed: {path} (root or public/)",
    ),
];

/// Chinese strings. Keys must mirror [`EN`] exactly.
pub static ZH: &[(&str, &str)] = &[
    /* ---------- clap help ---------- */
    (
        "cli.about",
        "smtc2web 主题命令行工具：预览服务器、项目初始化与打包",
    ),
    ("cli.cmd.init", "用主流前端框架初始化一个 smtc2web 主题项目"),
    (
        "cli.cmd.bundle",
        "把构建好的主题目录打包成可上传的 zip 主题文件",
    ),
    (
        "cli.cmd.mcp",
        "启动 MCP（Model Context Protocol）服务端（stdio），供 AI 客户端调用",
    ),
    (
        "cli.lang",
        "界面语言（zh | en；也可通过 SMTC2WEB_LANG 或系统区域设置指定）",
    ),
    (
        "cli.lang_after_help",
        "语言: --lang zh|en，或 SMTC2WEB_LANG；默认根据系统区域设置自动选择（无法识别时用英文）。",
    ),
    ("cli.serve.port", "监听端口"),
    ("cli.serve.host", "监听地址"),
    ("cli.serve.no_open", "不自动打开浏览器"),
    (
        "cli.serve.vite",
        "强制使用 Vite 模式（等价于 --framework vite）",
    ),
    ("cli.serve.vite_port", "底层框架 dev server 的内部端口"),
    (
        "cli.serve.framework",
        "底层框架：auto / none / vite / next / nuxt / astro / svelte / webpack / vue-cli / angular / script",
    ),
    (
        "cli.serve.process_filter",
        "媒体进程过滤规则（默认读取 smtc2web 的 config.toml，再退回 \"*\"）",
    ),
    ("cli.serve.path", "主题目录（需包含 theme.toml）"),
    ("cli.init.template", "框架模板（默认 vue）"),
    ("cli.init.path", "项目目录（默认为当前目录）"),
    (
        "cli.init.name",
        "主题名写入 theme.toml 的 name 字段（默认取项目目录名）",
    ),
    ("cli.init.author", "主题作者，默认取当前系统用户名"),
    (
        "cli.init.type",
        "主题数据类型：sse（EventSource /api/now/stream）或 json（/api/now 轮询）（默认 sse）",
    ),
    (
        "cli.init.no_scaffold",
        "不执行框架脚手架，只生成 smtc2web 主题文件",
    ),
    (
        "cli.init.in_place",
        "在目标目录内直接执行脚手架（目录里的已有文件不会被删除）",
    ),
    (
        "cli.init.overwrite",
        "覆盖已存在的示例文件（覆盖前会备份到 .smtc2web-init-backup/）",
    ),
    ("cli.init.dev", "初始化完成后立即启动预览服务器"),
    (
        "cli.init.extra_args",
        "直接传给脚手架命令的额外参数，用 `--` 分隔",
    ),
    (
        "cli.init.after_help",
        "\
框架模板（用 --template 选择，默认 vue）:\
\n  vue      Vue 3 + Vite\
\n  react    React + Vite\
\n  svelte   Svelte + Vite\
\n  next     Next.js（App Router）\
\n  astro    Astro\
\n  nuxt     Nuxt\
\n\
\n示例:\
\n  smtc2web-dev init                                  在当前目录生成 Vue 主题\
\n  smtc2web-dev init my-theme --template react         在新目录 my-theme 中生成 React 主题\
\n  smtc2web-dev init --template next --name 我的主题    指定写入 theme.toml 的主题名\
\n  smtc2web-dev init --type sse                       生成使用 /api/now/stream 的 SSE 主题\
\n  smtc2web-dev init . --template vue --in-place       在已有 Vite 项目中补全主题文件\
\n  smtc2web-dev init --dev                            初始化并立即启动预览服务器",
    ),
    (
        "cli.bundle.path",
        "主题目录（默认为当前目录）；目录根部没有 theme.toml 时自动探测构建产物目录（dist/ 等）",
    ),
    (
        "cli.bundle.output",
        "输出的 zip 文件（省略时为主题名.zip；以 .zip 结尾时视作文件，否则视作目录）",
    ),
    ("cli.bundle.force", "覆盖已存在的输出文件"),
    (
        "cli.bundle.exclude",
        "额外排除的 glob 模式（相对主题目录，可重复，例如 --exclude \"*.map\"）",
    ),
    (
        "cli.bundle.no_default_excludes",
        "不排除任何文件，保留点文件和常见开发产物",
    ),
    (
        "cli.bundle.dist",
        "指定要打包的构建产物目录（相对主题目录），覆盖自动探测",
    ),
    (
        "cli.bundle.after_help",
        "\
始终排除: .smtc2web-init-backup/、.smtc2web-bundle.toml\
\n默认排除（--no-default-excludes 可关闭）:\
\n  .git/  .github/  node_modules/  .DS_Store  Thumbs.db\
\n  *.map  package.json  package-lock.json  yarn.lock  pnpm-lock.yaml  bun.lock  bun.lockb\
\n\
\n构建产物解析（theme.toml 放在 public/ 的项目，例如 Vite）:\
\n  显式 --dist / 配置 dist > 自动探测 dist、build、out、.output/public\
\n\
\nzip 结构: 所有条目都放在一个与 zip 同名的根文件夹下，\
\n这是 smtc2web 导入主题要求的结构（<根文件夹>/theme.toml …）。\
\n默认包名为 <主题名>.zip、不带版本号：smtc2web 用包名作安装目录名，\
\n重新导入同名包即原地升级。\
\n\
\n在主题目录放一个 .smtc2web-bundle.toml 可以自定义:\
\n  exclude = [\"*.ts\", \"src\"]   # 额外排除（glob）\
\n  no_default_excludes = true    # 可选：关闭默认排除\
\n  dist = \"dist\"                 # 可选：构建产物目录\
\n\
\n示例:\
\n  smtc2web-dev bundle                    打包当前项目（自动探测 dist/）\
\n  smtc2web-dev bundle dist               直接打包 dist 目录\
\n  smtc2web-dev bundle --dist static      指定自定义的产物目录\
\n  smtc2web-dev bundle dist -o build/     输出到 build/<主题名>.zip\
\n  smtc2web-dev bundle dist --force       覆盖已存在的 zip",
    ),
    (
        "cli.mcp.process_filter",
        "媒体进程过滤规则（默认读取 smtc2web 的 config.toml，再退回 \"*\"）",
    ),
    /* ---------- main ---------- */
    (
        "msg.media_worker_failed",
        "错误: 媒体事件工作线程失败: {e}",
    ),
    (
        "msg.media_worker_failed_log",
        "媒体事件工作线程失败: {e}",
    ),
    ("msg.tokio_runtime", "无法创建 tokio 运行时"),
    ("msg.unknown_template", "错误: 未知的框架模板 '{template}'"),
    (
        "msg.unknown_theme_type",
        "错误: 未知的主题类型 '{type}'（应为 sse 或 json）",
    ),
    ("msg.error_suffix", "错误: {e}"),
    ("init.banner", "smtc2web-dev init - 初始化 {template}（{type}）主题"),
    ("init.dir", "  目录: {path}"),
    ("init.done", "{bar} 主题初始化完成"),
    ("init.field_dir", "  目录:   {path}"),
    ("init.field_framework", "  框架:   {id}"),
    ("init.field_type", "  类型:   {type}"),
    ("init.field_git", "  Git:    {status}"),
    ("init.git_created", "已创建仓库"),
    ("init.git_existing", "保留已有仓库"),
    ("init.field_scaffold", "  脚手架: {status}"),
    ("init.scaffold_generated", "已生成"),
    (
        "init.scaffold_skipped",
        "未执行（仅补全 smtc2web 主题文件）",
    ),
    ("init.field_files", "  文件:   {n} 个"),
    ("init.field_overwritten", "  覆盖:   {n} 个文件"),
    ("init.field_backup", "  备份:   原文件已备份到 {path}"),
    ("init.next_steps", "下一步:"),
    (
        "init.next_manual",
        "  1. 手动执行脚手架命令（见上方日志），或重新运行本命令",
    ),
    ("init.next_install_2", "  2. 安装依赖并启动预览:"),
    ("init.next_install_1", "  1. 安装依赖并启动预览:"),
    ("init.dev_starting", "--dev 已指定，正在启动预览服务器..."),
    ("bundle.banner", "smtc2web-dev bundle - 打包主题"),
    ("bundle.done", "{bar} 主题打包完成"),
    ("bundle.field_theme", "  主题:   {name} v{version}"),
    ("bundle.field_output", "  文件:   {path}"),
    ("bundle.field_source", "  来源:   {path}（自动探测到的构建产物）"),
    ("bundle.field_root", "  结构:   {root}/…"),
    ("bundle.field_files", "  内容:   {n} 个文件"),
    ("bundle.field_size", "  压缩后: {size}"),
    (
        "bundle.publish",
        "把 zip 上传到 smtc2web 的主题页即可发布。",
    ),
    ("serve.banner", "smtc2web-dev - 主题开发服务器"),
    ("serve.invalid_dir", "错误: 无效的主题目录 '{path}': {e}"),
    ("serve.no_manifest", "错误: 未在 {path} 找到 theme.toml（根目录或 public/）"),
    (
        "serve.invalid_host",
        "警告: 无效的监听地址 '{host}', 使用 127.0.0.1",
    ),
    ("serve.detected", "检测到 {name} 项目, 启动 dev server..."),
    (
        "serve.fallback_static",
        "警告: 框架 dev server 启动失败, 回退到静态模式",
    ),
    ("serve.bind_failed", "错误: 无法监听 {address}:{port}: {e}"),
    (
        "serve.framework_line",
        "  Framework:  http://localhost:{port} (反向代理, 含 WebSocket HMR)",
    ),
    ("serve.watching", "  文件监控已启用"),
    ("serve.open_failed", "警告: 打开浏览器失败: {e}"),
    ("serve.shutdown_signal", "收到退出信号, 正在关闭..."),
    ("serve.shutdown_child", "框架进程已退出, 正在关闭..."),
    ("serve.shutdown_done", "开发服务器已关闭"),
    /* ---------- init ---------- */
    ("init.create_dir_failed", "无法创建目录 {path}: {e}"),
    (
        "init.existing_theme",
        "提示: 目录中已有 public/theme.toml，跳过脚手架，只补全主题文件",
    ),
    (
        "init.scaffold_no_files",
        "警告: 脚手架没有生成任何文件（目录可能非空），继续生成 smtc2web 主题文件",
    ),
    (
        "init.scaffold_hint",
        "      提示: 在已有项目中使用 --in-place，或换一个空目录",
    ),
    ("init.scaffold_failed", "警告: 脚手架执行失败: {e}"),
    (
        "init.scaffold_continue",
        "      继续生成 smtc2web 主题文件；可稍后手动运行脚手架命令再重新 init",
    ),
    ("init.merge_failed", "合并脚手架产物失败: {e}"),
    ("init.skip_existing", "跳过已存在的文件: {path}"),
    ("init.backup_failed", "备份 {path} 失败: {e}"),
    ("init.write_failed", "写入 {path} 失败: {e}"),
    ("init.writing", "写入 {path}"),
    ("init.patch_package_failed", "调整 package.json 失败: {e}"),
    ("init.backup_gitignore_failed", "备份 .gitignore 失败: {e}"),
    ("init.update_gitignore_failed", "更新 .gitignore 失败: {e}"),
    ("init.running_scaffold", "运行脚手架: {program} {args}"),
    ("init.exec_failed", "无法执行 {program}: {e}"),
    ("init.unknown_exit", "未知"),
    ("init.exit_code", "{program} 退出码 {code}"),
    ("init.remove_failed", "删除 {path} 失败: {e}"),
    ("init.mkdir_failed", "创建目录 {path} 失败: {e}"),
    ("init.copy_failed", "复制 {path} 失败: {e}"),
    ("init.git_initialized", "已初始化 Git 仓库"),
    ("init.git_init_failed", "警告: 初始化 Git 仓库失败: {e}"),
    ("init.write_package_failed", "写入 package.json 失败: {e}"),
    ("init.read_failed", "读取 {path} 失败: {e}"),
    ("init.gitignore_header", "# smtc2web 主题\n"),
    ("init.description", "{name} - smtc2web 主题"),
    ("init.invalid_name", "非法的主题名称: '{name}'"),
    ("init.cwd_failed", "无法获取当前目录: {e}"),
    (
        "init.temp_failed",
        "无法创建临时目录，直接在当前目录生成: {e}",
    ),
    (
        "init.doc.vue",
        "入口是 `src/App.vue`，读取播放数据的代码在 `src/lib/smtc2web.ts`。",
    ),
    (
        "init.doc.react",
        "入口是 `src/App.tsx`，读取播放数据的代码在 `src/lib/smtc2web.ts`。",
    ),
    (
        "init.doc.svelte",
        "入口是 `src/App.svelte`，读取播放数据的代码在 `src/lib/smtc2web.ts`。",
    ),
    (
        "init.doc.next",
        "页面是 `app/page.tsx`（客户端组件），读取播放数据的代码在 `src/lib/smtc2web.ts`（通过 `@/src/lib/smtc2web` 导入）。",
    ),
    (
        "init.doc.astro",
        "页面是 `src/pages/index.astro`，读取播放数据的代码在 `src/lib/smtc2web.ts`。",
    ),
    (
        "init.doc.nuxt",
        "页面是 `app/app.vue`，读取播放数据的代码在 `app/lib/smtc2web.ts`。",
    ),
    (
        "readme.body",
        "\
# {name}\
\n\
\n一个 smtc2web 主题项目。\
\n\
\n## 开发\
\n\
\n```bash\
\n# 1. 安装依赖\
\n{install}\
\n\
\n# 2. 启动预览：smtc2web-dev 会同时启动框架 dev server，提供 /api/now 与 /api/now/stream，并反向代理其余请求\
\nsmtc2web-dev --dev\
\n\
\n# 3. 打开 http://127.0.0.1:3031 ，页面会显示当前正在播放的媒体\
\n```\
\n\
\n`--no-open` 可以禁止自动打开浏览器。\
\n\
\n## 构建\
\n\
\n```bash\
\n{run} build\
\n```\
\n\
\n## 结构\
\n\
\n- `public/theme.toml`：主题清单，构建时复制到产物根目录，smtc2web 通过它识别主题（必须有 `[smtc2web.theme]` 配置节）。\
\n- {doc}\
\n- {api}\
\n\
\n## 发布\
\n\
\n先构建，再把构建产物打包成 ZIP。`bundle` 会自动探测产物目录（Vite 是 `dist/`，\
\nNext 是 `out/`，Nuxt 是 `.output/public/`），并把所有文件放进一个与包同名的\
\n根文件夹——这正是 smtc2web 导入主题所要求的结构。包名只取主题名、不带版本号，\
\n升级时重新导入同名 zip 即可原地替换 smtc2web 里的主题：\
\n\
\n```bash\
\nsmtc2web-dev bundle                         # 输出 {slug}.zip\
\nsmtc2web-dev bundle --dist dist -o build/   # 指定产物目录，输出到 build/\
\n```\
\n\
\n打包时会自动排除 `node_modules/`、source map、锁文件等开发期文件；\
\n需要自定义时可在主题根目录放一个 `.smtc2web-bundle.toml`。\
\n\
\n上传 ZIP 到 smtc2web 的主题页，或者推送到 Git 仓库后用主题页的\
\n「从 Git 安装」功能安装。\
\n",
    ),
    (
        "agents.body",
        "\
# {name}\
\n\
\n一个 smtc2web 主题项目：静态页面，由 smtc2web 叠加渲染在当前播放的媒体之上。\
\n修改代码前请先读完本文件。\
\n\
\n## 结构\
\n\
\n- {doc}\
\n- `public/theme.toml`：主题清单。必须保留 `[smtc2web.theme]` 配置节，\
\n  缺了它 smtc2web 不会加载这个主题。\
\n\
\n## 常用命令\
\n\
\n```bash\
\n# 安装依赖\
\n{install}\
\n\
\n# 开发预览：smtc2web-dev 会同时启动框架 dev server，提供 /api/now 与 /api/now/stream，并反向代理其余请求\
\nsmtc2web-dev --dev\
\n\
\n# 生产构建\
\n{run} build\
\n\
\n# 把构建产物打包成可上传的 zip（自动探测 dist/ 等产物目录）\
\nsmtc2web-dev bundle\
\n```\
\n\
\n## 约定\
\n\
\n{rules}- 正式使用时页面由 smtc2web 提供，`fetch` 一律使用相对路径，\
\n  不要写死域名或端口。\
\n- 页面是叠在播放器上的：背景保持透明，除非主题确实需要不透明底板。\
\n- 改完代码后先跑一次生产构建验证，再提交。\
\n",
    ),
    (
        "readme.api.json",
        "主题通过轮询 `GET /api/now` 获取正在播放的信息（类型：`json`）；\
\n  正式使用时页面由 smtc2web 提供，所以请求一律使用相对路径。",
    ),
    (
        "readme.api.sse",
        "主题通过 SSE 端点 `GET /api/now/stream` 订阅正在播放的信息（类型：`sse`），\
\n  旧版 smtc2web 会自动回退到 `GET /api/now` 轮询；\
\n  正式使用时页面由 smtc2web 提供，所以请求一律使用相对路径。",
    ),
    (
        "agents.rules.json",
        "- 播放数据只来自 `GET /api/now`（类型：`json`）。请复用 `smtc2web.ts` 客户端里的\
\n  `watchNow` / `fetchNow` / `applyFontFamily`，不要另写轮询。\
\n",
    ),
    (
        "agents.rules.sse",
        "- 播放数据来自 SSE 端点 `GET /api/now/stream`（类型：`sse`），仅以 `GET /api/now` 作为旧版回退。\
\n  请复用 `smtc2web.ts` 客户端里的 `watchNow` / `fetchNow` / `applyFontFamily`，\
\n  不要另写 SSE 或轮询。\
\n",
    ),
    /* ---------- bundle ---------- */
    ("bundle.invalid_dir", "无效的主题目录 '{path}': {e}"),
    (
        "bundle.no_manifest",
        "未找到 theme.toml: {path}\n      提示: bundle 打包的是构建产物目录（例如 dist/），可用 --dist 指定，或直接在产物目录里执行",
    ),
    (
        "bundle.using_output_dir",
        "使用构建产物目录: {path}",
    ),
    (
        "bundle.build_first",
        "未在 {path} 的根部找到 theme.toml（清单目前只在 public/ 里，那里不是构建产物）\n      提示: 先执行构建（npm run build / pnpm build / bun run build），再打包，或用 --dist 指定产物目录",
    ),
    (
        "bundle.dist_missing_manifest",
        "构建产物目录 {path} 里没有 theme.toml\n      提示: 先构建，或检查 --dist / 配置里的 dist 指向的目录",
    ),
    (
        "bundle.manifest_no_section",
        "theme.toml 缺少 [smtc2web.theme] 配置节，smtc2web 会拒绝导入这个主题",
    ),
    (
        "bundle.zip_name_warning",
        "警告: '{name}' 不是合法的 smtc2web 主题文件夹名（仅允许字母/数字/-_./空格，且不能是 default）；上传前请先重命名 zip 文件",
    ),
    (
        "bundle.no_files",
        "主题目录里没有可打包的文件（是否被排除规则全部过滤了？）",
    ),
    (
        "bundle.manifest_excluded",
        "theme.toml 被排除规则过滤了，zip 里必须包含它",
    ),
    (
        "bundle.output_exists",
        "输出文件已存在: {path}\n      提示: 加 --force 覆盖，或用 -o 指定其他位置",
    ),
    ("bundle.create_dir_failed", "无法创建目录 {path}: {e}"),
    ("bundle.create_failed", "无法创建 {path}: {e}"),
    ("bundle.write_failed", "写入 {path} 失败: {e}"),
    ("bundle.read_failed", "读取 {path} 失败: {e}"),
    ("bundle.bundling", "打包 {path}"),
    ("bundle.zip_finish_failed", "完成 zip 失败: {e}"),
    ("bundle.overwrite_failed", "无法覆盖 {path}: {e}"),
    ("bundle.write_output_failed", "无法写入 {path}: {e}"),
    ("bundle.invalid_toml", "theme.toml 不是合法 TOML: {e}"),
    (
        "bundle.missing_name",
        "theme.toml 缺少 [smtc2web.theme] name",
    ),
    ("bundle.ignore_config", "忽略无效的 {path}: {e}"),
    ("bundle.read_dir_failed", "无法读取目录 {path}: {e}"),
    (
        "bundle.sources_note",
        "提示: 没有发现 index.html 等构建产物，但目录里还有 {dirs}；",
    ),
    (
        "bundle.sources_hint",
        "      通常应该先构建，再用 `smtc2web-dev bundle dist` 打包构建结果",
    ),
    ("bundle.cwd_failed", "无法获取当前目录: {e}"),
    /* ---------- framework / server ---------- */
    ("framework.unknown", "警告: 未知框架 '{fw}', 使用静态模式"),
    ("framework.starting", "启动: {program} {args}"),
    ("framework.spawn_failed", "错误: 启动 {program} 失败: {e}"),
    ("framework.spawn_failed_log", "启动 {program} 失败: {e}"),
    (
        "framework.exited",
        "警告: 框架 dev server 已退出 (exit: {code})",
    ),
    (
        "framework.exited_log",
        "框架 dev server 已退出 (exit: {code})",
    ),
    ("framework.ready", "框架 dev server 就绪: {url}"),
    ("framework.timeout", "警告: 框架 dev server 启动超时"),
    ("framework.timeout_log", "框架 dev server 启动超时"),
    (
        "server.upstream_unavailable",
        "上游 dev server 不可用 (localhost:{port}): {e}",
    ),
    (
        "server.watcher_init_failed",
        "警告: 文件监控初始化失败: {e}",
    ),
    ("server.watcher_start_failed", "警告: 文件监控启动失败: {e}"),
    /* ---------- MCP ---------- */
    (
        "mcp.started",
        "{name} MCP 服务已启动（stdio），等待客户端连接...",
    ),
    ("mcp.stopped", "{name} MCP 服务已退出"),
    ("mcp.tool.list_templates", "列出 init 支持的前端框架模板。"),
    (
        "mcp.tool.init_theme",
        "用指定框架初始化一个 smtc2web 主题项目。",
    ),
    (
        "mcp.tool.bundle_theme",
        "把构建好的主题目录打包成可上传的 zip 主题文件。",
    ),
    (
        "mcp.tool.get_theme_info",
        "读取主题目录下 theme.toml 的名称、版本与作者。",
    ),
    (
        "mcp.tool.get_now_playing",
        "获取当前正在播放的媒体信息（与预览服务器 /api/now 一致，不含封面图数据）。",
    ),
    ("mcp.arg.template", "框架模板，默认 vue"),
    ("mcp.arg.dir", "项目目录，默认当前目录"),
    ("mcp.arg.name", "写入 theme.toml 的主题名，默认取项目目录名"),
    ("mcp.arg.author", "主题作者"),
    (
        "mcp.arg.type",
        "主题数据类型：sse（EventSource /api/now/stream）或 json（/api/now 轮询），默认 sse",
    ),
    ("mcp.arg.no_scaffold", "不执行框架脚手架，只生成主题文件"),
    ("mcp.arg.in_place", "直接在目标目录执行脚手架"),
    ("mcp.arg.overwrite", "覆盖已存在的示例文件（覆盖前会备份）"),
    (
        "mcp.arg.bundle_dir",
        "主题目录，默认当前目录；根部没有 theme.toml 时自动探测 dist/ 等构建产物目录",
    ),
    (
        "mcp.arg.bundle_dist",
        "指定要打包的构建产物目录（覆盖自动探测）",
    ),
    (
        "mcp.arg.output",
        "输出路径；以 .zip 结尾视为文件，否则视为目录",
    ),
    ("mcp.arg.force", "覆盖已存在的 zip"),
    ("mcp.arg.exclude", "额外排除的 glob 模式（可重复）"),
    (
        "mcp.arg.no_default_excludes",
        "关闭默认排除，保留点文件和开发产物",
    ),
    ("mcp.arg.theme_dir", "主题目录，默认当前目录"),
    ("mcp.available_templates", "可用模板："),
    ("mcp.unknown_template", "未知的框架模板 '{template}'"),
    (
        "mcp.init_done",
        "主题初始化完成\n目录: {dir}\n框架: {framework}\n类型: {type}\n脚手架: {scaffold}\n写入文件: {n} 个",
    ),
    ("mcp.overwritten", "\n覆盖文件: {n} 个"),
    ("mcp.backup", "\n备份目录: {path}"),
    (
        "mcp.bundle_done",
        "主题打包完成\n主题: {name} v{version}\n输出: {path}\n结构: {root}/\n文件数: {n}\n大小: {size} 字节",
    ),
    ("mcp.no_manifest", "未找到或无法解析 theme.toml: {path}（根目录或 public/）"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionaries_have_the_same_keys() {
        let en_keys: Vec<_> = EN.iter().map(|(k, _)| *k).collect();
        let zh_keys: Vec<_> = ZH.iter().map(|(k, _)| *k).collect();
        for key in &en_keys {
            assert!(lookup(Language::Zh, key).is_some(), "中文缺少键 {key}");
        }
        for key in &zh_keys {
            assert!(lookup(Language::En, key).is_some(), "英文缺少键 {key}");
        }
        assert_eq!(en_keys.len(), zh_keys.len(), "两种语言的键数量不一致");
    }

    #[test]
    fn every_message_has_english_text() {
        for (key, value) in EN {
            assert!(!value.is_empty(), "键 {key} 的英文为空");
        }
        assert_eq!(
            lookup(Language::En, "cli.about"),
            Some("CLI tool for smtc2web themes: preview server, project init and bundling")
        );
    }

    #[test]
    fn parses_locales() {
        assert_eq!(parse_language("zh"), Some(Language::Zh));
        assert_eq!(parse_language("zh_CN.UTF-8"), Some(Language::Zh));
        assert_eq!(parse_language("zh-Hans"), Some(Language::Zh));
        assert_eq!(parse_language("en_US.UTF-8"), Some(Language::En));
        assert_eq!(parse_language("en-GB"), Some(Language::En));
        assert_eq!(parse_language("C"), Some(Language::En));
        assert_eq!(parse_language("POSIX"), Some(Language::En));
        assert_eq!(parse_language("fr_FR.UTF-8"), None);
        assert_eq!(parse_language(""), None);
    }

    fn as_args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn detects_language_flag_in_argv() {
        let cases: Vec<(&[&str], Option<Language>)> = vec![
            (&["prog", "--lang", "zh", "init"], Some(Language::Zh)),
            (&["prog", "--lang=en", "bundle"], Some(Language::En)),
            (&["prog", "init", "--language", "zh-CN"], Some(Language::Zh)),
            (&["prog", "-L", "en_US.UTF-8"], Some(Language::En)),
            (&["prog", "-Lzh"], Some(Language::Zh)),
            (&["prog", "init", "--", "-L", "zh"], None),
        ];
        for (args, expected) in cases {
            assert_eq!(arg_language(&as_args(args)), expected, "{args:?}");
        }
        assert_eq!(arg_language(&as_args(&["prog", "init"])), None);
    }

    #[test]
    fn strips_language_flag_from_argv() {
        let args = as_args(&[
            "prog",
            "init",
            "--lang",
            "zh",
            "--template",
            "vue",
            "--",
            "-L",
            "en",
        ]);
        let stripped: Vec<_> = strip_lang_args(args)
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            stripped,
            ["prog", "init", "--template", "vue", "--", "-L", "en"]
        );
    }

    #[test]
    fn substitutes_named_placeholders() {
        assert_eq!(
            substitute("Error: unknown '{template}'", &[("template", "vue")]),
            "Error: unknown 'vue'"
        );
        let text = lookup(Language::En, "init.field_files").unwrap();
        assert_eq!(substitute(text, &[("n", "3")]), "  Files:   3");
    }
}
