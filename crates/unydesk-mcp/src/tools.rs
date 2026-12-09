use serde_json::{json, Value};

pub fn tool_definitions() -> Vec<Value> {
    let mut definitions = vec![
        // Service
        tool("uny_ping", "Check UnyDesk MCP connectivity, version, and agent state", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("uny_capabilities", "List available UnyDesk capabilities, OS compatibility, and restrictions", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),

        // System
        tool("sys_info", "Get Windows version, CPU, memory, and disk telemetry", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("sys_processes", "List running Windows processes (pid, name, memory)", json!({
            "type": "object",
            "properties": { "filter": { "type": "string" }, "limit": { "type": "integer", "default": 50 } }
        })),

        // Filesystem
        tool("fs_read", "Read UTF-8 or BOM-marked UTF-16 text file or line range", json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "start_line": { "type": "integer" },
                "end_line": { "type": "integer" }
            },
            "required": ["path"]
        })),
        tool("fs_write", "Create or overwrite a file", json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "content": { "type": "string" },
                "append": { "type": "boolean", "default": false }
            },
            "required": ["path", "content"]
        })),
        tool("fs_list", "List files and directories at path", json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"]
        })),
        tool("fs_copy", "Copy a file from src to dst", json!({
            "type": "object",
            "properties": { "src": { "type": "string" }, "dst": { "type": "string" } },
            "required": ["src", "dst"]
        })),
        tool("fs_move", "Move or rename a file or directory", json!({
            "type": "object",
            "properties": { "src": { "type": "string" }, "dst": { "type": "string" } },
            "required": ["src", "dst"]
        })),
        tool("fs_search", "Search files matching a substring in name under root", json!({
            "type": "object",
            "properties": {
                "root": { "type": "string" },
                "pattern": { "type": "string" },
                "limit": { "type": "integer", "default": 50 }
            },
            "required": ["root", "pattern"]
        })),
        tool("fs_zip", "Create a zip archive from a file or directory", json!({
            "type": "object",
            "properties": { "source": { "type": "string" }, "archive_path": { "type": "string" } },
            "required": ["source", "archive_path"]
        })),
        tool("fs_unzip", "Extract a zip archive into destination directory", json!({
            "type": "object",
            "properties": { "archive_path": { "type": "string" }, "dest_dir": { "type": "string" } },
            "required": ["archive_path", "dest_dir"]
        })),
        tool("fs_mkdir", "Create a directory and missing parent directories", json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]})),
        tool("fs_delete", "Delete a file or empty directory; never recursively deletes directories", json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]})),
        tool("fs_metadata", "Get file or directory size, type, and timestamps", json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"]
        })),

        // CLI / Terminal
        tool("cli_discover", "Discover installed CLI tools (PowerShell, Git, Python, Node, Cargo, Docker, WSL)", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("cli_run", "Execute a command in PowerShell, pwsh, or cmd in background without stealing focus", json!({
            "type": "object",
            "properties": {
                "shell": { "type": "string", "enum": ["powershell", "pwsh", "cmd"], "default": "powershell" },
                "command": { "type": "string" },
                "working_dir": { "type": "string" },
                "timeout_secs": { "type": "integer" }
            },
            "required": ["command"]
        })),
        tool("cli_start", "Start a command and return a session ID immediately", json!({"type":"object","properties":{"shell":{"type":"string"},"command":{"type":"string"},"working_dir":{"type":"string"},"timeout_secs":{"type":"integer"}},"required":["command"]})),
        tool("cli_status", "Read command status and captured output by session ID", json!({"type":"object","properties":{"session_id":{"type":"string"}},"required":["session_id"]})),
        tool("cli_cancel", "Cancel a running CLI session by session_id", json!({
            "type": "object",
            "properties": { "session_id": { "type": "string" } },
            "required": ["session_id"]
        })),
        tool("cli_history", "Get recent CLI execution history", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),

        // Isolated AI Workspace & GUI
        tool("ws_status", "Get isolated AI workspace status", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("ws_start", "Start the isolated AI Windows desktop workspace", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("ws_stop", "Stop the isolated AI Windows desktop workspace", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("ws_launch", "Launch a GUI application inside the isolated AI desktop without affecting user screen", json!({
            "type": "object",
            "properties": {
                "command_line": { "type": "string" },
                "working_dir": { "type": "string" }
            },
            "required": ["command_line"]
        })),
        tool("gui_list_windows", "List windows in AI workspace (or user desktop read-only if scope='user')", json!({
            "type": "object",
            "properties": { "scope": { "type": "string", "enum": ["ai", "user"], "default": "ai" } }
        })),
        tool("gui_screenshot_window", "Capture a screenshot of a specific window HWND without focusing it", json!({
            "type": "object",
            "properties": { "hwnd": { "type": "integer" }, "label": { "type": "string", "default": "window" } },
            "required": ["hwnd"]
        })),
        tool("gui_uia_inspect", "Inspect UI Automation elements of a window HWND", json!({
            "type": "object",
            "properties": { "hwnd": { "type": "integer" }, "max_elements": { "type": "integer", "default": 50 } },
            "required": ["hwnd"]
        })),
        tool("gui_uia_invoke", "Invoke a UI Automation control by name on a target window HWND", json!({
            "type": "object",
            "properties": {
                "hwnd": { "type": "integer" },
                "name": { "type": "string" },
                "user_authorized_main_space": { "type": "boolean", "default": false }
            },
            "required": ["hwnd", "name"]
        })),
        tool("gui_uia_set_value", "Set value of a UI Automation control by name on a target window HWND", json!({
            "type": "object",
            "properties": {
                "hwnd": { "type": "integer" },
                "name": { "type": "string" },
                "value": { "type": "string" },
                "user_authorized_main_space": { "type": "boolean", "default": false }
            },
            "required": ["hwnd", "name", "value"]
        })),
        tool("gui_post_click", "Send targeted background click to window client coordinates without moving physical mouse", json!({
            "type": "object",
            "properties": {
                "hwnd": { "type": "integer" },
                "x": { "type": "integer" },
                "y": { "type": "integer" },
                "user_authorized_main_space": { "type": "boolean", "default": false }
            },
            "required": ["hwnd", "x", "y"]
        })),
        tool("gui_post_text", "Send targeted Unicode text to a window without touching physical keyboard", json!({
            "type": "object",
            "properties": {
                "hwnd": { "type": "integer" },
                "text": { "type": "string" },
                "user_authorized_main_space": { "type": "boolean", "default": false }
            },
            "required": ["hwnd", "text"]
        })),

        // Browser
        tool("brw_status", "Get detected browsers, AI browser state, and open tabs", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("brw_open_tab", "Open a new tab in the isolated AI browser and return its unique tab ID", json!({
            "type": "object",
            "properties": { "url": { "type": "string" } },
            "required": ["url"]
        })),
        tool("brw_close_tab", "Close an AI browser tab by ID", json!({
            "type": "object",
            "properties": { "tab_id": { "type": "string" } },
            "required": ["tab_id"]
        })),
        tool("brw_list_tabs", "List AI browser tabs with unique IDs", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("brw_navigate", "Navigate a specific AI browser tab ID to a URL", json!({
            "type": "object",
            "properties": { "tab_id": { "type": "string" }, "url": { "type": "string" } },
            "required": ["tab_id", "url"]
        })),
        tool("brw_get_dom", "Read full DOM HTML of a specific AI browser tab ID", json!({
            "type": "object",
            "properties": { "tab_id": { "type": "string" } },
            "required": ["tab_id"]
        })),
        tool("brw_eval_js", "Evaluate JavaScript in a specific AI browser tab ID", json!({
            "type": "object",
            "properties": { "tab_id": { "type": "string" }, "expression": { "type": "string" } },
            "required": ["tab_id", "expression"]
        })),
        tool("brw_screenshot_tab", "Capture PNG screenshot of a specific AI browser tab ID", json!({
            "type": "object",
            "properties": { "tab_id": { "type": "string" } },
            "required": ["tab_id"]
        })),

        // Vision & Media
        tool("vis_capture_region", "Capture a specific screen region (x, y, width, height) as optimized JPEG", json!({
            "type": "object",
            "properties": {
                "x": { "type": "integer" },
                "y": { "type": "integer" },
                "width": { "type": "integer" },
                "height": { "type": "integer" }
            },
            "required": ["x", "y", "width", "height"]
        })),
        tool("vis_ocr_file", "Extract text from an image file using Windows OCR", json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"]
        })),
        tool("vis_video_frames", "Extract timestamped frames from a video file", json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "interval_secs": { "type": "number", "default": 2.0 },
                "max_frames": { "type": "integer", "default": 8 }
            },
            "required": ["path"]
        })),
        tool("vis_media_metadata", "Get video/audio file metadata via ffprobe", json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"]
        })),

        // Audio (System loopback only when enabled by user; NO mic/camera)
        tool("aud_status", "Get audio module status (microphone & camera are permanently forbidden)", json!({
            "type": "object", "properties": {}, "additionalProperties": false
        })),
        tool("aud_capture_loopback", "Capture system render audio via WASAPI Loopback (only when explicitly enabled by user)", json!({
            "type": "object",
            "properties": { "duration_secs": { "type": "integer", "default": 5 } }
        })),
        tool("aud_transcribe_file", "Transcribe an audio or video file locally using ffmpeg + whisper.cpp", json!({
            "type": "object",
            "properties": { "path": { "type": "string" }, "language": { "type": "string" } },
            "required": ["path"]
        })),
        tool("task_begin", "Register an agent task. Use its task_id with subsequent calls. Read tasks can run concurrently; write tasks are queued to avoid conflicts.", json!({"type":"object","properties":{"title":{"type":"string"},"mode":{"type":"string","enum":["read","write"],"default":"write"}},"required":["title"]})),
        tool("task_status", "Check your task status; do not act until status is running.", json!({"type":"object","properties":{"task_id":{"type":"string"}},"required":["task_id"]})),
        tool("task_finish", "Complete, fail or cancel your task, release its reservation and notify the local user.", json!({"type":"object","properties":{"task_id":{"type":"string"},"status":{"type":"string","enum":["completed","failed","cancelled"]},"summary":{"type":"string"}},"required":["task_id","status"]})),
    ];
    for def in &mut definitions {
        if !def["name"].as_str().unwrap_or("").starts_with("task_") {
            def["inputSchema"]["properties"]["task_id"] = json!({"type":"string","description":"ID of your running task, if registered."});
        }
    }
    definitions
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema
    })
}
