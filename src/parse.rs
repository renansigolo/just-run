//! Readers for the task files that aren't JSON or TOML, and helpers for the
//! values found in them.

use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub name: String,
    pub desc: String,
    /// A command `run` adds under another name; listed separately in the help.
    pub shortcut: bool,
}

impl Task {
    pub fn new(name: impl Into<String>, desc: impl Into<String>) -> Self {
        Task {
            name: name.into(),
            desc: desc.into(),
            shortcut: false,
        }
    }
}

/// Lines split on \n or \r\n.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l))
}

/// Text after any leading '#' characters and one whitespace character.
fn after_hashes(s: &str) -> &str {
    let s = s.trim_start_matches('#');
    match s.chars().next() {
        Some(c) if c.is_whitespace() => &s[c.len_utf8()..],
        _ => s,
    }
}

// ---------- Makefile ----------

fn make_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | ' ' | '-')
}

/// A rule line "target another: deps  ## description" → (targets, description).
/// Not "VAR := x", "VAR = a:b", "x:: y" or recipe lines.
fn make_rule(line: &str) -> Option<(&str, Option<&str>)> {
    let first = line.chars().next()?;
    if !(first.is_ascii_alphanumeric() || first == '_') {
        return None;
    }
    let colon = line.find(':')?;
    let targets = line[..colon].trim_end();
    if !targets.chars().all(make_name_char) {
        return None;
    }
    let after = &line[colon + 1..];
    if after.starts_with([':', '=']) {
        return None;
    }
    match after.find(['#', '=']) {
        None => Some((targets, None)),
        Some(i) if after[i..].starts_with("##") => {
            Some((targets, Some(after[i + 2..].trim_start())))
        }
        Some(_) => None,
    }
}

pub fn parse_makefile(text: &str) -> Vec<Task> {
    let mut tasks = Vec::new();
    let mut seen = HashSet::new();
    let mut comment: Option<String> = None;
    for line in lines(text) {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            let c = after_hashes(trimmed).trim();
            if !c.is_empty() {
                comment = Some(c.to_string());
            }
            continue;
        }
        if let Some((targets, desc)) = make_rule(line) {
            let desc = desc
                .filter(|d| !d.is_empty())
                .or(comment.as_deref())
                .unwrap_or("")
                .trim();
            for name in targets.split_whitespace() {
                if name.starts_with('.') || name.contains('%') || !seen.insert(name.to_string()) {
                    continue;
                }
                tasks.push(Task::new(name, desc));
            }
        }
        comment = None;
    }
    tasks
}

// ---------- justfile ----------

/// A recipe line "@name args: deps" → (name, args with their leading space).
fn just_recipe(line: &str) -> Option<(&str, Option<&str>)> {
    let line = line.strip_prefix('@').unwrap_or(line);
    let first = line.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let end = line
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .unwrap_or(line.len());
    let (name, rest) = line.split_at(end);
    let (args, after) = if let Some(after) = rest.strip_prefix(':') {
        (None, after)
    } else if rest.starts_with(char::is_whitespace) {
        let colon = rest.find(':')?;
        (Some(&rest[..colon]), &rest[colon + 1..])
    } else {
        return None;
    };
    if after.starts_with('=') {
        return None;
    }
    Some((name, args))
}

pub fn parse_justfile(text: &str) -> Vec<Task> {
    let mut tasks = Vec::new();
    let mut comment: Option<String> = None;
    for line in lines(text) {
        if line.starts_with('#') && !line.starts_with("#!") {
            comment = Some(after_hashes(line).trim().to_string());
            continue;
        }
        if line.starts_with('[') {
            continue; // attributes like [private] keep the pending comment
        }
        if let Some((name, args)) = just_recipe(line) {
            if !matches!(name, "set" | "alias" | "export" | "import" | "mod")
                && !name.starts_with('_')
            {
                let desc = match (comment.as_deref(), args) {
                    (Some(c), _) if !c.is_empty() => c.to_string(),
                    (_, Some(a)) => format!("args:{a}"),
                    _ => String::new(),
                };
                tasks.push(Task::new(name, desc));
            }
        }
        comment = None;
    }
    tasks
}

// ---------- go.mod ----------

/// The tools a go.mod declares (Go 1.24+): "tool path" lines and "tool ( ... )"
/// blocks, as (name, package path). go tool accepts the full path; the name
/// is its last element, skipping a /vN suffix.
pub fn parse_go_tools(text: &str) -> Vec<(String, String)> {
    let mut tools: Vec<(String, String)> = Vec::new();
    let mut in_block = false;
    for raw in lines(text) {
        let line = raw.find("//").map_or(raw, |i| &raw[..i]).trim();
        if in_block && line == ")" {
            in_block = false;
            continue;
        }
        if line
            .strip_prefix("tool")
            .is_some_and(|r| r.trim_start() == "(")
        {
            in_block = true;
            continue;
        }
        let pkg = if in_block {
            line
        } else {
            match line.strip_prefix("tool") {
                Some(r)
                    if r.starts_with(char::is_whitespace)
                        && !r.trim().is_empty()
                        && !r.trim().contains(char::is_whitespace) =>
                {
                    r.trim()
                }
                _ => "",
            }
        };
        if pkg.is_empty() {
            continue;
        }
        let pkg = pkg.strip_prefix('"').unwrap_or(pkg);
        let pkg = pkg.strip_suffix('"').unwrap_or(pkg);
        let parts: Vec<&str> = pkg.split('/').collect();
        let last = parts[parts.len() - 1];
        let is_version = last.len() > 1
            && last.starts_with('v')
            && last[1..].chars().all(|c| c.is_ascii_digit());
        let name = if is_version && parts.len() > 1 {
            parts[parts.len() - 2]
        } else {
            last
        };
        if !tools.iter().any(|(n, _)| n == name) {
            tools.push((name.to_string(), pkg.to_string()));
        }
    }
    tools
}

// ---------- Python ----------

/// Whether a requirement ("pytest>=8", "pytest[cov]") is pytest itself, not
/// pytest-cov or pytest_mock.
pub fn is_pytest_requirement(req: &str) -> bool {
    let r = req.trim();
    let Some(head) = r.get(..6) else { return false };
    head.eq_ignore_ascii_case("pytest")
        && !r[6..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The task that installs a requirements file: requirements.txt → install,
/// requirements-dev.txt or dev-requirements.txt → install:dev.
pub fn install_task_name(file: &str) -> String {
    let stem = file.strip_suffix(".txt").unwrap_or(file);
    let extra = stem.replacen("requirements", "", 1);
    let extra = extra.trim_matches(['-', '_', '.']);
    if extra.is_empty() {
        "install".into()
    } else {
        format!("install:{extra}")
    }
}

/// A TOML scalar as text: strings as they are, numbers, booleans and dates
/// as written.
pub fn toml_text(v: &toml::Value) -> Option<String> {
    match v {
        toml::Value::String(s) => Some(s.clone()),
        toml::Value::Array(_) | toml::Value::Table(_) => None,
        other => Some(other.to_string()),
    }
}

/// A one-line description of a Poe, PDM or Hatch task, whichever form it takes.
pub fn task_desc(t: &toml::Value) -> String {
    match t {
        toml::Value::Array(items) => items.iter().map(task_desc).collect::<Vec<_>>().join(", "),
        toml::Value::Table(tbl) => {
            if let Some(toml::Value::String(help)) = tbl.get("help") {
                return help.clone();
            }
            for k in ["cmd", "shell", "script", "call", "expr", "ref", "reference"] {
                match tbl.get(k) {
                    Some(toml::Value::Array(a)) => {
                        return a
                            .iter()
                            .map(|w| toml_text(w).unwrap_or_default())
                            .collect::<Vec<_>>()
                            .join(" ");
                    }
                    Some(v) => {
                        if let Some(s) = toml_text(v) {
                            return s;
                        }
                    }
                    None => {}
                }
            }
            for k in ["composite", "sequence", "parallel"] {
                if let Some(v) = tbl.get(k) {
                    return task_desc(v);
                }
            }
            String::new()
        }
        other => toml_text(other).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(tasks: &[Task]) -> Vec<&str> {
        tasks.iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn makefile_targets_and_descriptions() {
        let text = "\
VERSION := 1.0
CC = gcc:x
.PHONY: build test
# Compile the release bundle
build: deps ## Build it
\tgo build
# Run the tests
test:
\tgo test
lint fmt: ; @echo
%.o: %.c
out/app.o: main.c
x:: y
y: FOO = bar
";
        let tasks = parse_makefile(text);
        assert_eq!(names(&tasks), ["build", "test", "lint", "fmt", "out/app.o"]);
        assert_eq!(tasks[0].desc, "Build it");
        assert_eq!(tasks[1].desc, "Run the tests");
        assert_eq!(tasks[2].desc, "");
    }

    #[test]
    fn makefile_comment_survives_blank_comment() {
        let tasks = parse_makefile("# Deploy it\n#\ndeploy:\n");
        assert_eq!(tasks[0].desc, "Deploy it");
    }

    #[test]
    fn justfile_recipes() {
        let text = "\
set shell := [\"bash\", \"-c\"]
alias b := build
version := \"1\"
# Build the app
[private]
build:
  cargo build
_hidden:
@serve port=\"8080\":
deploy target: build
#
plain:
";
        let tasks = parse_justfile(text);
        assert_eq!(names(&tasks), ["build", "serve", "deploy", "plain"]);
        assert_eq!(tasks[0].desc, "Build the app");
        assert_eq!(tasks[1].desc, "args: port=\"8080\"");
        assert_eq!(tasks[2].desc, "args: target");
        assert_eq!(tasks[3].desc, "");
    }

    #[test]
    fn go_tools() {
        let text = "module x\n\ntool golang.org/x/tools/cmd/stringer\ntool (\n\tgithub.com/a/b/v2 // comment\n\t\"example.com/c\"\n)\n";
        assert_eq!(
            parse_go_tools(text),
            [
                (
                    "stringer".to_string(),
                    "golang.org/x/tools/cmd/stringer".to_string()
                ),
                ("b".to_string(), "github.com/a/b/v2".to_string()),
                ("c".to_string(), "example.com/c".to_string()),
            ]
        );
    }

    #[test]
    fn pytest_requirements() {
        assert!(is_pytest_requirement("pytest"));
        assert!(is_pytest_requirement(" PyTest>=8 "));
        assert!(is_pytest_requirement("pytest[cov]"));
        assert!(!is_pytest_requirement("pytest-cov"));
        assert!(!is_pytest_requirement("pytest_mock"));
        assert!(!is_pytest_requirement("pytes"));
    }

    #[test]
    fn install_task_names() {
        assert_eq!(install_task_name("requirements.txt"), "install");
        assert_eq!(install_task_name("requirements-dev.txt"), "install:dev");
        assert_eq!(install_task_name("dev-requirements.txt"), "install:dev");
        assert_eq!(
            install_task_name("requirements_test.in.txt"),
            "install:test.in"
        );
    }

    #[test]
    fn poe_task_descriptions() {
        let t: toml::Table = toml::from_str(
            r#"
a = "pytest -x"
b = { cmd = ["ruff", "check"] }
c = { shell = "echo hi", help = "Say hi" }
d = { sequence = ["a", { ref = "b" }] }
"#,
        )
        .unwrap();
        assert_eq!(task_desc(&t["a"]), "pytest -x");
        assert_eq!(task_desc(&t["b"]), "ruff check");
        assert_eq!(task_desc(&t["c"]), "Say hi");
        assert_eq!(task_desc(&t["d"]), "a, b");
    }
}
