use serde_json::{json, Map, Value};

const FORBIDDEN_KEYWORDS: &[&str] = &[
    "$schema",
    "$id",
    "additionalProperties",
    "$defs",
    "definitions",
    "propertyNames",
];

pub fn sanitize_gemini_schema(value: Value) -> Value {
    match value {
        Value::Object(map) => sanitize_object(map),
        Value::Array(items) => {
            Value::Array(items.into_iter().map(sanitize_gemini_schema).collect())
        }
        other => other,
    }
}

fn sanitize_object(mut map: Map<String, Value>) -> Value {
    for key in FORBIDDEN_KEYWORDS {
        map.remove(*key);
    }

    if let Some(const_val) = map.remove("const") {
        map.entry("enum")
            .or_insert_with(|| Value::Array(vec![const_val]));
    }

    let mut out = Map::new();
    for (k, v) in map {
        let sanitized = match k.as_str() {
            "type" => sanitize_type_value(v),
            "minimum" | "maximum" => clamp_int_bound(v),
            _ => sanitize_gemini_schema(v),
        };
        out.insert(k, sanitized);
    }
    Value::Object(out)
}

fn sanitize_type_value(value: Value) -> Value {
    match value {
        Value::String(s) => Value::String(s.to_lowercase()),
        Value::Array(items) => {
            let first = items
                .into_iter()
                .filter_map(|v| v.as_str().map(|s| s.to_lowercase()))
                .find(|s| s != "null")
                .unwrap_or_else(|| "string".to_string());
            Value::String(first)
        }
        other => sanitize_gemini_schema(other),
    }
}

fn clamp_int_bound(value: Value) -> Value {
    if let Value::Number(ref n) = value {
        if let Some(i) = n.as_i64() {
            let clamped = i.clamp(i32::MIN as i64, i32::MAX as i64);
            return json!(clamped);
        }
        if let Some(u) = n.as_u64() {
            let clamped = u.min(i32::MAX as u64);
            return json!(clamped);
        }
    }
    value
}

pub fn gemini_desk_tool_definition() -> Value {
    let input_schema = sanitize_gemini_schema(json!({
        "type": "object",
        "required": ["action"],
        "properties": {
            "action": {
                "type": "string",
                "description": "Operation to run inside the active workspace or attached MCP servers.",
                "enum": [
                    "read_file",
                    "write_file",
                    "edit_file",
                    "list_dir",
                    "search_text",
                    "run_command",
                    "manage_task",
                    "read_skill",
                    "workspace_info",
                    "mcp_list_servers",
                    "mcp_list_tools",
                    "mcp_call",
                    "batch"
                ]
            },
            "path": {
                "type": "string",
                "description": "Relative or absolute path within the active workspace."
            },
            "start_line": {
                "type": "integer",
                "minimum": 1,
                "description": "1-based inclusive start line for read_file."
            },
            "end_line": {
                "type": "integer",
                "minimum": 1,
                "description": "1-based inclusive end line for read_file."
            },
            "content": {
                "type": "string",
                "description": "Text content for write_file."
            },
            "overwrite": {
                "type": "boolean",
                "description": "Replace existing file in write_file."
            },
            "append": {
                "type": "boolean",
                "description": "Append to end of file in write_file."
            },
            "target": {
                "type": "string",
                "description": "Exact target block for edit_file."
            },
            "replacement": {
                "type": "string",
                "description": "Replacement text for edit_file."
            },
            "pattern": {
                "type": "string",
                "description": "Literal or regex search query for search_text."
            },
            "command": {
                "type": "string",
                "description": "Shell command for run_command (80x24 PTY, 45s smart hold)."
            },
            "cwd": {
                "type": "string",
                "description": "Optional working directory for run_command."
            },
            "is_daemon": {
                "type": "boolean",
                "description": "Run command immediately in background without waiting."
            },
            "task_action": {
                "type": "string",
                "enum": ["list", "status", "send_input", "kill"],
                "description": "Sub-operation for manage_task."
            },
            "task_id": {
                "type": "string",
                "description": "Background PTY task ID for manage_task."
            },
            "input": {
                "type": "string",
                "description": "Stdin text for manage_task(send_input)."
            },
            "skill_name": {
                "type": "string",
                "description": "Skill name to load via read_skill."
            },
            "server": {
                "type": "string",
                "description": "External MCP server name for mcp_list_tools / mcp_call."
            },
            "tool": {
                "type": "string",
                "description": "External MCP tool name for mcp_call."
            },
            "arguments_json": {
                "type": "string",
                "description": "JSON object string of arguments for mcp_call."
            },
            "batch_json": {
                "type": "string",
                "description": "JSON array string of sequential sub-action objects for batch."
            }
        }
    }));

    json!({
        "name": "gemini_desk",
        "description": "Unified local workspace, PTY command, skill, and external MCP proxy tool.",
        "inputSchema": input_schema
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_gemini_schema_strips_forbidden_keywords() {
        let raw = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "urn:test",
            "type": "OBJECT",
            "additionalProperties": false,
            "$defs": { "x": {} },
            "definitions": { "y": {} },
            "propertyNames": { "type": "string" },
            "properties": {
                "count": { "type": "INTEGER", "minimum": -9_999_999_999_i64, "maximum": 9_999_999_999_i64 },
                "mode": { "type": "STRING", "const": "fast" }
            }
        });
        let clean = sanitize_gemini_schema(raw);
        for forbidden in [
            "$schema",
            "$id",
            "additionalProperties",
            "$defs",
            "definitions",
            "propertyNames",
        ] {
            assert!(
                clean.get(forbidden).is_none(),
                "expected {forbidden} stripped"
            );
        }
        assert_eq!(clean["type"], "object");
        assert_eq!(clean["properties"]["count"]["type"], "integer");
        assert_eq!(clean["properties"]["count"]["minimum"], i32::MIN as i64);
        assert_eq!(clean["properties"]["count"]["maximum"], i32::MAX as i64);
        assert!(clean["properties"]["mode"].get("const").is_none());
        assert_eq!(clean["properties"]["mode"]["enum"], json!(["fast"]));
    }

    #[test]
    fn test_gemini_desk_tool_definition_is_clean() {
        let def = gemini_desk_tool_definition();
        assert_eq!(def["name"], "gemini_desk");
        let raw = serde_json::to_string(&def).expect("serialize");
        for forbidden in FORBIDDEN_KEYWORDS {
            assert!(!raw.contains(forbidden), "unexpected {forbidden} in schema");
        }
    }
}
