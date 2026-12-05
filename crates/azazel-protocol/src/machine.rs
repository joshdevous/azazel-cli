//! The wire between `azazel connect` (a PC) and `azazel serve`: one JSON object per WebSocket text
//! message, each with `v: 1`. Not part of the RPC `Command` and `Frame` enums.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The version every message carries; it grows when a change would break an older connector.
pub const MACHINE_WIRE: u32 = 1;

/// What a PC lets the server do: `read` (read, glob, grep), `edit` (and write, edit, patch,
/// ast_grep) or `full` (and shell, job, pty).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Allow {
    Read,
    Edit,
    Full,
}

/// Every tool a session on a machine runs there instead of on the server.
pub const ROUTED_TOOLS: [&str; 10] = [
    "read", "glob", "grep", "write", "edit", "patch", "ast_grep", "shell", "job", "pty",
];

impl Allow {
    /// Whether this level lets the server use `tool`.
    pub fn grants(self, tool: &str) -> bool {
        let needed = match tool {
            "read" | "glob" | "grep" => Allow::Read,
            "write" | "edit" | "patch" | "ast_grep" => Allow::Edit,
            "shell" | "job" | "pty" => Allow::Full,
            _ => return false,
        };
        self >= needed
    }
}

/// A tool the PC offers, as the model sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireTool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// One block of a tool result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WireBlock {
    Text {
        text: String,
    },
    /// `data` is base64.
    Image {
        mime: String,
        data: String,
    },
}

/// The result of a call.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WireOutput {
    pub content: Vec<WireBlock>,
    pub is_error: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl WireOutput {
    pub fn error(text: impl Into<String>) -> Self {
        WireOutput {
            content: vec![WireBlock::Text { text: text.into() }],
            is_error: true,
            details: None,
        }
    }
}

/// Connector to server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToServer {
    Hello {
        v: u32,
        version: String,
        os: String,
        name: String,
        folders: Vec<String>,
        allow: Allow,
        tools: Vec<WireTool>,
    },
    Update {
        v: u32,
        call: String,
        update: String,
    },
    Done {
        v: u32,
        call: String,
        output: WireOutput,
    },
    FoldersResult {
        v: u32,
        request: String,
        result: Value,
    },
    GitResult {
        v: u32,
        request: String,
        result: Value,
    },
    /// The answer to a [`ToConnector::Fs`]: `{"ok": …}` or `{"error": "…"}`.
    FsResult {
        v: u32,
        request: String,
        result: Value,
    },
    /// What happened to the terminal `pty` the server opened here.
    Pty {
        v: u32,
        pty: String,
        event: PtyEvent,
    },
    Pong {
        v: u32,
    },
}

/// What the PC reports of a terminal. `data` is base64.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum PtyEvent {
    Opened,
    Output { data: String },
    Exit,
    Error { message: String },
}

/// What the server asks of a terminal on the PC. `data` is base64.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PtyOp {
    Open { cwd: String, rows: u16, cols: u16 },
    Input { data: String },
    Resize { rows: u16, cols: u16 },
    Close,
}

/// Server to connector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToConnector {
    Welcome {
        v: u32,
        machine_id: String,
    },
    Call {
        v: u32,
        call: String,
        session: String,
        agent: String,
        tool: String,
        input: Value,
        cwd: String,
    },
    Cancel {
        v: u32,
        call: String,
    },
    EndSession {
        v: u32,
        session: String,
    },
    Folders {
        v: u32,
        request: String,
        #[serde(default)]
        under: Option<String>,
    },
    Git {
        v: u32,
        request: String,
        cwd: String,
        op: String,
    },
    /// Looks into the shared folders: `op` is `dirs` (the subfolders of the folder `path`, or the
    /// shared folders when it is empty), `list` (one directory of the project folder `root`, `path`
    /// relative to it) or `file` (a text file of `root`).
    Fs {
        v: u32,
        request: String,
        op: String,
        #[serde(default)]
        root: String,
        #[serde(default)]
        path: String,
    },
    /// A terminal on the PC; only with `allow = "full"`.
    Pty {
        v: u32,
        pty: String,
        op: PtyOp,
    },
    Ping {
        v: u32,
    },
    /// The machine was revoked: the connector forgets its token and ends.
    Revoked {
        v: u32,
    },
}

/// A session process to the serve process, as JSON lines on the machine's local socket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)] // one short-lived message per line; boxing would change nothing on the wire
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ToHub {
    /// The hub refuses a call for a session that was not started on `machine`.
    Call {
        machine: String,
        /// The background session making the call.
        host: String,
        call: String,
        session: String,
        agent: String,
        tool: String,
        input: Value,
        cwd: String,
        /// The secret the serve process gave this session when it started it.
        #[serde(default)]
        secret: String,
    },
    Cancel {
        host: String,
        call: String,
        secret: String,
    },
    End {
        machine: String,
        host: String,
        session: String,
        secret: String,
    },
    Info {
        machine: String,
    },
}

/// The serve process to a session process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum FromHub {
    Update {
        call: String,
        update: String,
    },
    Done {
        call: String,
        output: WireOutput,
    },
    Info {
        name: String,
        os: String,
        online: bool,
        allow: Option<Allow>,
        tools: Vec<WireTool>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_levels_nest() {
        assert!(Allow::Read.grants("grep") && !Allow::Read.grants("write"));
        assert!(Allow::Edit.grants("patch") && !Allow::Edit.grants("shell"));
        assert!(Allow::Full.grants("pty") && !Allow::Full.grants("web_fetch"));
    }

    #[test]
    fn a_call_round_trips_as_one_object() {
        let call = ToConnector::Call {
            v: MACHINE_WIRE,
            call: "c1".into(),
            session: "s".into(),
            agent: "lead".into(),
            tool: "write".into(),
            input: serde_json::json!({"path": "a"}),
            cwd: "/p".into(),
        };
        let text = serde_json::to_string(&call).unwrap();
        assert!(text.contains(r#""type":"call""#));
        assert_eq!(serde_json::from_str::<ToConnector>(&text).unwrap(), call);
    }
}
