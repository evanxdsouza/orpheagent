use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, thread};

pub const MEMORY_FILE: &str = ".orpheagent.md";
const YSWS_URL: &str = "https://raw.githubusercontent.com/hackclub/YSWS-Catalog/main/api.json";
// a giant build log eats the model's context and tells it nothing new
const MAX_OUTPUT: usize = 20_000;

pub fn run_tool(name: &str, args: &Value) -> String {
    let arg = |key: &str| args[key].as_str().unwrap_or_default();
    let done = match name {
        "bash" => sh(arg("command")),
        "read_file" => read_file(arg("path")),
        "write_file" => write_file(arg("path"), arg("content")),
        "remember" => remember(arg("note")),
        "ysws" => ysws(),
        _ => Err(format!("no tool called {name}")),
    };
    done.unwrap_or_else(|e| format!("error: {e}"))
}

/// One short line describing a tool call, for the dim progress lines.
pub fn peek(args: &Value) -> String {
    let gist = ["command", "file_path", "path", "pattern", "url", "query", "note", "message"]
        .iter()
        .find_map(|k| args[*k].as_str())
        .unwrap_or_default();
    let line = gist.lines().next().unwrap_or_default();
    if line.chars().count() > 80 {
        format!("{}...", line.chars().take(80).collect::<String>())
    } else {
        line.to_string()
    }
}

fn sh(command: &str) -> Result<String, String> {
    let (shell, flag) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
    // shortcut: no timeout, so a command that never exits hangs the agent; add one if that bites
    let out = Command::new(shell)
        .args([flag, command])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let code = out.status.code().map_or("killed".to_string(), |c| c.to_string());
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Ok(format!("exit {code}\n{}", clip(text)))
}

fn read_file(path: &str) -> Result<String, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    heartbeat(path, false);
    Ok(clip(text))
}

fn write_file(path: &str, content: &str) -> Result<String, String> {
    if let Some(dir) = Path::new(path).parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    fs::write(path, content).map_err(|e| format!("{path}: {e}"))?;
    heartbeat(path, true);
    Ok(format!("wrote {} bytes to {path}", content.len()))
}

fn remember(note: &str) -> Result<String, String> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(MEMORY_FILE)
        .map_err(|e| format!("{MEMORY_FILE}: {e}"))?;
    writeln!(file, "- {}", note.trim()).map_err(|e| format!("{MEMORY_FILE}: {e}"))?;
    Ok("noted".into())
}

pub fn ysws() -> Result<String, String> {
    let catalog: Value = ureq::get(YSWS_URL)
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let today = today();
    let open: Vec<String> = catalog
        .as_object()
        .into_iter()
        .flatten()
        // drafts and recently ended programs still say "active" sometimes
        .filter(|(section, _)| !matches!(section.as_str(), "drafts" | "recentlyEnded"))
        .filter_map(|(_, programs)| programs.as_array())
        .flatten()
        .filter(|p| p["status"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("active")))
        .filter(|p| !expired(p["deadline"].as_str(), today))
        .map(|p| {
            let field = |key: &str| p[key].as_str().unwrap_or_default().to_string();
            let deadline = p["deadline"].as_str().unwrap_or("none");
            format!("- {} (deadline: {deadline}) {}: {}", field("name"), field("website"), field("description"))
        })
        .collect();
    if open.is_empty() {
        return Ok("the catalog lists no open YSWS programs right now".into());
    }
    Ok(clip(open.join("\n")))
}

// the catalog's dates are typed by hand ("2026-7-25", "2026-09", "Ended October 31st"), so read
// any year-month[-day] loosely and keep anything else for the model to judge
fn expired(deadline: Option<&str>, today: (i64, i64, i64)) -> bool {
    let Some(date) = deadline.and_then(|d| d.split('T').next()) else { return false };
    let nums: Vec<i64> = date.split('-').map_while(|n| n.trim().parse().ok()).collect();
    match nums[..] {
        [y, m] => (y, m, 31) < today, // month only: open until it ends
        [y, m, d, ..] => (y, m, d) < today,
        _ => false,
    }
}

pub fn heartbeat(path: &str, write: bool) {
    if cfg!(test) {
        return; // tests shouldn't log fake coding time
    }
    // shortcut: assumes the cli lives where Hackatime's setup script puts it on Mac/Linux
    let cli = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join(".wakatime").join("wakatime-cli"));
    let Some(cli) = cli.filter(|c| c.exists()) else { return };
    let entity = fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let mut cmd = Command::new(cli);
    cmd.arg("--entity")
        .arg(entity)
        .args(["--plugin", concat!("orpheagent/", env!("CARGO_PKG_VERSION"))])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if write {
        cmd.arg("--write");
    }
    // fire and forget: a slow Hackatime server must never stall the agent, and no
    // tracking is better than a crash
    if let Ok(mut child) = cmd.spawn() {
        thread::spawn(move || child.wait());
    }
}

pub fn clip(text: String) -> String {
    match text.char_indices().nth(MAX_OUTPUT) {
        Some((cut, _)) => format!("{}\n...[cut {} more bytes]", &text[..cut], text.len() - cut),
        None => text,
    }
}

pub fn today() -> (i64, i64, i64) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    civil(secs as i64 / 86_400)
}

// Howard Hinnant's days-to-date, so one date doesn't cost us a chrono dependency
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn civil_knows_leap_days_and_today() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(11_016), (2000, 2, 29));
        assert_eq!(civil(20_804), (2026, 12, 17));
    }

    #[test]
    fn expired_reads_hand_typed_dates() {
        let today = (2026, 12, 17);
        assert!(expired(Some("2026-11-22T23:59:59.000Z"), today));
        assert!(!expired(Some("2026-12-17T23:59:59Z"), today)); // last day still counts
        assert!(!expired(Some("2027-1-5"), today));
        assert!(expired(Some("2026-7-25"), today));
        assert!(expired(Some("2026-11"), today));
        assert!(!expired(Some("2026-12"), today)); // still December
        assert!(!expired(Some("Ended October 31st"), today));
        assert!(!expired(Some(""), today));
        assert!(!expired(None, today));
    }

    #[test]
    fn write_then_read_round_trips_through_new_folders() {
        let dir = env::temp_dir().join(format!("orpheagent-test-{}", std::process::id()));
        let path = dir.join("deep/nest/hi.txt");
        let path = path.to_str().unwrap();
        let wrote = run_tool("write_file", &json!({"path": path, "content": "rawr"}));
        assert_eq!(wrote, format!("wrote 4 bytes to {path}"));
        assert_eq!(run_tool("read_file", &json!({"path": path})), "rawr");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unknown_tools_and_missing_files_come_back_as_errors() {
        assert_eq!(run_tool("teleport", &json!({})), "error: no tool called teleport");
        assert!(run_tool("read_file", &json!({"path": "/nope/never.txt"})).starts_with("error: /nope/never.txt:"));
    }

    #[test]
    fn peek_finds_the_interesting_bit() {
        assert_eq!(peek(&json!({"command": "cargo test\nmore"})), "cargo test");
        assert_eq!(peek(&json!({"file_path": "src/main.rs", "content": "..."})), "src/main.rs");
        assert_eq!(peek(&json!({})), "");
    }

    #[test]
    #[ignore = "hits the network; run with cargo test -- --ignored"]
    fn ysws_catalog_still_parses() {
        let listing = ysws().unwrap();
        assert!(listing.starts_with("- ") || listing.starts_with("the catalog lists no"), "{listing}");
    }

    #[test]
    fn clip_cuts_long_output_on_a_char_boundary() {
        let accents = "é".repeat(MAX_OUTPUT + 3); // two bytes each, so a byte cut would panic
        let cut = clip(accents);
        assert!(cut.starts_with(&"é".repeat(MAX_OUTPUT)));
        assert!(cut.ends_with("...[cut 6 more bytes]"));
        assert_eq!(clip("short".into()), "short");
    }
}
