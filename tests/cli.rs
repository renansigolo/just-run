//! End-to-end tests: build a project folder, run the binary in it, check what
//! it prints and what it runs. Tools are replaced by stub scripts on the PATH
//! that print their name, folder and arguments.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_run");

struct Project {
    root: PathBuf,
}

impl Project {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "just-run-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("p")).unwrap();
        // Resolve /tmp → /private/tmp on macOS so paths compare as printed.
        let root = root.canonicalize().unwrap();
        Project { root }
    }

    fn dir(&self) -> PathBuf {
        self.root.join("p")
    }

    fn file(&self, rel: &str, text: &str) -> &Self {
        let path = self.dir().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        self
    }

    /// A stub for `tool` on the PATH that prints how it was called and exits 3.
    #[cfg(unix)]
    fn stub(&self, tool: &str) -> &Self {
        use std::os::unix::fs::PermissionsExt;
        let path = self.root.join("bin").join(tool);
        fs::write(
            &path,
            format!("#!/bin/sh\necho \"{tool} [$PWD] $*\"\nexit 3\n"),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        self
    }

    fn run_in(&self, sub: &str, args: &[&str]) -> Output {
        Command::new(BIN)
            .args(args)
            .current_dir(self.dir().join(sub))
            .env_clear()
            .env("HOME", self.root.join("home"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.root.join("bin").display()),
            )
            .env("NO_COLOR", "1")
            .output()
            .unwrap()
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_in("", args)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn help_lists_tasks_and_greys_out_clashes() {
    let p = Project::new();
    p.file(
        "package.json",
        r#"{"scripts":{"dev":"vite","test":"vitest"}}"#,
    )
    .file("pnpm-lock.yaml", "")
    .file(
        "Makefile",
        "# Build it all\nbuild:\n\techo\ntest:\n\techo\n",
    );
    let out = p.run(&["help"]);
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("package.json (pnpm) (npm:)"), "{text}");
    assert!(text.contains("  dev    vite"), "{text}");
    assert!(text.contains("  build  Build it all"), "{text}");
    assert!(text.contains("test     (use make:test)"), "{text}");
    assert!(text.contains("Anything else is passed to pnpm"), "{text}");
    // No arguments and the other aliases show the same help.
    for alias in [&[][..], &["ls"], &["list"], &["-h"], &["--help"]] {
        assert_eq!(stdout(&p.run(alias)), text);
    }
}

#[test]
fn help_without_task_files() {
    let p = Project::new();
    let text = stdout(&p.run(&[]));
    assert!(
        text.contains("No tasks found here or in any parent folder."),
        "{text}"
    );
    assert!(
        text.contains("Looked for: package.json, GNUmakefile"),
        "{text}"
    );
}

#[test]
fn unknown_task_suggests_similar_names() {
    let p = Project::new();
    p.file("Makefile", "build:\n\techo\nbuild-all:\n\techo\n");
    let out = p.run(&["buil"]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(err.contains("Unknown task: buil"), "{err}");
    assert!(err.contains("Did you mean: build, build-all?"), "{err}");
}

#[test]
fn prefix_for_a_missing_source() {
    let p = Project::new();
    p.file("Makefile", "build:\n");
    let out = p.run(&["composer:x"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("No composer.json found for composer:x"));
}

#[test]
fn missing_script_file() {
    let p = Project::new();
    let out = p.run(&["seed.py"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("No such file: seed.py"));
}

#[test]
fn missing_tool() {
    let p = Project::new();
    p.file("justfile", "build:\n  echo\n");
    let out = p.run(&["build"]);
    assert_eq!(out.status.code(), Some(127));
    assert!(stderr(&out).contains("'just' is not installed or not on your PATH."));
}

#[test]
fn separator_without_a_task() {
    let p = Project::new();
    p.file("Makefile", "a:\n");
    for args in [&["a", "+"][..], &["//", "a"], &["a", "+", "//", "a"]] {
        let out = p.run(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(stderr(&out).contains("Missing a task next to"), "{args:?}");
    }
}

#[cfg(unix)]
mod running {
    use super::*;

    fn check(out: &Output, shown: &str, ran: &str) {
        assert_eq!(stderr(out).trim(), format!("→ {shown}"));
        assert_eq!(stdout(out).trim(), ran);
        assert_eq!(out.status.code(), Some(3), "exit code is the tool's");
    }

    #[test]
    fn npm_task_gets_args_after_double_dash() {
        let p = Project::new();
        p.stub("npm")
            .file("package.json", r#"{"scripts":{"test":"vitest"}}"#);
        let d = p.dir();
        check(
            &p.run(&["test", "--watch"]),
            "npm run test -- --watch",
            &format!("npm [{}] run test -- --watch", d.display()),
        );
    }

    #[test]
    fn task_runs_in_the_task_files_folder() {
        let p = Project::new();
        p.stub("make")
            .file("Makefile", "build:\n")
            .file("src/x.c", "");
        let d = p.dir();
        check(
            &p.run_in("src", &["make:build", "V=2"]),
            "make -f Makefile build V=2",
            &format!("make [{}] -f Makefile build V=2", d.display()),
        );
    }

    #[test]
    fn non_task_goes_to_the_projects_tool() {
        let p = Project::new();
        p.stub("cargo")
            .file("Makefile", "build:\n")
            .file("Cargo.toml", "[package]\nname = \"x\"\n")
            .file("src/main.rs", "");
        let src = p.dir().join("src");
        // cargo runs in the current folder; make wins `build`.
        check(
            &p.run_in("src", &["add", "serde"]),
            "cargo add serde",
            &format!("cargo [{}] add serde", src.display()),
        );
    }

    #[test]
    fn cargo_alias_from_config() {
        let p = Project::new();
        p.stub("cargo")
            .file("Cargo.toml", "[package]\nname = \"x\"\n")
            .file(
                ".cargo/config.toml",
                "[alias]\nxt = [\"run\", \"-p\", \"xtask\"]\n",
            );
        assert!(stdout(&p.run(&[])).contains("xt       alias: run -p xtask"));
        let d = p.dir();
        check(
            &p.run(&["xt"]),
            "cargo xt",
            &format!("cargo [{}] xt", d.display()),
        );
    }

    #[test]
    fn cargo_shortcuts() {
        let p = Project::new();
        p.stub("cargo")
            .file("Cargo.toml", "[package]\nname = \"x\"\n");
        let help = stdout(&p.run(&[]));
        assert!(
            help.contains("\n\n  Shortcuts\n  lint     Lint the code (cargo clippy)"),
            "{help}"
        );
        assert!(
            help.contains("release  Build with optimizations (cargo build --release)"),
            "{help}"
        );
        let d = p.dir();
        check(
            &p.run(&["lint", "--", "-D", "warnings"]),
            "cargo clippy -- -D warnings",
            &format!("cargo [{}] clippy -- -D warnings", d.display()),
        );
        check(
            &p.run(&["release"]),
            "cargo build --release",
            &format!("cargo [{}] build --release", d.display()),
        );
    }

    #[test]
    fn cargo_alias_wins_over_shortcut() {
        let p = Project::new();
        p.stub("cargo")
            .file("Cargo.toml", "[package]\nname = \"x\"\n")
            .file(
                ".cargo/config.toml",
                "[alias]\nrelease = \"build --release --locked\"\n",
            );
        assert!(!stdout(&p.run(&[])).contains("Build with optimizations"));
        let d = p.dir();
        check(
            &p.run(&["release"]),
            "cargo release",
            &format!("cargo [{}] release", d.display()),
        );
    }

    #[test]
    fn python_tasks_through_uv() {
        let p = Project::new();
        p.stub("uv").file("uv.lock", "").file(
            "pyproject.toml",
            "[project]\nname = \"a\"\ndependencies = [\"pytest>=8\"]\n[tool.poe.tasks]\nlint = \"ruff check .\"\n",
        );
        let d = p.dir();
        check(
            &p.run(&["lint"]),
            "uv run poe lint",
            &format!("uv [{}] run poe lint", d.display()),
        );
        check(
            &p.run(&["test", "-x"]),
            "uv run pytest -x",
            &format!("uv [{}] run pytest -x", d.display()),
        );
    }

    #[test]
    fn go_tool_and_subpackage() {
        let p = Project::new();
        p.stub("go")
            .file(
                "go.mod",
                "module x\n\ntool golang.org/x/tools/cmd/stringer\n",
            )
            .file("pkg/a.go", "");
        let pkg = p.dir().join("pkg");
        check(
            &p.run_in("pkg", &["stringer", "-type=X"]),
            "go tool golang.org/x/tools/cmd/stringer -type=X",
            &format!(
                "go [{}] tool golang.org/x/tools/cmd/stringer -type=X",
                pkg.display()
            ),
        );
        check(
            &p.run_in("pkg", &["tidy"]),
            "go mod tidy",
            &format!("go [{}] mod tidy", pkg.display()),
        );
    }

    #[test]
    fn go_shortcuts() {
        let p = Project::new();
        p.stub("go").file("go.mod", "module x\n");
        let help = stdout(&p.run(&[]));
        assert!(
            help.contains("\n\n  Shortcuts\n  dev       Run the current package (go run .)"),
            "{help}"
        );
        check(
            &p.run(&["dev", "--port", "8080"]),
            "go run . --port 8080",
            &format!("go [{}] run . --port 8080", p.dir().display()),
        );
        check(
            &p.run(&["lint", "./..."]),
            "go vet ./...",
            &format!("go [{}] vet ./...", p.dir().display()),
        );
    }

    #[test]
    fn go_tool_wins_over_shortcut() {
        let p = Project::new();
        p.stub("go")
            .file("go.mod", "module x\n\ntool example.com/cmd/dev\n");
        check(
            &p.run(&["dev"]),
            "go tool example.com/cmd/dev",
            &format!("go [{}] tool example.com/cmd/dev", p.dir().display()),
        );
    }

    #[test]
    fn gradle_wrapper_from_a_parent_folder() {
        let p = Project::new();
        p.file("settings.gradle.kts", "")
            .file("app/build.gradle.kts", "plugins {\n    application\n}\n")
            .file("gradlew", "#!/bin/sh\necho \"gradlew [$PWD] $*\"\nexit 3\n");
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p.dir().join("gradlew"), fs::Permissions::from_mode(0o755)).unwrap();
        let app = p.dir().join("app");
        check(
            &p.run_in("app", &["run"]),
            "../gradlew run",
            &format!("gradlew [{}] run", app.display()),
        );
    }

    #[test]
    fn script_with_its_interpreter() {
        let p = Project::new();
        p.stub("bash").file("deploy.sh", "echo hi\n");
        let d = p.dir();
        check(
            &p.run(&["deploy.sh", "staging"]),
            "bash deploy.sh staging",
            &format!("bash [{}] deploy.sh staging", d.display()),
        );
    }

    /// A project whose tasks are run by the real shell, through a fake `make`.
    fn shell_tasks(tasks: &[(&str, &str)]) -> Project {
        let p = Project::new();
        p.stub("make");
        let names: String = tasks.iter().map(|(n, _)| format!("{n}:\n")).collect();
        p.file("Makefile", &names);
        // Called as: make -f Makefile <task> [args...]
        let cases: String = tasks
            .iter()
            .map(|(n, body)| format!("{n}) {body} ;;\n"))
            .collect();
        fs::write(
            p.root.join("bin/make"),
            format!("#!/bin/sh\nshift 2\ntask=$1\nshift\ncase $task in\n{cases}esac\n"),
        )
        .unwrap();
        p
    }

    #[test]
    fn in_order_with_arguments() {
        let p = shell_tasks(&[("a", "echo a $*"), ("b", "echo b $*; exit 4")]);
        let out = p.run(&["a", "X=1", "+", "b", "+nightly", "http://x"]);
        assert_eq!(stdout(&out), "a X=1\nb +nightly http://x\n");
        assert_eq!(out.status.code(), Some(4));
    }

    #[test]
    fn in_order_stops_at_a_failure() {
        let p = shell_tasks(&[("a", "echo a; exit 3"), ("b", "echo b"), ("c", "echo c")]);
        let out = p.run(&["a", "+", "b", "//", "c"]);
        assert_eq!(stdout(&out), "a\n");
        assert_eq!(out.status.code(), Some(3));
        let err = stderr(&out);
        assert!(err.contains("a failed (exit code 3)"), "{err}");
        assert!(err.contains("Skipped: b, c"), "{err}");
    }

    #[test]
    fn unknown_task_stops_everything_from_starting() {
        let p = shell_tasks(&[("a", "echo a")]);
        let out = p.run(&["a", "+", "nope"]);
        assert_eq!(stdout(&out), "");
        assert_eq!(out.status.code(), Some(1));
        assert!(stderr(&out).contains("Unknown task: nope"));
    }

    #[test]
    fn a_step_can_create_the_next_steps_script() {
        let p = shell_tasks(&[("a", "echo 'echo made' > out.sh")]);
        let out = p.run(&["a", "+", "out.sh"]);
        assert_eq!(stdout(&out), "made\n");
        assert!(out.status.success());
    }

    #[test]
    fn parallel_tasks_overlap_and_are_labelled() {
        // Each waits (up to 5s) for the other to start, so in order they'd fail.
        let meet = |me: &str, other: &str| {
            format!(
                "touch {me}.on; i=0; while [ ! -e {other}.on ]; do \
                 i=$((i+1)); [ $i -gt 50 ] && exit 9; sleep 0.1; done; \
                 echo {me} out; printf '{me} err' >&2"
            )
        };
        let (a, b) = (meet("a", "long"), meet("long", "a"));
        let p = shell_tasks(&[("a", &a), ("long", &b), ("c", "echo c")]);
        let out = p.run(&["a", "//", "long", "+", "c"]);
        let text = stdout(&out);
        assert!(out.status.success(), "{text}{}", stderr(&out));
        let mut lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.pop(), Some("c"), "c runs last, unlabelled");
        lines.sort();
        assert_eq!(lines, ["a    │ a out", "long │ long out"]);
        let err = stderr(&out);
        assert!(err.contains("a    │ a err\n"), "{err}");
        assert!(err.contains("long │ → make -f Makefile long\n"), "{err}");
    }

    #[test]
    fn parallel_waits_for_all_and_fails_if_any_does() {
        let p = shell_tasks(&[("a", "exit 5"), ("b", "sleep 0.3; echo done")]);
        let out = p.run(&["b", "//", "a"]);
        assert_eq!(stdout(&out), "b │ done\n");
        assert_eq!(out.status.code(), Some(5));
        assert!(stderr(&out).contains("a failed (exit code 5)"));
    }

    #[test]
    fn only_the_last_parallel_task_gets_the_input() {
        // `a` would take the input, or see it end, if it were shared or closed.
        let a = "exec 3<&0; cat <&3 & sleep 0.4; kill $! && echo still open";
        let p = shell_tasks(&[("a", a), ("b", "sleep 0.2; read x; echo got $x")]);
        let mut child = Command::new(BIN)
            .args(["a", "//", "b"])
            .current_dir(p.dir())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", p.root.join("bin").display()),
            )
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child.stdin.take().unwrap().write_all(b"hi\n").unwrap();
        let text = stdout(&child.wait_with_output().unwrap());
        assert!(text.contains("b │ got hi"), "{text}");
        assert!(text.contains("a │ still open"), "{text}");
    }
}
