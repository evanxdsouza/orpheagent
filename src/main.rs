mod agent;
mod config;
mod sdk;
mod skills;
mod tools;
mod update;

use agent::{Agent, Api};
use config::Config;
use sdk::{ClaudeCode, Codex, Say};
use skills::Skill;
use std::io::{self, IsTerminal, Write};
use std::{env, fs};
use tools::{today, MEMORY_FILE};

// shared with the Claude Code plugin in plugin/, so the two never drift apart
const HACK_CLUB: &str = include_str!("../plugin/skills/hack-club/hackclub.md");
const BUDDY: &str = include_str!("../plugin/context/buddy.md");

const MODES: &[(&str, &str)] = &[
    ("buddy", ""),
    (
        "learn",
        "Mode: learn. The user wants to understand, not just get code. Explain what you're doing and why \
in plain words as you go, and define jargon the first time you use it. After a change, suggest one small \
thing they could try changing themselves.",
    ),
    (
        "ship",
        "Mode: ship. Goal: get this project ready to submit to a YSWS program. Check for a README with a \
clear description, a screenshot or demo, and how to run it; a working demo link or release; and the code \
in a public git repo. Check the program's own rules on its website when it matters. Fix what you can, then \
end with a short checklist of what only the user can do.",
    ),
    (
        "hack",
        "Mode: hack. It's a hackathon: get a working prototype running as fast as possible. Pick a simple \
stack the user already has installed, scaffold it, get the core feature working end to end, and skip \
polish. Say what you skipped.",
    ),
    (
        "pro",
        "Mode: pro. The user is experienced. Be terse: do the work, then say what changed in a line or two. \
No explanations unless asked.",
    ),
];

const HELP: &str = "\
/learn  explain everything as you go
/ship   get this project ready for a YSWS submission
/hack   hackathon speed: prototype first, polish never
/pro    terse, just do it
/buddy  back to the default
/ysws   what YSWS programs are open right now?
/skills which of your skills I found, and where
/clear  forget this chat (project memory stays)
/quit   bye (Ctrl-D works too)
";

const USAGE: &str = "\
usage: orpheagent [--setup] [task...]
       orpheagent update

With no task, starts a chat in the current folder. With a task, does it and exits.
  --setup   pick your backend and key again
  update    swap this binary for the latest release
The first run asks which backend to use and saves it (ORPHEAGENT_CONFIG overrides where).
";

enum Brain {
    Agent(Agent),
    Claude(ClaudeCode),
    Codex(Codex),
}

impl Brain {
    fn from(config: Config) -> Brain {
        let Config { backend, model, api_key, base_url } = config;
        match backend.as_str() {
            "claude" => Brain::Claude(ClaudeCode::new(api_key, model)),
            "codex" => Brain::Codex(Codex::new(api_key, model)),
            "anthropic" => Brain::Agent(Agent::new(Api::Anthropic, api_key, model, base_url)),
            _ => Brain::Agent(Agent::new(Api::OpenAi, api_key, model, base_url)),
        }
    }

    fn send(&mut self, system: &str, prompt: &str) -> Result<(), String> {
        let mut failed = None;
        let went = {
            let mut say = |said: Say| match said {
                Say::Text(text) if !text.trim().is_empty() => println!("{}", text.trim()),
                Say::Text(_) => {}
                Say::Tool(name, gist) => println!("\x1b[2m  · {name} {gist}\x1b[0m"),
                Say::Failed(why) => failed = Some(why),
            };
            match self {
                Brain::Agent(agent) => agent.send(system, prompt, &mut say),
                Brain::Claude(claude) => claude.send(system, prompt, &mut say),
                Brain::Codex(codex) => codex.send(system, prompt, &mut say),
            }
        };
        // the CLI's own error event says more than its exit code and log spew
        match failed {
            Some(why) => Err(why),
            None => went,
        }
    }

    fn clear(&mut self) {
        match self {
            Brain::Agent(agent) => agent.clear(),
            Brain::Claude(claude) => claude.clear(),
            Brain::Codex(codex) => codex.clear(),
        }
    }
}

fn system_prompt(mode: &str, skills: &[Skill]) -> String {
    let flavour = MODES.iter().find(|(name, _)| *name == mode).map_or("", |(_, text)| text);
    // no memory file yet just means a fresh project
    let memory = fs::read_to_string(MEMORY_FILE).unwrap_or_default();
    let memory = if memory.trim().is_empty() { "(nothing yet)" } else { memory.trim() };
    let here = env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
    let (y, m, d) = today();
    // every backend gets this list: Claude Code under --bare and codex don't look in all these folders
    let skills = skills::listing(skills);
    format!(
        "{BUDDY}\n\n{flavour}\n\nToday is {y:04}-{m:02}-{d:02}. You're working in {here}.\n\n\
         ## Hack Club cheat sheet\n{HACK_CLUB}\n{skills}## Project memory ({MEMORY_FILE})\n{memory}"
    )
}

fn load_config(force_setup: bool) -> Result<Config, String> {
    let path = config::path()?;
    if !force_setup {
        if let Some(saved) = Config::load(&path)? {
            return Ok(saved);
        }
    }
    if !io::stdin().is_terminal() {
        return Err("no config yet; run orpheagent once in a terminal to set it up".into());
    }
    let fresh = config::setup()?;
    fresh.save(&path)?;
    println!("saved to {}\n", path.display());
    Ok(fresh)
}

fn bail(why: &str) -> ! {
    eprintln!("orpheagent: {why}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return;
    }
    if args == ["update"] {
        println!("{}", update::update().unwrap_or_else(|e| bail(&e)));
        return;
    }
    let config = load_config(args.iter().any(|a| a == "--setup")).unwrap_or_else(|e| bail(&e));
    let label = match config.model.as_str() {
        "" => config.backend.clone(),
        model => format!("{} ({model})", config.backend),
    };
    let mut brain = Brain::from(config);
    let (skills, gripes) = skills::find(&skills::dirs());
    gripes.iter().for_each(|g| eprintln!("orpheagent: {g}"));
    let task = args.iter().filter(|a| !a.starts_with("--")).cloned().collect::<Vec<_>>().join(" ");

    if !task.is_empty() {
        brain.send(&system_prompt("buddy", &skills), &task).unwrap_or_else(|e| bail(&e));
        return;
    }

    println!("orpheagent here, running on {label}. Let's build something! (/help for commands)");
    let mut mode = "buddy";
    loop {
        print!("\n[{mode}] > ");
        io::stdout().flush().ok();
        let mut line = String::new();
        match io::stdin().read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => bail(&format!("couldn't read your input: {e}")),
        }
        let prompt = match line.trim() {
            "" => continue,
            "/quit" | "/exit" => break,
            "/help" => {
                print!("{HELP}");
                continue;
            }
            "/skills" => {
                if skills.is_empty() {
                    println!("no skills yet. Put a folder with a SKILL.md in any of these:");
                    skills::dirs().iter().for_each(|d| println!("  {}", d.display()));
                }
                skills.iter().for_each(|s| println!("{}  \x1b[2m{}\x1b[0m\n  {}", s.name, s.path.display(), s.description));
                continue;
            }
            "/clear" => {
                brain.clear();
                println!("fresh start!");
                continue;
            }
            // fetched here rather than left to the model, so every backend sees the same live list
            "/ysws" => match tools::ysws() {
                Ok(open) => format!(
                    "These Hack Club YSWS programs are open right now:\n{open}\n\n\
                     Point out a few that fit this project, and why."
                ),
                Err(e) => {
                    eprintln!("oops, couldn't fetch the YSWS catalog: {e}");
                    continue;
                }
            },
            cmd if cmd.starts_with('/') => {
                match MODES.iter().find(|(name, _)| cmd[1..] == **name) {
                    Some((name, _)) => {
                        mode = name;
                        println!("{name} mode on");
                    }
                    None => println!("no command {cmd}, try /help"),
                }
                continue;
            }
            text => text.to_string(),
        };
        if let Err(e) = brain.send(&system_prompt(mode, &skills), &prompt) {
            eprintln!("oops: {e}");
        }
    }
    println!("see you, keep shipping!");
}
