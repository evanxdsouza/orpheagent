//! Agent Skills: folders holding a SKILL.md with `name` and `description` frontmatter. Only the
//! frontmatter is read here; the model reads the rest itself when a skill fits the task.

use crate::config;
use std::env;
use std::fs;
use std::path::PathBuf;

pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
}

/// Where skills live, project folders first so a project skill wins over a user one of the same
/// name. The .claude and .agents folders are there so skills people made for Claude Code or Codex
/// just work.
pub fn dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = [".orpheagent/skills", ".claude/skills", ".agents/skills"].map(PathBuf::from).into();
    if let Some(home) = config::path().ok().and_then(|p| p.parent().map(|d| d.join("skills"))) {
        dirs.push(home);
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")).map(PathBuf::from) {
        dirs.push(home.join(".claude").join("skills"));
        dirs.push(home.join(".agents").join("skills"));
    }
    dirs
}

/// Every skill in `dirs`, first name wins, plus a gripe for each SKILL.md that wouldn't parse.
pub fn find(dirs: &[PathBuf]) -> (Vec<Skill>, Vec<String>) {
    let mut skills: Vec<Skill> = vec![];
    let mut gripes = vec![];
    for dir in dirs {
        // no folder just means no skills there
        let Ok(entries) = fs::read_dir(dir) else { continue };
        let mut paths: Vec<PathBuf> =
            entries.filter_map(|e| Some(e.ok()?.path().join("SKILL.md"))).filter(|p| p.is_file()).collect();
        paths.sort();
        for path in paths {
            match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| frontmatter(&text)) {
                Ok((name, description)) if !skills.iter().any(|s| s.name == name) => {
                    skills.push(Skill { name, description, path })
                }
                Ok(_) => {} // shadowed by an earlier folder
                Err(why) => gripes.push(format!("skipping skill {}: {why}", path.display())),
            }
        }
    }
    (skills, gripes)
}

/// The system prompt section that tells the model what skills it has.
pub fn listing(skills: &[Skill]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let lines: Vec<String> =
        skills.iter().map(|s| format!("- {}: {} ({})", s.name, s.description, s.path.display())).collect();
    format!(
        "## Your skills\nWhen one of these fits the task, read its SKILL.md first and follow it. It may point \
         to more files in its folder.\n{}\n\n",
        lines.join("\n")
    )
}

// shortcut: reads top-level `key: value` lines and indented continuations (`description: >`), not
// full YAML; good enough for name and description, swap in a parser if skills need more
fn frontmatter(text: &str) -> Result<(String, String), String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Err("it should start with a --- frontmatter line".into());
    }
    let (mut name, mut description) = (String::new(), String::new());
    let mut key = "";
    for line in lines {
        if line.trim_end() == "---" {
            if name.is_empty() || description.is_empty() {
                return Err("its frontmatter needs both a name and a description".into());
            }
            return Ok((name, description));
        }
        let value = if line.starts_with([' ', '\t']) {
            line.trim()
        } else if let Some((k, v)) = line.split_once(':') {
            key = k.trim();
            v.trim()
        } else {
            key = "";
            continue;
        };
        let field = match key {
            "name" => &mut name,
            "description" => &mut description,
            _ => continue,
        };
        let value = value.trim_matches(['"', '\'']);
        if matches!(value, ">" | "|" | ">-" | "|-" | "") {
            continue; // the text is on the indented lines below
        }
        if !field.is_empty() {
            field.push(' ');
        }
        field.push_str(value);
    }
    Err("its frontmatter never ends (no closing ---)".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn frontmatter_reads_plain_quoted_and_folded_values() {
        let plain = "---\nname: hack-club\ndescription: Hack Club know-how: YSWS and more\n---\n# body";
        assert_eq!(frontmatter(plain).unwrap(), ("hack-club".into(), "Hack Club know-how: YSWS and more".into()));

        let fancy = "---\r\nname: \"deslop\"\r\nmetadata:\r\n  name: not-me\r\ndescription: >\r\n  Clean up\r\n  \
                     AI code.\r\nlicense: MIT\r\n---\r\n";
        assert_eq!(frontmatter(fancy).unwrap(), ("deslop".into(), "Clean up AI code.".into()));
    }

    #[test]
    fn frontmatter_says_what_is_broken() {
        assert!(frontmatter("# just markdown").unwrap_err().contains("start with"));
        assert!(frontmatter("---\nname: x\n---\n").unwrap_err().contains("description"));
        assert!(frontmatter("---\nname: x\ndescription: y\n").unwrap_err().contains("never ends"));
    }

    fn skill(dir: &Path, folder: &str, text: &str) {
        fs::create_dir_all(dir.join(folder)).unwrap();
        fs::write(dir.join(folder).join("SKILL.md"), text).unwrap();
    }

    #[test]
    fn project_skills_shadow_user_ones_and_broken_ones_are_skipped() {
        let root = env::temp_dir().join(format!("orpheagent-skills-{}", std::process::id()));
        let (project, user) = (root.join("project"), root.join("user"));
        skill(&project, "lint", "---\nname: lint\ndescription: the project's lint\n---\n");
        skill(&project, "oops", "no frontmatter here");
        skill(&user, "lint", "---\nname: lint\ndescription: my usual lint\n---\n");
        skill(&user, "deploy", "---\nname: deploy\ndescription: ship it\n---\n");
        fs::create_dir_all(user.join("not-a-skill")).unwrap();

        let (skills, gripes) = find(&[root.join("missing"), project.clone(), user]);
        let found: Vec<(&str, &str)> = skills.iter().map(|s| (s.name.as_str(), s.description.as_str())).collect();
        assert_eq!(found, [("lint", "the project's lint"), ("deploy", "ship it")]);
        assert_eq!(skills[0].path, project.join("lint").join("SKILL.md"));
        assert_eq!(gripes.len(), 1);
        assert!(gripes[0].contains("oops") && gripes[0].contains("start with"), "{}", gripes[0]);
        assert!(listing(&skills).contains("- deploy: ship it ("));
        assert_eq!(listing(&[]), "");
        fs::remove_dir_all(root).unwrap();
    }
}
