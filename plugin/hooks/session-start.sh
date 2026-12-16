#!/usr/bin/env sh
# Puts orpheagent's personality and the project's memory into the session.
# SessionStart hooks add whatever they print to Claude's context.
here=$(dirname "$0")
memory="${CLAUDE_PROJECT_DIR:-.}/.orpheagent.md"

cat "$here/../context/buddy.md"
echo
echo "For anything about Hack Club (YSWS programs and their rules, Hackatime, free tools, Slack), use the hack-club skill."
echo "Modes: /orpheagent:learn, /orpheagent:ship, /orpheagent:hack, /orpheagent:pro, /orpheagent:buddy. Mention them once if the user seems new."
echo
echo "## Project memory (.orpheagent.md)"
# no memory file yet just means a fresh project
if [ -s "$memory" ]; then cat "$memory"; else echo "(nothing yet)"; fi
