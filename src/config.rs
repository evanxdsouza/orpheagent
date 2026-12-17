use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::env;

#[derive(PartialEq)]
pub enum Key {
    Required,
    Optional,
    NotUsed,
}

pub struct Backend {
    pub name: &'static str,
    pub blurb: &'static str,
    pub key: Key,
    pub key_hint: &'static str,
    pub base_url: &'static str,
    pub model: &'static str,
    pub needs_model: bool,
}

pub const BACKENDS: [Backend; 7] = [
    Backend {
        name: "claude",
        blurb: "Claude Agent SDK: Claude Code's own tools (needs the claude CLI)",
        key: Key::Optional,
        key_hint: "Anthropic API key, or press enter to use your Claude Code login",
        base_url: "",
        model: "",
        needs_model: false,
    },
    Backend {
        name: "codex",
        blurb: "Codex SDK: Codex's own tools (needs the codex CLI)",
        key: Key::Optional,
        key_hint: "OpenAI API key, or press enter to use your codex login",
        base_url: "",
        model: "",
        needs_model: false,
    },
    Backend {
        name: "anthropic",
        blurb: "Anthropic API key with orpheagent's own small tool set",
        key: Key::Required,
        key_hint: "Anthropic API key (console.anthropic.com)",
        base_url: "https://api.anthropic.com/v1",
        model: "claude-opus-5-5",
        needs_model: true,
    },
    Backend {
        name: "openai",
        blurb: "OpenAI API key",
        key: Key::Required,
        key_hint: "OpenAI API key (platform.openai.com)",
        base_url: "https://api.openai.com/v1",
        model: "",
        needs_model: true,
    },
    Backend {
        name: "openrouter",
        blurb: "OpenRouter key: one key, hundreds of models",
        key: Key::Required,
        key_hint: "OpenRouter key (openrouter.ai/keys)",
        base_url: "https://openrouter.ai/api/v1",
        model: "",
        needs_model: true,
    },
    Backend {
        name: "ollama",
        blurb: "local models with Ollama: free, offline, no key",
        key: Key::NotUsed,
        key_hint: "",
        base_url: "http://localhost:11434/v1",
        model: "",
        needs_model: true,
    },
    Backend {
        name: "custom",
        blurb: "any other OpenAI-compatible server",
        key: Key::Optional,
        key_hint: "API key, or press enter if it needs none",
        base_url: "",
        model: "",
        needs_model: true,
    },
];

#[derive(Debug, PartialEq)]
pub struct Config {
    pub backend: String,
    pub model: String,
    pub api_key: String,
    pub base_url: String,
}

pub fn backend(name: &str) -> Option<&'static Backend> {
    BACKENDS.iter().find(|b| b.name == name)
}

pub fn path() -> Result<PathBuf, String> {
    if let Some(custom) = env::var_os("ORPHEAGENT_CONFIG") {
        return Ok(PathBuf::from(custom));
    }
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .or_else(|| env::var_os("APPDATA").map(PathBuf::from))
        .ok_or("can't find a home folder for the config; set ORPHEAGENT_CONFIG")?;
    Ok(base.join("orpheagent").join("config.json"))
}

impl Config {
    /// None when there's no config yet, which means first run.
    pub fn load(path: &Path) -> Result<Option<Config>, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let saved: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let field = |key: &str| saved[key].as_str().unwrap_or_default().to_string();
        let config = Config { backend: field("backend"), model: field("model"), api_key: field("api_key"), base_url: field("base_url") };
        if backend(&config.backend).is_none() {
            return Err(format!("{}: unknown backend {:?}, run orpheagent --setup", path.display(), config.backend));
        }
        Ok(Some(config))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let saved = json!({"backend": self.backend, "model": self.model, "api_key": self.api_key, "base_url": self.base_url});
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            options.mode(0o600);
            // mode() only applies to new files, so tighten an old one too: it holds a key
            if path.exists() {
                fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        let mut file = options.open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        writeln!(file, "{saved:#}").map_err(|e| format!("{}: {e}", path.display()))
    }
}

pub fn setup() -> Result<Config, String> {
    println!("Let's set up orpheagent. Bring your own key: which brain should it use?\n");
    for (i, b) in BACKENDS.iter().enumerate() {
        println!("  {}) {:<11}{}", i + 1, b.name, b.blurb);
    }
    let pick = loop {
        let answer = ask("\nnumber: ")?;
        let chosen = answer.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| BACKENDS.get(i));
        match chosen {
            Some(b) => break b,
            None => println!("pick 1 to {}", BACKENDS.len()),
        }
    };

    let base_url = match pick.name {
        "custom" => loop {
            let url = ask("base URL (ends in /v1 for most servers): ")?;
            if url.starts_with("http://") || url.starts_with("https://") {
                break url;
            }
            println!("that needs to start with http:// or https://");
        },
        "ollama" => or_default(ask(&format!("Ollama URL [{}]: ", pick.base_url))?, pick.base_url),
        _ => pick.base_url.to_string(),
    };

    let api_key = match pick.key {
        Key::NotUsed => String::new(),
        Key::Optional => ask_secret(&format!("{}: ", pick.key_hint))?,
        Key::Required => loop {
            let key = ask_secret(&format!("{}: ", pick.key_hint))?;
            if !key.is_empty() {
                break key;
            }
            println!("{} needs a key", pick.name);
        },
    };

    let model = loop {
        let hint = match (pick.model, pick.needs_model) {
            ("", true) => "model name, as your provider spells it: ".to_string(),
            ("", false) => "model (enter for the CLI's default): ".to_string(),
            (default, _) => format!("model [{default}]: "),
        };
        let model = or_default(ask(&hint)?, pick.model);
        if !model.is_empty() || !pick.needs_model {
            break model;
        }
    };

    Ok(Config { backend: pick.name.to_string(), model, api_key, base_url })
}

fn or_default(answer: String, default: &str) -> String {
    if answer.is_empty() { default.to_string() } else { answer }
}

fn ask(question: &str) -> Result<String, String> {
    print!("{question}");
    io::stdout().flush().ok();
    let mut line = String::new();
    match io::stdin().read_line(&mut line) {
        Ok(0) => Err("setup cancelled".into()),
        Ok(_) => Ok(line.trim().to_string()),
        Err(e) => Err(format!("couldn't read your answer: {e}")),
    }
}

fn ask_secret(question: &str) -> Result<String, String> {
    // shortcut: stty only exists on Mac/Linux, so Windows shows the key as you type it
    let hide = io::stdin().is_terminal() && !cfg!(windows);
    if hide {
        let _ = Command::new("stty").arg("-echo").status();
    }
    let answer = ask(question);
    if hide {
        let _ = Command::new("stty").arg("echo").status();
        println!();
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        env::temp_dir().join(format!("orpheagent-{name}-{}", std::process::id())).join("config.json")
    }

    #[test]
    fn saved_config_loads_back_and_only_you_can_read_it() {
        let path = scratch("roundtrip");
        let config = Config { backend: "openrouter".into(), model: "some/model".into(), api_key: "sk-test".into(), base_url: "https://openrouter.ai/api/v1".into() };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), Some(config));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn missing_config_means_first_run_and_junk_is_an_error() {
        let path = scratch("junk");
        assert_eq!(Config::load(&path).unwrap(), None);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"backend": "hackclub"}"#).unwrap();
        assert!(Config::load(&path).unwrap_err().contains("unknown backend \"hackclub\""));
        fs::write(&path, "not json").unwrap();
        assert!(Config::load(&path).is_err());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
