#!/usr/bin/env sh
# Sends a Hackatime heartbeat for Claude Code activity, so the time counts.
# File edits count as writes on that file; everything else (reads, commands, your prompts)
# counts as activity on the project folder, so research and chat time isn't dropped.
CLI="$HOME/.wakatime/wakatime-cli"
[ -x "$CLI" ] || exit 0 # no Hackatime set up, nothing to do

input=$(cat)
# shortcut: sed instead of jq so teens don't need jq; a path with an escaped quote in it
# comes out wrong, which only costs that one heartbeat
grab() { printf '%s' "$input" | sed -n "s/.*\"$1\" *: *\"\([^\"]*\)\".*/\1/p" | head -n 1; }
tool=$(grab tool_name)
file=$(grab file_path)
[ -n "$file" ] || file=$(grab notebook_path)
cwd=$(grab cwd)
cwd="${cwd:-${CLAUDE_PROJECT_DIR:-$PWD}}"

write=""
case "$tool" in
  Edit|Write|MultiEdit|NotebookEdit) write="--write" ;;
esac

# in the background, so a slow Hackatime server never holds up Claude
(
  cd "$cwd" 2>/dev/null
  "$CLI" --entity "${file:-$cwd}" $write --plugin "claude-code/1.0 orpheagent-plugin/0.1.0" >/dev/null 2>&1
) &
exit 0
