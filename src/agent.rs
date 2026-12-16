//! orpheagent's own agent loop, for when you bring a plain API key instead of a CLI.

use crate::sdk::Say;
use crate::tools::{peek, run_tool};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq)]
pub enum Api {
    Anthropic,
    OpenAi, // OpenAI itself, OpenRouter, Ollama and any other OpenAI-compatible server
}

pub struct Agent {
    api: Api,
    key: String,
    model: String,
    base_url: String,
    chat: Vec<Value>,
}

struct Call {
    id: String,
    name: String,
    args: Result<Value, String>,
}

impl Agent {
    pub fn new(api: Api, key: String, model: String, base_url: String) -> Agent {
        Agent { api, key, model, base_url: base_url.trim_end_matches('/').to_string(), chat: vec![] }
    }

    pub fn clear(&mut self) {
        self.chat.clear();
    }

    pub fn send(&mut self, system: &str, prompt: &str, say: &mut dyn FnMut(Say)) -> Result<(), String> {
        let mark = self.chat.len();
        self.chat.push(json!({"role": "user", "content": prompt}));
        let went = self.run(system, say);
        if went.is_err() {
            // drop the half-finished turn so the next message starts from a history the API accepts
            self.chat.truncate(mark);
        }
        went
    }

    fn run(&mut self, system: &str, say: &mut dyn FnMut(Say)) -> Result<(), String> {
        loop {
            eprint!("\x1b[2m  thinking...\x1b[0m\r");
            let asked = self.ask(system);
            eprint!("\x1b[2K");
            let (msg, text, calls) = asked?;
            self.chat.push(msg);
            if !text.trim().is_empty() {
                say(Say::Text(text));
            }
            if calls.is_empty() {
                return Ok(());
            }
            let done = calls
                .into_iter()
                .map(|call| {
                    let out = match call.args {
                        Ok(args) => {
                            say(Say::Tool(call.name.clone(), peek(&args)));
                            run_tool(&call.name, &args)
                        }
                        Err(e) => format!("error: arguments weren't valid JSON: {e}"),
                    };
                    (call.id, out)
                })
                .collect();
            self.chat.extend(results(self.api, done));
        }
    }

    /// One round trip: the message to keep in history, its text, and the tools it wants run.
    fn ask(&self, system: &str) -> Result<(Value, String, Vec<Call>), String> {
        match self.api {
            Api::OpenAi => {
                let mut messages = vec![json!({"role": "system", "content": system})];
                messages.extend_from_slice(&self.chat);
                let body = json!({"model": self.model, "messages": messages, "tools": tools(self.api)});
                let auth = format!("Bearer {}", self.key);
                // Ollama and some local servers take no key at all
                let headers: &[(&str, &str)] = if self.key.is_empty() { &[] } else { &[("Authorization", &auth)] };
                let reply = post(&format!("{}/chat/completions", self.base_url), headers, body)?;
                let msg = reply["choices"][0]["message"].clone();
                if msg.is_null() {
                    return Err(format!("odd reply from {}: {reply}", self.base_url));
                }
                let text = msg["content"].as_str().unwrap_or_default().to_string();
                let calls = msg["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| Call {
                        id: c["id"].as_str().unwrap_or_default().to_string(),
                        name: c["function"]["name"].as_str().unwrap_or_default().to_string(),
                        args: serde_json::from_str(c["function"]["arguments"].as_str().unwrap_or("{}"))
                            .map_err(|e| e.to_string()),
                    })
                    .collect();
                Ok((msg, text, calls))
            }
            Api::Anthropic => {
                let mut body = json!({
                    "model": self.model,
                    "max_tokens": 16000,
                    "system": system,
                    "messages": self.chat,
                    "tools": tools(self.api),
                });
                let mut headers = vec![("x-api-key", self.key.as_str()), ("anthropic-version", "2026-10-21")];
                // shortcut: effort and refusal fallbacks only on the models we know take them; older
                // ones 400 on these fields, so they just go without
                if ["claude-opus-5", "claude-fable-5", "claude-sonnet-5-5"].iter().any(|m| self.model.starts_with(m)) {
                    body["output_config"] = json!({"effort": "high"});
                    body["fallbacks"] = json!("default");
                    headers.push(("anthropic-beta", "server-side-fallback-2026-07-01"));
                }
                let reply = post(&format!("{}/messages", self.base_url), &headers, body)?;
                if reply["stop_reason"] == "refusal" {
                    return Err("Claude passed on that one. Try putting it another way?".into());
                }
                let content = reply["content"].as_array().ok_or_else(|| format!("odd reply from Claude: {reply}"))?;
                let text = content
                    .iter()
                    .filter(|b| b["type"] == "text")
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let calls = content
                    .iter()
                    .filter(|b| b["type"] == "tool_use")
                    .map(|b| Call {
                        id: b["id"].as_str().unwrap_or_default().to_string(),
                        name: b["name"].as_str().unwrap_or_default().to_string(),
                        args: Ok(b["input"].clone()),
                    })
                    .collect();
                // content goes back verbatim: Claude needs its thinking and fallback blocks untouched
                Ok((json!({"role": "assistant", "content": content}), text, calls))
            }
        }
    }
}

fn results(api: Api, done: Vec<(String, String)>) -> Vec<Value> {
    match api {
        Api::OpenAi => done
            .into_iter()
            .map(|(id, out)| json!({"role": "tool", "tool_call_id": id, "content": out}))
            .collect(),
        // Claude wants every result from one turn in a single user message
        Api::Anthropic => {
            let blocks: Vec<Value> = done
                .into_iter()
                .map(|(id, out)| json!({"type": "tool_result", "tool_use_id": id, "content": out}))
                .collect();
            vec![json!({"role": "user", "content": blocks})]
        }
    }
}

fn tools(api: Api) -> Value {
    let text = |what: &str| json!({"type": "string", "description": what});
    let specs = [
        ("bash", "Run a shell command in the project folder. Returns exit code and output.",
            json!({"command": text("the command")}), vec!["command"]),
        ("read_file", "Read a text file.", json!({"path": text("file path")}), vec!["path"]),
        ("write_file", "Create or overwrite a file with the full new content. Makes parent folders.",
            json!({"path": text("file path"), "content": text("the whole file")}), vec!["path", "content"]),
        ("remember", "Save a short note to this project's memory for next time.",
            json!({"note": text("one line")}), vec!["note"]),
        ("ysws", "List Hack Club YSWS programs that are open right now, with deadlines and links.",
            json!({}), vec![]),
    ];
    let defs = specs.into_iter().map(|(name, description, properties, required)| {
        let schema = json!({"type": "object", "properties": properties, "required": required});
        match api {
            Api::OpenAi => json!({"type": "function", "function": {"name": name, "description": description, "parameters": schema}}),
            Api::Anthropic => json!({"name": name, "description": description, "input_schema": schema}),
        }
    });
    Value::Array(defs.collect())
}

fn post(url: &str, headers: &[(&str, &str)], body: Value) -> Result<Value, String> {
    let mut req = ureq::post(url);
    for (name, value) in headers {
        req = req.set(name, value);
    }
    match req.send_json(body) {
        Ok(resp) => resp.into_json().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, resp)) => {
            Err(format!("HTTP {code}: {}", resp.into_string().unwrap_or_default()))
        }
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_results_take_each_apis_shape() {
        let done = || vec![("a".to_string(), "one".to_string()), ("b".to_string(), "two".to_string())];
        let openai = results(Api::OpenAi, done());
        assert_eq!(openai.len(), 2);
        assert_eq!(openai[1], json!({"role": "tool", "tool_call_id": "b", "content": "two"}));
        let claude = results(Api::Anthropic, done());
        assert_eq!(claude.len(), 1, "Claude needs one user message for the whole batch");
        assert_eq!(claude[0]["content"][0], json!({"type": "tool_result", "tool_use_id": "a", "content": "one"}));
    }

    #[test]
    fn a_failed_turn_leaves_no_dangling_message() {
        // nothing listens on port 9, so the request fails fast
        let mut agent = Agent::new(Api::OpenAi, String::new(), "m".into(), "http://127.0.0.1:9/v1/".into());
        assert!(agent.send("sys", "hi", &mut |_| {}).is_err());
        assert!(agent.chat.is_empty());
    }
}
