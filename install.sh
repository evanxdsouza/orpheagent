#!/bin/sh
# curl -fsSL https://raw.githubusercontent.com/evanxdsouza/orpheagent/main/install.sh | sh
set -eu

repo="evanxdsouza/orpheagent"
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) target=aarch64-apple-darwin ;;
  Darwin-x86_64) target=x86_64-apple-darwin ;;
  Linux-x86_64) target=x86_64-unknown-linux-gnu ;;
  *)
    echo "no prebuilt orpheagent for $(uname -s) $(uname -m) yet, but this works if you have Rust:" >&2
    echo "  cargo install --git https://github.com/$repo" >&2
    exit 1
    ;;
esac

dir="${ORPHEAGENT_DIR:-$HOME/.local/bin}"
mkdir -p "$dir"
curl -fsSL "https://github.com/$repo/releases/latest/download/orpheagent-$target" -o "$dir/orpheagent"
chmod +x "$dir/orpheagent"
echo "orpheagent is in $dir"
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "add $dir to your PATH to run it from anywhere" ;;
esac
