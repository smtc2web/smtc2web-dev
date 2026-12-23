//! MCP（Model Context Protocol）服务端：通过 stdio 暴露 smtc2web-dev 的能力。
//!
//! 传输采用 newline-delimited JSON-RPC 2.0（MCP 的 stdio 传输）。
//! stdout 只写协议消息，所有日志都走 stderr，避免污染协议流。
//!
//! 暴露的工具：
//! - list_templates   列出 init 支持的框架模板
//! - init_theme       初始化主题项目
//! - bundle_theme     打包主题为 zip
//! - get_theme_info   读取 theme.toml 的名称/版本/作者
//! - get_now_playing  获取当前播放的媒体信息

use crate::{bundle, i18n::tr, init, tf};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

const PROTOCOL_VERSION: &str = "2025-06-18";
const SERVER_NAME: &str = "smtc2web-dev";

/// `mcp` 子命令参数。
#[derive(clap::Args)]
pub struct McpArgs {
    #[arg(long, help = tr("cli.mcp.process_filter"))]
    pub process_filter: Option<String>,
}

/// 启动 MCP 服务端，阻塞直到 stdin 关闭。
pub fn run(args: McpArgs) {
    // 后台媒体线程：get_now_playing 工具读取它的状态。
    let state: crate::Shared = Arc::default();
    let filter = args
        .process_filter
        .or_else(crate::config_process_filter)
        .unwrap_or_else(|| "*".to_string());
    std::thread::spawn({
        let state = state.clone();
        move || crate::media_worker(state, filter, None)
    });

    eprintln!("{}", tf!("mcp.started", "name" => SERVER_NAME));

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                let _ = write_message(
                    &mut out,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": Value::Null,
                        "error": { "code": -32700, "message": format!("Parse error: {e}") }
                    }),
                );
                continue;
            }
        };

        if let Some(response) = handle_message(&message, &state)
            && write_message(&mut out, &response).is_err()
        {
            break;
        }
    }

    eprintln!("{}", tf!("mcp.stopped", "name" => SERVER_NAME));
}

/// 处理单条 JSON-RPC 消息；通知返回 None（不回复）。
fn handle_message(message: &Value, state: &crate::Shared) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    let params = message.get("params").cloned().unwrap_or(Value::Null);

    let outcome = match method {
        "initialize" => Ok(initialize_result(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => call_tool(&params, state),
        // 通知类方法无需回复
        "notifications/initialized"
        | "notifications/cancelled"
        | "notifications/roots/list_changed" => return None,
        other => Err(rpc_error(-32601, format!("Method not found: {other}"))),
    };

    // 没有 id 的消息是通知，即使出错也不回复。
    let id = id?;

    Some(match outcome {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
    })
}

fn initialize_result(params: &Value) -> Value {
    let version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(PROTOCOL_VERSION);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": SERVER_NAME,
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

fn call_tool(params: &Value, state: &crate::Shared) -> Result<Value, Value> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));

    match name {
        "list_templates" => Ok(text_result(list_templates())),
        "init_theme" => Ok(init_tool(&args)),
        "bundle_theme" => Ok(bundle_tool(&args)),
        "get_theme_info" => Ok(theme_info_tool(&args)),
        "get_now_playing" => Ok(now_playing_tool(state)),
        other => Err(rpc_error(-32602, format!("Unknown tool: {other}"))),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_templates",
            "description": tr("mcp.tool.list_templates"),
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "init_theme",
            "description": tr("mcp.tool.init_theme"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "template": {
                        "type": "string",
                        "enum": ["vue", "react", "svelte", "next", "astro", "nuxt"],
                        "description": tr("mcp.arg.template")
                    },
                    "dir": { "type": "string", "description": tr("mcp.arg.dir") },
                    "name": { "type": "string", "description": tr("mcp.arg.name") },
                    "author": { "type": "string", "description": tr("mcp.arg.author") },
                    "type": {
                        "type": "string",
                        "enum": ["sse", "json"],
                        "description": tr("mcp.arg.type")
                    },
                    "no_scaffold": { "type": "boolean", "description": tr("mcp.arg.no_scaffold") },
                    "in_place": { "type": "boolean", "description": tr("mcp.arg.in_place") },
                    "overwrite": { "type": "boolean", "description": tr("mcp.arg.overwrite") }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "bundle_theme",
            "description": tr("mcp.tool.bundle_theme"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dir": { "type": "string", "description": tr("mcp.arg.bundle_dir") },
                    "output": { "type": "string", "description": tr("mcp.arg.output") },
                    "force": { "type": "boolean", "description": tr("mcp.arg.force") },
                    "exclude": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": tr("mcp.arg.exclude")
                    },
                    "no_default_excludes": { "type": "boolean", "description": tr("mcp.arg.no_default_excludes") },
                    "dist": { "type": "string", "description": tr("mcp.arg.bundle_dist") }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_theme_info",
            "description": tr("mcp.tool.get_theme_info"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dir": { "type": "string", "description": tr("mcp.arg.theme_dir") }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_now_playing",
            "description": tr("mcp.tool.get_now_playing"),
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }
    ])
}

fn list_templates() -> String {
    let mut lines = vec![tr("mcp.available_templates").to_string()];
    for template in init::TEMPLATES {
        lines.push(format!("- {}：{}", template.id, template.doc()));
    }
    lines.join("\n")
}

fn init_tool(args: &Value) -> Value {
    let template_id = args.get("template").and_then(Value::as_str).unwrap_or("vue");
    let Some(template) = init::Template::by_id(template_id) else {
        return error_result(tf!("mcp.unknown_template", "template" => template_id));
    };

    let theme_type = match args.get("type").and_then(Value::as_str) {
        Some(value) => match init::ThemeType::parse(value) {
            Some(theme_type) => theme_type,
            None => return error_result(tf!("msg.unknown_theme_type", "type" => value)),
        },
        None => init::ThemeType::default(),
    };

    let dir = PathBuf::from(args.get("dir").and_then(Value::as_str).unwrap_or("."));
    let name = args.get("name").and_then(Value::as_str);
    let author = args.get("author").and_then(Value::as_str);
    let no_scaffold = flag(args, "no_scaffold");
    let in_place = flag(args, "in_place");
    let overwrite: Vec<&'static str> = if flag(args, "overwrite") {
        template.files.iter().map(|f| f.path).collect()
    } else {
        Vec::new()
    };

    match init::run(
        &dir,
        &init::InitOptions {
            template,
            name,
            author,
            theme_type,
            overwrite: &overwrite,
            in_place,
            no_scaffold,
            extra_args: &[],
        },
    ) {
        Ok(outcome) => {
            let scaffold = if outcome.scaffolded {
                tr("init.scaffold_generated")
            } else {
                tr("init.scaffold_skipped")
            };
            let mut text = tf!(
                "mcp.init_done",
                "dir" => outcome.dir.display(),
                "framework" => outcome.template.id,
                "type" => outcome.theme_type.as_str(),
                "scaffold" => scaffold,
                "n" => outcome.written.len()
            );
            if !outcome.overwritten.is_empty() {
                text.push_str(&tf!("mcp.overwritten", "n" => outcome.overwritten.len()));
            }
            if let Some(backup) = &outcome.backup_dir {
                text.push_str(&tf!("mcp.backup", "path" => backup.display()));
            }
            text_result(text)
        }
        Err(e) => error_result(e),
    }
}

fn bundle_tool(args: &Value) -> Value {
    let dir = PathBuf::from(args.get("dir").and_then(Value::as_str).unwrap_or("."));
    let output = args
        .get("output")
        .and_then(Value::as_str)
        .map(PathBuf::from);
    let dist = args.get("dist").and_then(Value::as_str).map(PathBuf::from);
    let excludes: Vec<String> = args
        .get("exclude")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    match bundle::run(
        &dir,
        &bundle::BundleOptions {
            output: output.as_deref(),
            force: flag(args, "force"),
            excludes: &excludes,
            no_default_excludes: flag(args, "no_default_excludes"),
            dist: dist.as_deref(),
        },
    ) {
        Ok(outcome) => text_result(tf!(
            "mcp.bundle_done",
            "name" => outcome.name,
            "version" => outcome.version,
            "path" => outcome.output.display(),
            "root" => outcome.root,
            "n" => outcome.files,
            "size" => outcome.bytes
        )),
        Err(e) => error_result(e),
    }
}

fn theme_info_tool(args: &Value) -> Value {
    let dir = PathBuf::from(args.get("dir").and_then(Value::as_str).unwrap_or("."));
    match crate::parse_theme_info(&dir) {
        Some((name, version, author)) => {
            let value = json!({ "name": name, "version": version, "author": author });
            text_result(serde_json::to_string_pretty(&value).unwrap_or_default())
        }
        None => error_result(tf!(
            "mcp.no_manifest",
            "path" => dir.display()
        )),
    }
}

fn now_playing_tool(state: &crate::Shared) -> Value {
    let song = state.read().unwrap().clone();
    let value = json!({
        "title": song.title,
        "artist": song.artist,
        "album": song.album,
        "is_playing": song.is_playing,
        "position": song.position,
        "duration": song.duration,
        "pct": song.pct,
        "last_update": song.last_update,
        "has_album_art": song.album_art.is_some(),
        "font_family": song.font_family,
    });
    text_result(serde_json::to_string_pretty(&value).unwrap_or_default())
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn text_result(text: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": text.into() }],
        "isError": false
    })
}

fn error_result(text: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": text.into() }],
        "isError": true
    })
}

fn rpc_error(code: i64, message: impl Into<String>) -> Value {
    json!({ "code": code, "message": message.into() })
}

fn write_message(out: &mut impl Write, message: &Value) -> std::io::Result<()> {
    serde_json::to_writer(&mut *out, message)?;
    out.write_all(b"\n")?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(msg: Value) -> Option<Value> {
        let state: crate::Shared = Arc::default();
        handle_message(&msg, &state)
    }

    #[test]
    fn initialize_echoes_protocol_version() {
        let resp = call(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2024-11-05" }
        }))
        .unwrap();
        assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(resp["result"]["serverInfo"]["name"], SERVER_NAME);
    }

    #[test]
    fn notifications_get_no_response() {
        let resp = call(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }));
        assert!(resp.is_none());
    }

    #[test]
    fn tools_list_contains_expected_tools() {
        let resp = call(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
        let names: Vec<&str> = resp["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        for expected in [
            "list_templates",
            "init_theme",
            "bundle_theme",
            "get_theme_info",
            "get_now_playing",
        ] {
            assert!(names.contains(&expected), "缺少工具 {expected}");
        }
    }

    #[test]
    fn unknown_method_returns_error() {
        let resp = call(json!({ "jsonrpc": "2.0", "id": 3, "method": "nope" })).unwrap();
        assert_eq!(resp["error"]["code"], -32601);
    }

    #[test]
    fn unknown_tool_returns_rpc_error() {
        let resp = call(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "nope", "arguments": {} }
        }))
        .unwrap();
        assert_eq!(resp["error"]["code"], -32602);
    }
}
