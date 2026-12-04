//! The tools of a session that works on a connected machine: same names and schemas as the
//! local ones, but each call is sent to the machine through the serve process.

use std::sync::Arc;

use async_trait::async_trait;
use azazel_agent::AgentInfo;
use azazel_agent::tool::{Access, Tool, ToolCtx, ToolOutput};
use azazel_ai::Block;
use azazel_core::ext::{ExtError, Extension, Registrar};
use azazel_core::prompt::SystemPartProvider;
use azazel_protocol::machine::{FromHub, ROUTED_TOOLS, ToHub, WireBlock, WireOutput, WireTool};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

use crate::detach::socket;

/// What the serve process says about the machine.
pub struct MachineInfo {
    pub name: String,
    pub os: String,
    pub tools: Vec<WireTool>,
}

/// Asks the serve process for the machine's name, system and tools.
pub async fn info(home: &std::path::Path, machine: &str) -> Result<MachineInfo, String> {
    let name = super::hub_socket(home, machine).map_err(|e| e.to_string())?;
    let (mut reader, mut writer) = socket::connect(&name)
        .await
        .map_err(|e| format!("cannot reach the server's machine hub: {e}"))?;
    let mut line = serde_json::to_string(&ToHub::Info {
        machine: machine.to_string(),
    })
    .map_err(|e| e.to_string())?;
    line.push('\n');
    writer
        .write_all(line.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    let mut answer = String::new();
    reader.read_line(&mut answer).await.map_err(|e| e.to_string())?;
    match serde_json::from_str::<FromHub>(&answer) {
        Ok(FromHub::Info { name, os, tools, .. }) => Ok(MachineInfo { name, os, tools }),
        _ => Err("the machine hub gave no answer".to_string()),
    }
}

pub struct ProxyExt {
    pub home: std::path::PathBuf,
    pub machine: String,
    pub host: String,
    pub cwd: String,
    pub info: MachineInfo,
}

impl Extension for ProxyExt {
    fn id(&self) -> &str {
        "machine-tools"
    }

    fn register(&self, r: &mut Registrar) -> Result<(), ExtError> {
        for tool in &self.info.tools {
            if ROUTED_TOOLS.contains(&tool.name.as_str()) {
                r.tool(Arc::new(Proxy {
                    spec: tool.clone(),
                    home: self.home.clone(),
                    machine: self.machine.clone(),
                    host: self.host.clone(),
                    cwd: self.cwd.clone(),
                }));
            }
        }
        r.system_part(
            "machine",
            Arc::new(Part(format!(
                "# Machine\nThis session works on the connected machine \"{}\" ({}). Its files and \
                 commands are on that machine, in {}: write shell commands for {}. Sub-agents share \
                 this machine and folder; git worktrees, the code index and language-server checks \
                 are not available here.",
                self.info.name, self.info.os, self.cwd, self.info.os
            ))),
        );
        Ok(())
    }
}

struct Part(String);

#[async_trait]
impl SystemPartProvider for Part {
    async fn render(&self, _agent: &AgentInfo) -> Option<String> {
        Some(self.0.clone())
    }
}

struct Proxy {
    spec: WireTool,
    home: std::path::PathBuf,
    machine: String,
    host: String,
    cwd: String,
}

#[async_trait]
impl Tool for Proxy {
    fn name(&self) -> &str {
        &self.spec.name
    }
    fn description(&self) -> &str {
        &self.spec.description
    }
    fn schema(&self) -> Value {
        self.spec.schema.clone()
    }
    fn access(&self, _input: &Value) -> Access {
        match self.spec.name.as_str() {
            "read" | "glob" | "grep" => Access::Read,
            "write" | "edit" | "patch" | "ast_grep" => Access::Write,
            _ => Access::Exec,
        }
    }
    fn subjects(&self, input: &Value) -> Vec<String> {
        // Paths are the PC's, not the server's: judging them against the server's folders would
        // mark every relative path protected. The connector confines them to the shared folders.
        ["command"]
            .iter()
            .filter_map(|k| input.get(k).and_then(Value::as_str))
            .map(str::to_string)
            .collect()
    }
    async fn call(&self, input: Value, ctx: &ToolCtx) -> ToolOutput {
        match self.send(input, ctx).await {
            Ok(output) => output,
            Err(why) => ToolOutput::error(why),
        }
    }
}

impl Proxy {
    async fn send(&self, input: Value, ctx: &ToolCtx) -> Result<ToolOutput, String> {
        let name = super::hub_socket(&self.home, &self.machine).map_err(|e| e.to_string())?;
        let (mut reader, mut writer) = socket::connect(&name)
            .await
            .map_err(|e| format!("cannot reach the server's machine hub: {e}"))?;
        let call = ctx.call_id.clone();
        let cwd = if ctx.cwd.starts_with(&self.cwd) {
            ctx.cwd.display().to_string()
        } else {
            self.cwd.clone()
        };
        let mut line = serde_json::to_string(&ToHub::Call {
            machine: self.machine.clone(),
            host: self.host.clone(),
            call: call.clone(),
            session: ctx.session_id.clone(),
            agent: ctx.agent_id.clone(),
            tool: self.spec.name.clone(),
            input,
            cwd,
        })
        .map_err(|e| e.to_string())?;
        line.push('\n');
        writer
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        let mut answer = String::new();
        loop {
            answer.clear();
            tokio::select! {
                _ = ctx.cancel.cancelled() => {
                    let mut cancel = serde_json::to_string(&ToHub::Cancel { call: call.clone() }).map_err(|e| e.to_string())?;
                    cancel.push('\n');
                    let _ = writer.write_all(cancel.as_bytes()).await;
                    return Ok(ToolOutput::error("cancelled"));
                }
                read = reader.read_line(&mut answer) => {
                    if read.map_err(|e| e.to_string())? == 0 {
                        return Err("the server's machine hub closed the connection".to_string());
                    }
                }
            }
            match serde_json::from_str::<FromHub>(&answer) {
                Ok(FromHub::Update { update, .. }) => ctx.update.send(update),
                Ok(FromHub::Done { output, .. }) => return Ok(output_of(output)),
                _ => {}
            }
        }
    }
}

fn output_of(output: WireOutput) -> ToolOutput {
    ToolOutput {
        content: output
            .content
            .into_iter()
            .map(|b| match b {
                WireBlock::Text { text } => Block::text(text),
                WireBlock::Image { mime, data } => Block::Image { mime, data },
            })
            .collect(),

        is_error: output.is_error,
        details: output.details,
    }
}
