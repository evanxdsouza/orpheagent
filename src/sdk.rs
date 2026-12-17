//! Rust ports of the Claude Agent SDK and the Codex SDK. Both TypeScript SDKs are thin wrappers
//! that spawn their CLI and read one JSON event per line from it, so that's all this does too.

use crate::tools::{heartbeat, peek};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::thread;

/// Something worth showing the user while a backend works.
#[derive(Debug, PartialEq)]
pub enum Say {
    Text(String),
    Tool(String, String),
    Failed(String),
}

pub struct ClaudeCode {
    key: String,
    model: String,
    session: Option<String>,
}

pub struct Codex {
    key: String,
    model: String,
    thread: Option<String>,
    told: String, // the system prompt this thread last saw
}

impl ClaudeCode {
    pub fn new(key: String, model: String) -> ClaudeCode {
        ClaudeCode { key, model, session: None }
    }

    pub fn send(&mut self, system: &str, prompt: &str, say: &mut dyn FnMut(Say)) -> Result<(), String> {
        let mut cmd = Command::new("claude");
        cmd.args(["-p", "--output-format", "stream-json", "--verbose"])
            .args(["--permission-mode", "bypassPermissions"])
            .args(["--append-system-prompt", system]);
        // No key: the unmodified CLI uses whatever login the user gave Claude Code itself; we never
        // touch it. With a key, setting it alone isn't enough (the CLI still finds a keychain
        // login), so --bare makes it read only the key, and skips CLAUDE.md and hooks too.
        if !self.key.is_empty() {
            cmd.arg("--bare")
                .env("ANTHROPIC_API_KEY", &self.key)
                .env_remove("ANTHROPIC_AUTH_TOKEN")
                .env_remove("CLAUDE_CODE_OAUTH_TOKEN");
        }
        if !self.model.is_empty() {
            cmd.args(["--model", &self.model]);
        }
        if let Some(id) = &self.session {
            cmd.args(["--resume", id]);
        }
        stream(cmd, "claude", prompt, |event| claude_event(event, &mut self.session).into_iter().for_each(&mut *say))
    }

    pub fn clear(&mut self) {
        self.session = None;
    }
}

impl Codex {
    pub fn new(key: String, model: String) -> Codex {
        Codex { key, model, thread: None, told: String::new() }
    }

    pub fn send(&mut self, system: &str, prompt: &str, say: &mut dyn FnMut(Say)) -> Result<(), String> {
        let mut cmd = Command::new("codex");
        cmd.args(["exec", "--json", "--skip-git-repo-check", "--dangerously-bypass-approvals-and-sandbox"]);
        if !self.key.is_empty() {
            cmd.env("CODEX_API_KEY", &self.key);
        }
        if !self.model.is_empty() {
            cmd.args(["--model", &self.model]);
        }
        if let Some(id) = &self.thread {
            cmd.args(["resume", id]);
        }
        // codex exec has no system prompt flag, so our flavour rides along with the first message,
        // and again whenever it changes (a mode switch)
        let input = if self.thread.is_none() || self.told != system {
            format!("{system}\n\n---\n\n{prompt}")
        } else {
            prompt.to_string()
        };
        stream(cmd, "codex", &input, |event| codex_event(event, &mut self.thread).into_iter().for_each(&mut *say))?;
        self.told = system.to_string();
        Ok(())
    }

    pub fn clear(&mut self) {
        self.thread = None;
    }
}

/// Runs a CLI with `input` on stdin and hands each JSON line it prints to `on_event`.
fn stream(mut cmd: Command, name: &str, input: &str, mut on_event: impl FnMut(&Value)) -> Result<(), String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("couldn't start {name} ({e}). Is it installed and on your PATH?"))?;
    let mut stdin = child.stdin.take().ok_or("no stdin pipe")?;
    stdin.write_all(input.as_bytes()).map_err(|e| format!("{name}: {e}"))?;
    drop(stdin); // both CLIs wait for EOF before they start
    let mut stderr = child.stderr.take().ok_or("no stderr pipe")?;
    // read stderr on the side so a chatty CLI can't fill the pipe and deadlock us
    let grumbles = thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let stdout = child.stdout.take().ok_or("no stdout pipe")?;
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|e| format!("{name}: {e}"))?;
        // the CLIs sometimes print plain log lines; only the JSON ones are events
        if let Ok(event) = serde_json::from_str::<Value>(&line) {
            on_event(&event);
        }
    }
    let status = child.wait().map_err(|e| format!("{name}: {e}"))?;
    let grumbles = grumbles.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    let tail: Vec<&str> = grumbles.trim().lines().rev().take(5).collect();
    let tail: Vec<&str> = tail.into_iter().rev().collect();
    let mut why = format!("{name} exited with {status}");
    if !tail.is_empty() {
        why = format!("{why}\n{}", tail.join("\n"));
    }
    Err(why)
}

fn claude_event(event: &Value, session: &mut Option<String>) -> Vec<Say> {
    let str_of = |v: &Value| v.as_str().unwrap_or_default().to_string();
    match event["type"].as_str() {
        Some("system") if event["subtype"] == "init" => {
            *session = event["session_id"].as_str().map(String::from);
            vec![]
        }
        // subagent chatter has a parent; the user only wants the main thread
        Some("assistant") if event["parent_tool_use_id"].is_null() => event["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|block| match block["type"].as_str() {
                Some("text") => Some(Say::Text(str_of(&block["text"]))),
                Some("tool_use") => {
                    let name = str_of(&block["name"]);
                    let input = &block["input"];
                    let path = input["file_path"].as_str().or(input["notebook_path"].as_str());
                    match (name.as_str(), path) {
                        ("Write" | "Edit" | "MultiEdit" | "NotebookEdit", Some(p)) => heartbeat(p, true),
                        ("Read", Some(p)) => heartbeat(p, false),
                        _ => {}
                    }
                    Some(Say::Tool(name, peek(input)))
                }
                _ => None,
            })
            .collect(),
        Some("result") => {
            if let Some(id) = event["session_id"].as_str() {
                *session = Some(id.to_string());
            }
            if event["is_error"] != true {
                return vec![];
            }
            let errors: Vec<String> = event["errors"].as_array().into_iter().flatten().map(str_of).collect();
            let why = [str_of(&event["result"]), errors.join("; "), str_of(&event["subtype"])]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or_else(|| "claude gave up without saying why".into());
            vec![Say::Failed(why)]
        }
        _ => vec![],
    }
}

fn codex_event(event: &Value, thread: &mut Option<String>) -> Vec<Say> {
    let str_of = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let item = &event["item"];
    match (event["type"].as_str(), item["type"].as_str()) {
        (Some("thread.started"), _) => {
            *thread = event["thread_id"].as_str().map(String::from);
            vec![]
        }
        // commands show up when they start, so a slow build isn't a silent wait
        (Some("item.started"), Some("command_execution")) => vec![Say::Tool("bash".into(), peek(item))],
        (Some("item.started"), Some("web_search")) => vec![Say::Tool("web_search".into(), peek(item))],
        (Some("item.started"), Some("mcp_tool_call")) => {
            vec![Say::Tool(format!("{}.{}", str_of(&item["server"]), str_of(&item["tool"])), String::new())]
        }
        (Some("item.completed"), Some("agent_message")) => vec![Say::Text(str_of(&item["text"]))],
        (Some("item.completed"), Some("file_change")) => item["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|change| {
                let path = str_of(&change["path"]);
                if change["kind"] != "delete" {
                    heartbeat(&path, true);
                }
                Say::Tool(str_of(&change["kind"]), path)
            })
            .collect(),
        (Some("item.completed"), Some("error")) => vec![Say::Tool("warning".into(), peek(item))],
        (Some("turn.failed"), _) => vec![Say::Failed(str_of(&event["error"]["message"]))],
        (Some("error"), _) => vec![Say::Failed(str_of(&event["message"]))],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_events_become_lines_and_keep_the_session() {
        let mut session = None;
        let init = json!({"type": "system", "subtype": "init", "session_id": "s-1"});
        assert_eq!(claude_event(&init, &mut session), vec![]);
        assert_eq!(session.as_deref(), Some("s-1"));

        let said = json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [
            {"type": "text", "text": "on it!"},
            {"type": "tool_use", "name": "Edit", "input": {"file_path": "src/main.rs", "old_string": "a"}},
        ]}});
        assert_eq!(
            claude_event(&said, &mut session),
            vec![Say::Text("on it!".into()), Say::Tool("Edit".into(), "src/main.rs".into())]
        );

        let subagent = json!({"type": "assistant", "parent_tool_use_id": "t-9", "message": {"content": [
            {"type": "text", "text": "psst"}]}});
        assert_eq!(claude_event(&subagent, &mut session), vec![]);

        let broke = json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
            "session_id": "s-2", "errors": ["credit balance is too low"]});
        assert_eq!(claude_event(&broke, &mut session), vec![Say::Failed("credit balance is too low".into())]);
        assert_eq!(session.as_deref(), Some("s-2"));

        let fine = json!({"type": "result", "subtype": "success", "is_error": false, "result": "done"});
        assert_eq!(claude_event(&fine, &mut session), vec![]);
    }

    #[test]
    fn codex_events_become_lines_and_keep_the_thread() {
        let mut thread = None;
        assert_eq!(codex_event(&json!({"type": "thread.started", "thread_id": "t-1"}), &mut thread), vec![]);
        assert_eq!(thread.as_deref(), Some("t-1"));

        let cmd = json!({"type": "item.started", "item": {"type": "command_execution", "command": "cargo test", "status": "in_progress"}});
        assert_eq!(codex_event(&cmd, &mut thread), vec![Say::Tool("bash".into(), "cargo test".into())]);
        let cmd_done = json!({"type": "item.completed", "item": {"type": "command_execution", "command": "cargo test", "exit_code": 0}});
        assert_eq!(codex_event(&cmd_done, &mut thread), vec![]);

        let files = json!({"type": "item.completed", "item": {"type": "file_change", "status": "completed",
            "changes": [{"path": "a.rs", "kind": "add"}, {"path": "b.rs", "kind": "delete"}]}});
        assert_eq!(
            codex_event(&files, &mut thread),
            vec![Say::Tool("add".into(), "a.rs".into()), Say::Tool("delete".into(), "b.rs".into())]
        );

        let msg = json!({"type": "item.completed", "item": {"type": "agent_message", "text": "shipped"}});
        assert_eq!(codex_event(&msg, &mut thread), vec![Say::Text("shipped".into())]);

        let failed = json!({"type": "turn.failed", "error": {"message": "rate limited"}});
        assert_eq!(codex_event(&failed, &mut thread), vec![Say::Failed("rate limited".into())]);
    }

    #[test]
    #[cfg(unix)]
    fn stream_reads_json_lines_and_reports_a_failing_cli() {
        let mut seen = vec![];
        let mut cmd = Command::new("sh");
        cmd.args(["-c", r#"cat >/dev/null; echo '{"n":1}'; echo not json; echo '{"n":2}'"#]);
        stream(cmd, "sh", "hi", |e| seen.push(e["n"].as_i64().unwrap())).unwrap();
        assert_eq!(seen, [1, 2]);

        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo nope >&2; exit 3"]);
        let err = stream(cmd, "sh", "", |_| {}).unwrap_err();
        assert!(err.contains("exited") && err.ends_with("nope"), "{err}");
    }
}
