//! Task sources: the files `run` looks for and how to run their tasks.
//!
//! Each source gives the files it looks for and a loader that returns a
//! [`Source`]: its tasks, how to run one, and how to run the tool itself with
//! other arguments (for commands that aren't tasks). Sources with `fallback`
//! get those commands without a prefix. Commands run in the folder of the
//! task file, or with `in_cwd` in the current folder, for tools that find
//! their project file themselves (so `go test` in a subpackage tests that
//! package).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value as Json;
use toml::{Table, Value as Toml};

use crate::parse::{self, Task};
use crate::style::home_dir;

/// A command to run: program and arguments.
pub type Cmd = (String, Vec<String>);

type RunFn = Box<dyn Fn(&str, &[String]) -> Cmd>;
type CliFn = Box<dyn Fn(&[String]) -> Cmd>;

pub struct Source {
    pub id: &'static str,
    pub dir: PathBuf,
    pub label: String,
    pub tasks: Vec<Task>,
    run: RunFn,
    cli: CliFn,
    cli_name: Option<String>,
    pub fallback: bool,
    pub in_cwd: bool,
}

impl Source {
    fn new(
        label: impl Into<String>,
        tasks: Vec<Task>,
        run: impl Fn(&str, &[String]) -> Cmd + 'static,
        cli: impl Fn(&[String]) -> Cmd + 'static,
    ) -> Self {
        Source {
            id: "",
            dir: PathBuf::new(),
            label: label.into(),
            tasks,
            run: Box::new(run),
            cli: Box::new(cli),
            cli_name: None,
            fallback: false,
            in_cwd: false,
        }
    }
    fn fallback(mut self) -> Self {
        self.fallback = true;
        self
    }
    fn in_cwd(mut self) -> Self {
        self.in_cwd = true;
        self
    }
    fn cli_name(mut self, name: impl Into<String>) -> Self {
        self.cli_name = Some(name.into());
        self
    }

    /// The command that runs one of this source's tasks.
    pub fn run(&self, task: &str, args: &[String]) -> Cmd {
        (self.run)(task, args)
    }
    /// The command that runs this source's tool with other arguments.
    pub fn cli(&self, args: &[String]) -> Cmd {
        (self.cli)(args)
    }
    /// The tool that commands which aren't tasks go to.
    pub fn tool_name(&self) -> String {
        self.cli_name.clone().unwrap_or_else(|| self.cli(&[]).0)
    }
}

pub struct SourceDef {
    pub id: &'static str,
    pub files: &'static [&'static str],
    /// Finds the file when its name isn't fixed.
    find: Option<fn(&Path) -> Option<String>>,
    load: fn(&Path, &Path) -> Option<Source>,
}

/// In the order they win when two have a task with the same name. Cargo, Go,
/// Maven and Gradle come last, so tasks a project defines in its other files
/// win over their built-in commands.
pub const SOURCES: &[SourceDef] = &[
    SourceDef {
        id: "npm",
        files: &["package.json"],
        find: None,
        load: load_npm,
    },
    SourceDef {
        id: "make",
        files: &["GNUmakefile", "Makefile", "makefile"],
        find: None,
        load: load_make,
    },
    SourceDef {
        id: "just",
        files: &["justfile", "Justfile", ".justfile"],
        find: None,
        load: load_just,
    },
    SourceDef {
        id: "deno",
        files: &["deno.json"],
        find: None,
        load: load_deno,
    },
    SourceDef {
        id: "composer",
        files: &["composer.json"],
        find: None,
        load: load_composer,
    },
    SourceDef {
        id: "python",
        files: &["pyproject.toml"],
        find: None,
        load: load_python,
    },
    SourceDef {
        id: "pip",
        files: &["*requirements*.txt"],
        find: Some(|dir| requirements_files(dir).into_iter().next()),
        load: load_pip,
    },
    SourceDef {
        id: "cargo",
        files: &["Cargo.toml"],
        find: None,
        load: load_cargo,
    },
    SourceDef {
        id: "go",
        files: &["go.mod"],
        find: None,
        load: load_go,
    },
    SourceDef {
        id: "maven",
        files: &["pom.xml"],
        find: None,
        load: load_maven,
    },
    SourceDef {
        id: "gradle",
        files: &[
            "build.gradle.kts",
            "build.gradle",
            "settings.gradle.kts",
            "settings.gradle",
        ],
        find: None,
        load: load_gradle,
    },
];

/// The nearest folder (start, then its parents) with at least one task file,
/// and its sources. With none anywhere, `start` and no sources.
pub fn discover(start: &Path) -> (PathBuf, Vec<Source>) {
    for dir in start.ancestors() {
        let mut found = Vec::new();
        for def in SOURCES {
            let name = match def.find {
                Some(find) => find(dir),
                None => def
                    .files
                    .iter()
                    .find(|f| dir.join(f).exists())
                    .map(|f| f.to_string()),
            };
            let Some(name) = name else { continue };
            let Some(mut src) = (def.load)(dir, &dir.join(name)) else {
                continue;
            };
            // A tool that takes other commands counts even before it has any tasks.
            if !src.tasks.is_empty() || src.fallback {
                src.id = def.id;
                src.dir = dir.to_path_buf();
                found.push(src);
            }
        }
        if !found.is_empty() {
            return (dir.to_path_buf(), found);
        }
    }
    (start.to_path_buf(), Vec::new())
}

// ---------- helpers ----------

fn read_text(file: &Path) -> Option<String> {
    fs::read(file)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn read_json(file: &Path) -> Option<Json> {
    serde_json::from_str(&read_text(file)?).ok()
}

fn read_toml(text: &str) -> Table {
    toml::from_str(text).unwrap_or_default()
}

fn truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Json::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// A JSON value as text: strings as they are, anything else as JSON.
fn json_text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// A value inside TOML tables, by key path.
fn toml_get<'a>(table: &'a Table, keys: &[&str]) -> Option<&'a Toml> {
    let (first, rest) = keys.split_first()?;
    let mut v = table.get(*first)?;
    for k in rest {
        v = v.as_table()?.get(*k)?;
    }
    Some(v)
}

fn toml_table<'a>(table: &'a Table, keys: &[&str]) -> Option<&'a Table> {
    toml_get(table, keys)?.as_table()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn with_args(mut pre: Vec<String>, args: &[String]) -> Vec<String> {
    pre.extend_from_slice(args);
    pre
}

fn basename(file: &Path) -> String {
    file.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The first lockfile found in `dir` or a parent folder, as the tool it belongs to.
fn find_lock(dir: &Path, locks: &[(&str, &'static str)]) -> Option<&'static str> {
    dir.ancestors().find_map(|d| {
        locks
            .iter()
            .find(|(f, _)| d.join(f).exists())
            .map(|(_, pm)| *pm)
    })
}

// ---------- npm ----------

/// The `packageManager` field, else the lockfile (also in parent folders, so
/// packages inside a monorepo use the root's lockfile), else npm.
fn detect_package_manager(dir: &Path, pkg: &Json) -> String {
    if let Some(Json::String(spec)) = pkg.get("packageManager") {
        let pm = spec.split('@').next().unwrap_or("");
        if matches!(pm, "npm" | "pnpm" | "yarn" | "bun") {
            return pm.into();
        }
    }
    let locks = [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lockb", "bun"),
        ("bun.lock", "bun"),
        ("package-lock.json", "npm"),
    ];
    find_lock(dir, &locks).unwrap_or("npm").into()
}

fn load_npm(dir: &Path, file: &Path) -> Option<Source> {
    let pkg = read_json(file)?;
    let scripts = pkg.get("scripts").filter(|s| truthy(s))?;
    let pm = detect_package_manager(dir, &pkg);
    let tasks = scripts
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(name, cmd)| Task::new(name, json_text(cmd)))
                .collect()
        })
        .unwrap_or_default();
    let (pm_run, pm_cli) = (pm.clone(), pm.clone());
    Some(
        Source::new(
            format!("package.json ({pm})"),
            tasks,
            move |t, args| {
                let mut a = strings(&["run", t]);
                if pm_run == "npm" && !args.is_empty() {
                    a.push("--".into());
                }
                (pm_run.clone(), with_args(a, args))
            },
            move |args| (pm_cli.clone(), args.to_vec()),
        )
        .fallback(),
    )
}

// ---------- make, just ----------

fn load_make(_dir: &Path, file: &Path) -> Option<Source> {
    let text = read_text(file)?;
    let (f1, f2) = (basename(file), basename(file));
    Some(Source::new(
        basename(file),
        parse::parse_makefile(&text),
        move |t, args| ("make".into(), with_args(strings(&["-f", &f1, t]), args)),
        move |args| ("make".into(), with_args(strings(&["-f", &f2]), args)),
    ))
}

fn load_just(_dir: &Path, file: &Path) -> Option<Source> {
    let text = read_text(file)?;
    let (f1, f2) = (basename(file), basename(file));
    Some(Source::new(
        basename(file),
        parse::parse_justfile(&text),
        move |t, args| {
            (
                "just".into(),
                with_args(strings(&["--justfile", &f1, t]), args),
            )
        },
        move |args| {
            (
                "just".into(),
                with_args(strings(&["--justfile", &f2]), args),
            )
        },
    ))
}

// ---------- deno, composer ----------

fn load_deno(_dir: &Path, file: &Path) -> Option<Source> {
    let cfg = read_json(file)?;
    let tasks = cfg.get("tasks").filter(|t| truthy(t))?;
    let tasks = tasks
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(name, v)| {
                    let desc = match v {
                        Json::String(s) => s.clone(),
                        _ => ["description", "command"]
                            .iter()
                            .filter_map(|k| v.get(k).filter(|d| truthy(d)))
                            .map(json_text)
                            .next()
                            .unwrap_or_default(),
                    };
                    Task::new(name, desc)
                })
                .collect()
        })
        .unwrap_or_default();
    Some(
        Source::new(
            "deno.json",
            tasks,
            |t, args| ("deno".into(), with_args(strings(&["task", t]), args)),
            |args| ("deno".into(), args.to_vec()),
        )
        .fallback(),
    )
}

fn load_composer(_dir: &Path, file: &Path) -> Option<Source> {
    let cfg = read_json(file)?;
    let scripts = cfg.get("scripts").filter(|s| truthy(s))?;
    let descs = cfg.get("scripts-descriptions");
    let tasks = scripts
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(name, v)| {
                    let desc = descs
                        .and_then(|d| d.get(name))
                        .filter(|d| truthy(d))
                        .map(json_text)
                        .unwrap_or_else(|| match v {
                            Json::Array(cmds) => {
                                cmds.iter().map(json_text).collect::<Vec<_>>().join(" && ")
                            }
                            other => json_text(other),
                        });
                    Task::new(name, desc)
                })
                .collect()
        })
        .unwrap_or_default();
    Some(
        Source::new(
            "composer.json",
            tasks,
            |t, args| {
                let mut a = strings(&["run-script", t]);
                if !args.is_empty() {
                    a.push("--".into());
                }
                ("composer".into(), with_args(a, args))
            },
            |args| ("composer".into(), args.to_vec()),
        )
        .fallback(),
    )
}

// ---------- Python ----------

/// Which tool manages a Python project: its lockfile (also in parent folders,
/// for workspaces), else a [tool.*] section in pyproject.toml, else uv.
fn detect_python_manager(dir: &Path, py: &Table) -> &'static str {
    let locks = [
        ("uv.lock", "uv"),
        ("poetry.lock", "poetry"),
        ("pdm.lock", "pdm"),
    ];
    if let Some(pm) = find_lock(dir, &locks) {
        return pm;
    }
    if toml_get(py, &["tool", "poetry"]).is_some() {
        "poetry"
    } else if toml_get(py, &["tool", "pdm"]).is_some() {
        "pdm"
    } else if toml_get(py, &["tool", "hatch", "envs"]).is_some() {
        "hatch"
    } else {
        "uv"
    }
}

fn collect_strings(v: &Toml, out: &mut Vec<String>) {
    match v {
        Toml::String(s) => out.push(s.clone()),
        Toml::Array(items) => items.iter().for_each(|i| collect_strings(i, out)),
        _ => {}
    }
}

/// Whether a Python project runs its tests with pytest. `extra`: more
/// requirement lines to check, e.g. from requirements files.
fn uses_pytest(dir: &Path, py: &Table, extra: &[String]) -> bool {
    if toml_get(py, &["tool", "pytest"]).is_some() {
        return true;
    }
    if ["pytest.ini", "conftest.py", "tests/conftest.py"]
        .iter()
        .any(|f| dir.join(f).exists())
    {
        return true;
    }
    let mut deps: Vec<String> = extra.to_vec();
    if let Some(v) = toml_get(py, &["project", "dependencies"]) {
        collect_strings(v, &mut deps);
    }
    for keys in [
        &["project", "optional-dependencies"][..],
        &["dependency-groups"],
    ] {
        for v in toml_table(py, keys).into_iter().flat_map(|t| t.values()) {
            collect_strings(v, &mut deps);
        }
    }
    for keys in [
        &["tool", "poetry", "dependencies"][..],
        &["tool", "poetry", "dev-dependencies"],
    ] {
        deps.extend(
            toml_table(py, keys)
                .into_iter()
                .flat_map(|t| t.keys().cloned()),
        );
    }
    for group in toml_table(py, &["tool", "poetry", "group"])
        .into_iter()
        .flat_map(|t| t.values())
    {
        if let Some(d) = group.get("dependencies").and_then(Toml::as_table) {
            deps.extend(d.keys().cloned());
        }
    }
    deps.iter().any(|d| parse::is_pytest_requirement(d))
}

/// Tasks with the command that runs each one, in the order they were added.
#[derive(Default)]
struct TaskList {
    tasks: Vec<Task>,
    argv: Vec<(String, Vec<String>)>,
}

impl TaskList {
    /// Adds a task unless one with the name exists.
    fn add(&mut self, name: &str, desc: impl Into<String>, argv: Vec<String>) {
        if self.argv.iter().any(|(n, _)| n == name) {
            return;
        }
        self.argv.push((name.to_string(), argv));
        self.tasks.push(Task::new(name, desc));
    }
    /// Adds shortcuts for `tool`'s commands, except those whose name is taken.
    fn add_shortcuts(&mut self, tool: &str, shortcuts: &[(&str, &str, &[&str])]) {
        let first = self.tasks.len();
        for (name, desc, args) in shortcuts {
            let desc = format!("{desc} ({tool} {})", args.join(" "));
            self.add(name, desc, strings(args));
        }
        for task in &mut self.tasks[first..] {
            task.shortcut = true;
        }
    }
    fn into_parts(self) -> (Vec<Task>, impl Fn(&str) -> Vec<String>) {
        let argv = self.argv;
        (self.tasks, move |t: &str| {
            argv.iter()
                .find(|(n, _)| n == t)
                .map(|(_, a)| a.clone())
                .unwrap_or_default()
        })
    }
}

fn load_python(dir: &Path, file: &Path) -> Option<Source> {
    let py = read_toml(&read_text(file)?);
    let pm = detect_python_manager(dir, &py);
    let exec = |more: &[&str]| -> Vec<String> {
        let mut v = strings(&[pm, "run"]);
        v.extend(strings(more));
        v
    };
    let mut list = TaskList::default();
    let mut add = |name: &str, desc: String, argv: Vec<String>| {
        if !name.starts_with('_') {
            list.add(name, desc, argv);
        }
    };
    let empty = Table::new();
    // Poe the Poet runs inside the project's environment, through its tool.
    for (name, t) in toml_table(&py, &["tool", "poe", "tasks"]).unwrap_or(&empty) {
        add(name, parse::task_desc(t), exec(&["poe", name]));
    }
    for (name, t) in toml_table(&py, &["tool", "pdm", "scripts"]).unwrap_or(&empty) {
        add(name, parse::task_desc(t), strings(&["pdm", "run", name]));
    }
    for (env, cfg) in toml_table(&py, &["tool", "hatch", "envs"]).unwrap_or(&empty) {
        let scripts = cfg
            .get("scripts")
            .and_then(Toml::as_table)
            .unwrap_or(&empty);
        for (name, t) in scripts {
            let full = if env == "default" {
                name.clone()
            } else {
                format!("{env}:{name}")
            };
            add(
                &full,
                parse::task_desc(t),
                strings(&["hatch", "run", &full]),
            );
        }
    }
    // [project.scripts] wins over [tool.poetry.scripts] for the same name.
    let mut entry_points = toml_table(&py, &["tool", "poetry", "scripts"])
        .cloned()
        .unwrap_or_default();
    for (k, v) in toml_table(&py, &["project", "scripts"]).unwrap_or(&empty) {
        entry_points.insert(k.clone(), v.clone());
    }
    for (name, target) in &entry_points {
        add(
            name,
            format!("entry point: {}", parse::task_desc(target)),
            exec(&[name]),
        );
    }
    if uses_pytest(dir, &py, &[]) {
        add("test", "Run the tests (pytest)".into(), exec(&["pytest"]));
    }
    let (tasks, argv) = list.into_parts();
    Some(
        Source::new(
            format!("pyproject.toml ({pm})"),
            tasks,
            move |t, args| {
                let mut a = argv(t);
                let cmd = if a.is_empty() {
                    String::new()
                } else {
                    a.remove(0)
                };
                (cmd, with_args(a, args))
            },
            move |args| (pm.to_string(), args.to_vec()),
        )
        .fallback()
        .in_cwd(),
    )
}

/// Requirements files in a folder: any *.txt whose name contains
/// "requirements" (requirements.txt, requirements-dev.txt,
/// dev-requirements.txt...), with requirements.txt first.
fn requirements_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("requirements") && n.ends_with(".txt") && dir.join(n).is_file())
        .collect();
    names.sort_by(|a, b| {
        (b == "requirements.txt")
            .cmp(&(a == "requirements.txt"))
            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
            .then_with(|| a.cmp(b))
    });
    names
}

/// The project's virtualenv Python (.venv, then venv), or the one on the
/// PATH, and where it came from.
fn venv_python(dir: &Path) -> (String, String) {
    let bin = if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    };
    for venv in [".venv", "venv"] {
        let python = dir.join(venv).join(bin);
        if python.exists() {
            return (python.to_string_lossy().into_owned(), venv.into());
        }
    }
    let python = if cfg!(windows) { "python" } else { "python3" };
    (python.into(), format!("no .venv, {python} from PATH"))
}

/// The Python that runs scripts in a project.
pub fn venv_python_for(dir: &Path) -> String {
    venv_python(dir).0
}

/// A Python project without a pyproject.toml, just requirements files.
fn load_pip(dir: &Path, _file: &Path) -> Option<Source> {
    if dir.join("pyproject.toml").exists() {
        return None;
    }
    let files = requirements_files(dir);
    let (python, where_) = venv_python(dir);
    let mut list = TaskList::default();
    let mut deps = Vec::new();
    for file in &files {
        let name = parse::install_task_name(file);
        if list.argv.iter().any(|(n, _)| *n == name) {
            continue;
        }
        list.add(
            &name,
            format!("pip install -r {file}"),
            strings(&["-m", "pip", "install", "-r", file]),
        );
        let text = read_text(&dir.join(file)).unwrap_or_default();
        deps.extend(
            text.lines()
                .map(|l| l.split('#').next().unwrap_or("").trim().to_string()),
        );
    }
    if uses_pytest(dir, &Table::new(), &deps) {
        list.add("test", "Run the tests (pytest)", strings(&["-m", "pytest"]));
    }
    let (tasks, argv) = list.into_parts();
    let (py_run, py_cli) = (python.clone(), python);
    Some(
        Source::new(
            format!("{} ({where_})", files.join(", ")),
            tasks,
            move |t, args| (py_run.clone(), with_args(argv(t), args)),
            move |args| (py_cli.clone(), with_args(strings(&["-m", "pip"]), args)),
        )
        .cli_name("pip")
        .fallback(),
    )
}

// ---------- cargo ----------

const CARGO_COMMANDS: &[(&str, &str)] = &[
    ("build", "Compile the package"),
    ("check", "Check for errors without building"),
    ("test", "Run the tests"),
    ("run", "Run a binary or example"),
    ("bench", "Run the benchmarks"),
    ("doc", "Build the documentation"),
    ("fmt", "Format the code (rustfmt)"),
    ("clippy", "Lint the code (clippy)"),
    ("clean", "Remove build artifacts"),
    ("update", "Update dependencies in Cargo.lock"),
];

/// Tasks that run a cargo command under another name. A cargo alias with the
/// same name wins, since cargo would run that.
const CARGO_SHORTCUTS: &[(&str, &str, &[&str])] = &[
    ("lint", "Lint the code", &["clippy"]),
    (
        "fix",
        "Automatically fix the codebase",
        &["clippy", "--fix"],
    ),
    (
        "release",
        "Build with optimizations",
        &["build", "--release"],
    ),
];

/// Cargo reads .cargo/config.toml (or the older .cargo/config) in the folder
/// it runs in and every parent, then in $CARGO_HOME. The closest definition wins.
fn cargo_aliases(dir: &Path) -> Vec<(String, String)> {
    let mut dirs: Vec<PathBuf> = dir.ancestors().map(|d| d.join(".cargo")).collect();
    match std::env::var_os("CARGO_HOME").filter(|h| !h.is_empty()) {
        Some(home) => dirs.push(std::path::absolute(PathBuf::from(home)).unwrap_or_default()),
        None => dirs.extend(home_dir().map(|h| h.join(".cargo"))),
    }
    let mut seen_dirs: Vec<&PathBuf> = Vec::new();
    let mut aliases: Vec<(String, String)> = Vec::new();
    for d in &dirs {
        if seen_dirs.contains(&d) {
            continue;
        }
        seen_dirs.push(d);
        let Some(text) = read_text(&d.join("config.toml")).or_else(|| read_text(&d.join("config")))
        else {
            continue;
        };
        let cfg = read_toml(&text);
        // [alias] or alias.name = "cmd" | ["cmd", "arg"]
        for (name, cmd) in toml_table(&cfg, &["alias"]).into_iter().flatten() {
            let words: Vec<String> = match cmd {
                Toml::Array(items) => items.iter().filter_map(parse::toml_text).collect(),
                other => parse::toml_text(other).into_iter().collect(),
            };
            if !words.is_empty() && !aliases.iter().any(|(n, _)| n == name) {
                aliases.push((name.clone(), words.join(" ")));
            }
        }
    }
    aliases
}

fn load_cargo(dir: &Path, _file: &Path) -> Option<Source> {
    let mut list = TaskList::default();
    for (name, cmd) in cargo_aliases(dir) {
        if !CARGO_COMMANDS.iter().any(|(c, _)| *c == name) {
            list.add(&name, format!("alias: {cmd}"), vec![name.clone()]);
        }
    }
    for (name, desc) in CARGO_COMMANDS {
        list.add(name, *desc, strings(&[name]));
    }
    list.add_shortcuts("cargo", CARGO_SHORTCUTS);
    let (tasks, argv) = list.into_parts();
    Some(
        Source::new(
            "Cargo.toml",
            tasks,
            move |t, args| ("cargo".into(), with_args(argv(t), args)),
            |args| ("cargo".into(), args.to_vec()),
        )
        .fallback()
        .in_cwd(),
    )
}

// ---------- go ----------

const GO_COMMANDS: &[(&str, &str, &[&str])] = &[
    ("build", "Compile the packages", &["build"]),
    ("test", "Run the tests", &["test"]),
    ("run", "Compile and run a program", &["run"]),
    ("vet", "Report likely mistakes", &["vet"]),
    ("fmt", "Format the code", &["fmt"]),
    ("generate", "Run go:generate directives", &["generate"]),
    (
        "tidy",
        "Add missing and remove unused modules",
        &["mod", "tidy"],
    ),
];

/// Tasks that run a go command under another name. A tool in go.mod with the
/// same name wins.
const GO_SHORTCUTS: &[(&str, &str, &[&str])] = &[
    ("dev", "Run the current package", &["run", "."]),
    ("lint", "Report likely mistakes", &["vet"]),
];

fn load_go(_dir: &Path, file: &Path) -> Option<Source> {
    let text = read_text(file)?;
    let mut list = TaskList::default();
    for (name, pkg) in parse::parse_go_tools(&text) {
        if GO_COMMANDS.iter().any(|(c, _, _)| *c == name) {
            continue;
        }
        list.add(&name, format!("tool: {pkg}"), strings(&["tool", &pkg]));
    }
    for (name, desc, args) in GO_COMMANDS {
        list.add(
            name,
            format!("{desc} (go {})", args.join(" ")),
            strings(args),
        );
    }
    list.add_shortcuts("go", GO_SHORTCUTS);
    let (tasks, argv) = list.into_parts();
    Some(
        Source::new(
            "go.mod",
            tasks,
            move |t, args| ("go".into(), with_args(argv(t), args)),
            |args| ("go".into(), args.to_vec()),
        )
        .fallback()
        .in_cwd(),
    )
}

// ---------- java ----------

/// A build wrapper (mvnw, gradlew) in the project folder or a parent, else the
/// tool from the PATH. A wrapper without execute permission runs with sh.
/// Returns the command and the name to show.
fn build_tool(dir: &Path, wrapper: &str, tool: &str) -> (Vec<String>, String) {
    for d in dir.ancestors() {
        let file = d.join(wrapper);
        let Ok(meta) = fs::metadata(&file) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let path = file.to_string_lossy().into_owned();
        #[cfg(unix)]
        let executable = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
        #[cfg(not(unix))]
        let executable = true;
        let cmd = if executable {
            vec![path]
        } else {
            vec!["sh".into(), path]
        };
        return (cmd, wrapper.into());
    }
    (vec![tool.into()], tool.into())
}

const MAVEN_PHASES: &[(&str, &str)] = &[
    ("clean", "Delete the build output"),
    ("compile", "Compile the sources"),
    ("test", "Run the tests"),
    ("package", "Build the jar or war"),
    ("verify", "Run the checks and integration tests"),
    ("install", "Install into the local Maven repository"),
];

const GRADLE_TASKS: &[(&str, &str)] = &[
    ("build", "Assemble and test"),
    ("assemble", "Build the outputs without testing"),
    ("test", "Run the tests"),
    ("check", "Run the tests and other checks"),
    ("clean", "Delete the build folder"),
];

/// A Maven or Gradle source. `extra`: (task, the tool's task name, description).
fn java_source(
    label: &str,
    (cmd, name): (Vec<String>, String),
    tasks: &[(&str, &str)],
    extra: &[(&str, &str, &str)],
) -> Source {
    let mut list = TaskList::default();
    for (task, desc) in tasks {
        list.add(task, *desc, strings(&[task]));
    }
    for (task, goal, desc) in extra {
        list.add(task, format!("{desc} ({goal})"), strings(&[goal]));
    }
    let (tasks, goals) = list.into_parts();
    let (bin, pre) = cmd
        .split_first()
        .map(|(b, p)| (b.clone(), p.to_vec()))
        .unwrap_or_default();
    let (bin2, pre2) = (bin.clone(), pre.clone());
    Source::new(
        format!("{label} ({name})"),
        tasks,
        move |t, args| {
            (
                bin.clone(),
                with_args([pre.clone(), goals(t)].concat(), args),
            )
        },
        move |args| (bin2.clone(), with_args(pre2.clone(), args)),
    )
    .cli_name(name)
    .fallback()
}

fn load_maven(dir: &Path, file: &Path) -> Option<Source> {
    static COMMENTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
    let text = read_text(file)?;
    let pom = COMMENTS.replace_all(&text, "");
    let plugin = |id: &str| {
        Regex::new(&format!(
            r"<artifactId>\s*{}\s*</artifactId>",
            regex::escape(id)
        ))
        .unwrap()
        .is_match(&pom)
    };
    let mut extra = Vec::new();
    if plugin("spring-boot-maven-plugin") {
        extra.push(("run", "spring-boot:run", "Run the app"));
    } else if plugin("exec-maven-plugin") {
        extra.push(("run", "exec:java", "Run the main class"));
    }
    if plugin("quarkus-maven-plugin") {
        extra.push(("dev", "quarkus:dev", "Start dev mode"));
    }
    // Maven reads the pom.xml in the folder it runs in, so it runs there.
    Some(java_source(
        "pom.xml",
        build_tool(dir, "mvnw", "mvn"),
        MAVEN_PHASES,
        &extra,
    ))
}

fn load_gradle(dir: &Path, file: &Path) -> Option<Source> {
    static BLOCK_COMMENTS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)/\*.*?\*/").unwrap());
    static LINE_COMMENTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*//.*$").unwrap());
    static APPLICATION_BLOCK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\s*application\s*(\{|$)").unwrap());

    let build_file = ["build.gradle.kts", "build.gradle"]
        .into_iter()
        .find(|f| dir.join(f).exists());
    let text = build_file
        .and_then(|f| read_text(&dir.join(f)))
        .unwrap_or_default();
    let build = BLOCK_COMMENTS.replace_all(&text, "");
    let build = LINE_COMMENTS.replace_all(&build, "");
    // Plugins as `id("x")`, `id 'x'`, `apply plugin: 'x'` or a version catalog alias.
    let applies = |id: &str, alias: Option<&str>| {
        let id = regex::escape(id);
        let mut re = format!(r#"\bid\s*\(?\s*["']{id}["']|apply\s+plugin\s*:\s*["']{id}["']"#);
        if let Some(alias) = alias {
            re.push_str(&format!(
                r"|alias\s*\(\s*libs\.plugins\.[A-Za-z0-9_.]*{alias}"
            ));
        }
        Regex::new(&re).unwrap().is_match(&build)
    };
    let mut extra = Vec::new();
    if applies("application", None) || APPLICATION_BLOCK.is_match(&build) {
        extra.push(("run", "run", "Run the application"));
    } else if applies("org.springframework.boot", Some("spring[A-Za-z0-9_.]*boot")) {
        extra.push(("run", "bootRun", "Run the app"));
    }
    if applies("io.quarkus", Some("quarkus")) {
        extra.push(("dev", "quarkusDev", "Start dev mode"));
    }
    let label = build_file
        .map(String::from)
        .unwrap_or_else(|| basename(file));
    // Gradle finds its build from any subfolder and runs that project's tasks.
    Some(
        java_source(
            &label,
            build_tool(dir, "gradlew", "gradle"),
            GRADLE_TASKS,
            &extra,
        )
        .in_cwd(),
    )
}
