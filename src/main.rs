//! run — finds task files (package.json, Makefile, justfile, deno.json,
//! composer.json, pyproject.toml, requirements*.txt, Cargo.toml, go.mod,
//! pom.xml, build.gradle) in the current folder (or the nearest parent that
//! has any) and runs their tasks.
//!
//!   run help                list available commands
//!   run <task> [args...]    run a task
//!   run <source>:<task>     run a task from a specific source (e.g. make:build)
//!   run <task> + <task>     run tasks one after the other
//!   run <task> // <task>    run tasks in parallel

mod chain;
mod parse;
mod sources;
mod style;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, exit};

use sources::{Cmd, SOURCES, Source};
use style::{bold, bold_cyan, dim, err_dim, err_red, green, tilde, yellow};

const NAME: &str = "run";

fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|e| {
        eprintln!(
            "{}",
            err_red(&format!("Can't read the current folder: {e}"))
        );
        exit(1)
    })
}

// ---------- help ----------

fn scripts_hint() -> String {
    let n = NAME;
    format!(
        "Scripts: {n} <file>.sh → bash <file>.sh (also .py, .js, .ts, .rb, .php, .go, .java and more)"
    )
}

fn help_text(dir: &Path, sources: &[Source]) -> String {
    let n = NAME;
    let mut out = format!(
        "{} {}  {}\n\n",
        bold(n),
        dim("— task runner"),
        dim(&tilde(dir))
    );

    if sources.is_empty() {
        let files: Vec<&str> = SOURCES
            .iter()
            .flat_map(|s| s.files.iter().copied())
            .collect();
        out += &format!(
            "{}\n",
            yellow("No tasks found here or in any parent folder.")
        );
        out += &format!("{}\n", dim(&format!("Looked for: {}", files.join(", "))));
        out += &format!("{}\n", dim(&scripts_hint()));
        return out;
    }

    let width = style::width();
    let len = |s: &str| s.chars().count();
    let name_width = sources
        .iter()
        .flat_map(|s| &s.tasks)
        .map(|t| len(&t.name))
        .max()
        .unwrap_or(0)
        .min(28);
    let first_owner = |task: &str| {
        sources
            .iter()
            .find(|s| s.tasks.iter().any(|t| t.name == task))
            .map(|s| s.id)
    };

    for s in sources {
        out += &format!("{} {}\n", bold_cyan(&s.label), dim(&format!("({}:)", s.id)));
        if s.tasks.is_empty() {
            out += &format!("  {}\n", dim("(no tasks)"));
        }
        // Shortcuts come after the source's other tasks, under their own heading.
        let mut in_shortcuts = false;
        for t in &s.tasks {
            if t.shortcut && !in_shortcuts {
                in_shortcuts = true;
                out += &format!("\n  {}\n", bold("Shortcuts"));
            }
            let shadowed = first_owner(&t.name) != Some(s.id);
            let padded = format!("{:<name_width$}", t.name);
            let room = width.saturating_sub(name_width + 6).max(10);
            let mut desc = collapse_whitespace(&t.desc);
            if len(&desc) > room {
                desc = desc.chars().take(room - 1).collect::<String>() + "…";
            }
            let shown = if shadowed {
                dim(&format!("{padded}  {desc}  (use {}:{})", s.id, t.name))
            } else {
                format!("{}  {}", green(&padded), dim(&desc))
            };
            out += &format!("  {shown}\n");
        }
        out += "\n";
    }
    out += &format!(
        "{}\n",
        dim(&format!(
            "Usage: {n} <task> [args...]    {n} <source>:<task> to pick a specific source"
        ))
    );
    out += &format!(
        "{}\n",
        dim(&format!(
            "Several tasks: {n} <task> + <task> in order, {n} <task> // <task> in parallel"
        ))
    );
    out += &format!("{}\n", dim(&scripts_hint()));
    if let Some(fallback) = sources.iter().find(|s| s.fallback) {
        let tool = fallback.tool_name();
        out += &format!(
            "{}\n",
            dim(&format!(
                "Anything else is passed to {tool}: {n} <command> → {tool} <command>"
            ))
        );
    }
    out
}

/// Each run of whitespace (newlines included) as one space.
fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

fn show_help(dir: &Path, sources: &[Source]) {
    let mut stdout = std::io::stdout().lock();
    // A closed pipe (run help | head) isn't an error worth reporting.
    let _ = stdout.write_all(help_text(dir, sources).as_bytes());
    let _ = stdout.flush();
}

// ---------- resolving ----------

struct Hit<'a> {
    src: &'a Source,
    name: String,
    /// Whether `name` is one of the source's tasks.
    is_task: bool,
    /// Not a task anywhere: passed to the first tool that takes commands.
    fallback: bool,
}

fn resolve<'a>(sources: &'a [Source], query: &str) -> Option<Hit<'a>> {
    if let Some((prefix, rest)) = query.split_once(':') {
        let known = !prefix.is_empty()
            && prefix.bytes().all(|b| b.is_ascii_lowercase())
            && !rest.is_empty();
        if known && SOURCES.iter().any(|s| s.id == prefix) {
            let src = sources.iter().find(|s| s.id == prefix)?;
            let is_task = src.tasks.iter().any(|t| t.name == rest);
            return Some(Hit {
                src,
                name: rest.into(),
                is_task,
                fallback: false,
            });
        }
    }
    for src in sources {
        if src.tasks.iter().any(|t| t.name == query) {
            return Some(Hit {
                src,
                name: query.into(),
                is_task: true,
                fallback: false,
            });
        }
    }
    // Not a task: pass it to the first tool that has a CLI of its own.
    let src = sources.iter().find(|s| s.fallback)?;
    Some(Hit {
        src,
        name: query.into(),
        is_task: false,
        fallback: true,
    })
}

// ---------- scripts ----------

/// `run <file>` runs a script with the interpreter for its extension. Python
/// uses the project's virtualenv when there is one.
fn script_runner(ext: &str, project_dir: &Path) -> Option<Vec<String>> {
    let r: &[&str] = match ext {
        ".sh" | ".bash" => &["bash"],
        ".zsh" => &["zsh"],
        ".fish" => &["fish"],
        // Node 24 runs TypeScript as is.
        ".js" | ".mjs" | ".cjs" | ".ts" | ".mts" | ".cts" => &["node"],
        ".py" => return Some(vec![sources::venv_python_for(project_dir)]),
        ".rb" => &["ruby"],
        ".php" => &["php"],
        ".pl" => &["perl"],
        ".go" => &["go", "run"],
        // Java 11+ runs a source file without compiling it first.
        ".java" => &["java"],
        ".ps1" => &["pwsh", "-File"],
        _ => return None,
    };
    Some(r.iter().map(|s| s.to_string()).collect())
}

/// The extension of a path's last part, with its dot, lowercased ("" if none;
/// a leading dot, as in .bashrc, isn't one).
fn extension(file: &str) -> String {
    let base = file.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    match base.rfind('.') {
        Some(i) if i > 0 && !base[..i].chars().all(|c| c == '.') => base[i..].to_lowercase(),
        _ => String::new(),
    }
}

/// The command to run `file` as a script, or None if it has no known
/// extension. Err if the extension is known but the file doesn't exist, unless
/// `may_appear`: an earlier step can still create it.
fn script_command(
    project_dir: &Path,
    file: &str,
    args: &[String],
    may_appear: bool,
) -> Result<Option<Cmd>, String> {
    let Some(mut runner) = script_runner(&extension(file), project_dir) else {
        return Ok(None);
    };
    if !may_appear && !Path::new(file).is_file() {
        return Err(format!("No such file: {file}"));
    }
    let cmd = runner.remove(0);
    runner.push(file.into());
    runner.extend_from_slice(args);
    Ok(Some((cmd, runner)))
}

// ---------- running ----------

/// A command that's ready to run.
struct Job {
    /// The task as typed.
    name: String,
    cmd: String,
    args: Vec<String>,
    dir: PathBuf,
}

/// Finds the command for a task; if there's none, says why and exits.
fn find_job(dir: &Path, sources: &[Source], query: &str, args: &[String], may_appear: bool) -> Job {
    let job = |(cmd, args): Cmd, dir: PathBuf| Job {
        name: query.into(),
        cmd,
        args,
        dir,
    };
    let hit = resolve(sources, query);
    // A script file comes after tasks but before passing a command to a tool.
    if hit.as_ref().is_none_or(|h| h.fallback) {
        match script_command(dir, query, args, may_appear) {
            Ok(Some(cmd)) => return job(cmd, cwd()),
            Ok(None) => {}
            Err(e) => {
                eprintln!("{}", err_red(&e));
                exit(1);
            }
        }
    }
    let Some(hit) = hit else {
        if let Some(missing) = SOURCES
            .iter()
            .find(|s| query.starts_with(&format!("{}:", s.id)))
        {
            eprintln!(
                "{}",
                err_red(&format!(
                    "No {} found for {query}",
                    missing.files.join(" or ")
                ))
            );
            exit(1);
        }
        eprintln!("{}", err_red(&format!("Unknown task: {query}")));
        let mut close: Vec<&str> = Vec::new();
        for t in sources.iter().flat_map(|s| &s.tasks) {
            let n = t.name.as_str();
            if (n.contains(query) || query.contains(n)) && !close.contains(&n) {
                close.push(n);
            }
        }
        close.truncate(5);
        if !close.is_empty() {
            eprintln!("Did you mean: {}?", close.join(", "));
        }
        eprintln!(
            "{}",
            err_dim(&format!("Run '{} help' to see available tasks.", NAME))
        );
        exit(1);
    };

    let cmd = if hit.is_task {
        hit.src.run(&hit.name, args)
    } else {
        let mut all = vec![hit.name.clone()];
        all.extend_from_slice(args);
        hit.src.cli(&all)
    };
    let dir = if hit.src.in_cwd {
        cwd()
    } else {
        hit.src.dir.clone()
    };
    job(cmd, dir)
}

impl Job {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.cmd);
        command.args(&self.args).current_dir(&self.dir);
        command
    }

    /// The command as shown before it runs.
    fn shown(&self) -> String {
        // Show paths we found (a virtualenv's python, a wrapper) relative to here.
        let here = cwd();
        let short = |p: &str| -> String {
            let path = Path::new(p);
            if !path.is_absolute() {
                return p.into();
            }
            let rel = style::relative(&here, path);
            let home = tilde(path);
            if rel.chars().count() <= home.chars().count() {
                rel
            } else {
                home
            }
        };
        let parts: Vec<String> = std::iter::once(self.cmd.as_str())
            .chain(self.args.iter().map(String::as_str))
            .map(short)
            .collect();
        format!("→ {}", parts.join(" "))
    }
}

/// Shows the command, then runs it in place of this process (on Windows: runs
/// it and exits with its exit code).
fn exec(job: &Job) -> ! {
    eprintln!("{}", err_dim(&job.shown()));
    let mut command = job.command();
    #[cfg(unix)]
    let err = std::os::unix::process::CommandExt::exec(&mut command);
    #[cfg(not(unix))]
    let err = match command.status() {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(e) => e,
    };
    eprintln!("{}", err_red(&spawn_error(job, &err)));
    exit(127)
}

/// Why a command didn't start.
fn spawn_error(job: &Job, err: &std::io::Error) -> String {
    let cmd = &job.cmd;
    if err.kind() == std::io::ErrorKind::NotFound {
        format!("'{cmd}' is not installed or not on your PATH.")
    } else {
        format!("Couldn't run {cmd}: {err}")
    }
}

/// Runs the tasks in `args`. All of them are looked up before any starts.
fn run_tasks(dir: &Path, sources: &[Source], args: &[String]) -> ! {
    let steps = chain::split(args).unwrap_or_else(|e| {
        eprintln!("{}", err_red(&e));
        exit(1)
    });
    let jobs: Vec<Vec<Job>> = steps
        .iter()
        .enumerate()
        .map(|(i, step)| {
            step.iter()
                .map(|task| find_job(dir, sources, &task[0], &task[1..], i > 0))
                .collect()
        })
        .collect();
    chain::run(&jobs)
}

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let (dir, sources) = sources::discover(&cwd());
    match args.split_first() {
        None => show_help(&dir, &sources),
        Some((first, _)) if matches!(first.as_str(), "help" | "-h" | "--help" | "ls" | "list") => {
            show_help(&dir, &sources)
        }
        Some(_) => run_tasks(&dir, &sources, &args),
    }
}
