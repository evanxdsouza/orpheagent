# orpheagent

A tiny coding agent for Hack Clubbers that runs in your terminal. It reads and writes your files and runs commands for you, knows how Hack Club works, and logs its time to Hackatime. It's named after Orpheus, the Hack Club dino.

Bring your own key: Claude Code, Codex, Anthropic, OpenAI, OpenRouter, Ollama, or any OpenAI-compatible server.

It's a few small Rust files. Read them, fork it, mod it.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/evanxdsouza/orpheagent/main/install.sh | sh
```

On Windows, grab `orpheagent-x86_64-pc-windows-msvc.exe` from the latest release. With Rust installed, `cargo install --git https://github.com/evanxdsouza/orpheagent` works anywhere.

To get the newest version later, run `orpheagent update`.

## Set up

Run `orpheagent` once. It asks which brain to use and for your key, then saves that to `~/.config/orpheagent/config.json`, readable only by you. Run `orpheagent --setup` to change it later.

| backend | what you need | tools it uses |
|---|---|---|
| `claude` | the [`claude` CLI](https://code.claude.com), logged in or with an Anthropic API key | Claude Code's own (edit, grep, web search, subagents...) |
| `codex` | the [`codex` CLI](https://github.com/openai/codex), logged in or with an OpenAI key | Codex's own |
| `anthropic` | an Anthropic API key | orpheagent's five: bash, read, write, remember, ysws |
| `openai` | an OpenAI API key | orpheagent's five |
| `openrouter` | an OpenRouter key | orpheagent's five |
| `ollama` | [Ollama](https://ollama.com) running locally, no key | orpheagent's five |
| `custom` | any OpenAI-compatible URL | orpheagent's five |

With no key, the `claude` backend runs your own Claude Code with whatever you signed in to it with (run `claude` once to sign in); orpheagent never reads or stores that login. Anthropic's rules on third-party tools using a Claude subscription aren't fully clear ([their page](https://code.claude.com/docs/en/legal-and-compliance)), so that's at your own risk. An API key from [console.anthropic.com](https://console.anthropic.com), or the plugin below, has no such question.

Whichever you pick, you still get orpheagent's personality, modes, project memory, Hack Club cheat sheet and Hackatime tracking.

## Or: the Claude Code plugin

Already use Claude Code with your Claude subscription? Add orpheagent to it instead of running the binary:

```
/plugin marketplace add evanxdsouza/orpheagent
/plugin install orpheagent@orpheagent
```

You get the same buddy personality and `.orpheagent.md` project memory, the modes as `/orpheagent:learn`, `/orpheagent:ship`, `/orpheagent:hack`, `/orpheagent:pro` and `/orpheagent:buddy`, `/orpheagent:ysws`, a Hack Club skill, and Hackatime heartbeats for everything Claude Code does. You sign in to Claude Code yourself; the plugin never touches your login.

## Use

```sh
cd my-project
orpheagent                       # chat
orpheagent "make the tests pass" # do one thing and exit
```

In the chat:

| command | what it does |
|---|---|
| `/learn` | explains everything as it goes |
| `/ship` | gets the project ready for a YSWS submission |
| `/hack` | hackathon speed: prototype first, polish never |
| `/pro` | terse, just does it |
| `/ysws` | what YSWS programs are open right now |
| `/skills` | which of your skills it found, and where |
| `/clear` | forgets the chat |

It never asks before running a command or editing a file. Use git, so you can undo anything you don't like.

## What else it does

- **Remembers your project.** It keeps notes in `.orpheagent.md` (goal, stack, how to run it, what's left) and reads them at the start of each run. You can edit that file yourself.
- **Counts toward Hackatime.** If you've set up [Hackatime](https://hackatime.hackclub.com), every file orpheagent (or Claude Code, or Codex) reads or writes sends a heartbeat through your `wakatime-cli`, so the time counts.
- **Knows Hack Club.** [`plugin/skills/hack-club/hackclub.md`](plugin/skills/hack-club/hackclub.md) is its cheat sheet on YSWS rules, free tools and Slack. If something's wrong or missing, send a PR.

## Skills

orpheagent uses [Agent Skills](https://code.claude.com/docs/en/skills), the same `SKILL.md` folders Claude Code and Codex use, with every backend. It looks in these folders, and a project skill wins over a user skill with the same name:

- in your project: `.orpheagent/skills/`, `.claude/skills/`, `.agents/skills/`
- for you: `~/.config/orpheagent/skills/`, `~/.claude/skills/`, `~/.agents/skills/`

Each skill is a folder with a `SKILL.md` that starts with a `name` and a `description`:

```markdown
---
name: deploy
description: How to deploy this project to Nest. Use when the user wants to ship or deploy.
---

Run `./deploy.sh`, then check https://my-project.hackclub.app is up.
```

orpheagent tells the model each skill's name, description and path, and the model reads the `SKILL.md` when one fits. Run `/skills` to see what it found.

## How it's built

- `src/main.rs`: the chat, modes and system prompt
- `src/config.rs`: first-run setup and the config file
- `src/agent.rs`: orpheagent's own agent loop for plain API keys
- `src/sdk.rs`: Rust ports of the Claude Agent SDK and the Codex SDK. Both spawn their CLI and read its JSON event stream, the same way the TypeScript SDKs do.
- `src/tools.rs`: the five built-in tools and the Hackatime heartbeat
- `src/skills.rs`: finds your skills and reads their frontmatter
- `src/update.rs`: `orpheagent update`, which swaps the binary for the latest release
- `plugin/`: the Claude Code plugin. Its `context/buddy.md` and Hack Club cheat sheet are built into the binary too, so both stay in sync.

## Releasing

Push a `v*` tag. GitHub Actions builds Mac, Linux and Windows binaries and attaches them to the release.
