//! Running several tasks: `a + b` one after the other, `a // b` in parallel.
//! `//` binds tighter, so `a // b + c` runs a and b together, then c.

use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::process::{Command, ExitStatus, Stdio, exit};
use std::thread;

use crate::style::{self, Stream, err_dim, err_red};
use crate::{Job, exec, spawn_error};

pub const THEN: &str = "+";
pub const WITH: &str = "//";

/// Splits the arguments into steps to run in order, each a list of tasks (with
/// their arguments) to run in parallel. Only separators standing on their own
/// count, so `--url=http://x` and `+nightly` are left alone.
pub fn split(args: &[String]) -> Result<Vec<Vec<&[String]>>, String> {
    let mut steps = Vec::new();
    for step in args.split(|a| a == THEN) {
        let tasks: Vec<&[String]> = step.split(|a| a == WITH).collect();
        if tasks.iter().any(|t| t.is_empty()) {
            return Err(format!(
                "Missing a task next to '{THEN}' or '{WITH}'. Try: {} lint {THEN} test",
                crate::NAME
            ));
        }
        steps.push(tasks);
    }
    Ok(steps)
}

/// Runs the steps in order, stopping at the first that fails, and exits with
/// its exit code.
pub fn run(steps: &[Vec<Job>]) -> ! {
    for (i, step) in steps.iter().enumerate() {
        let rest = &steps[i + 1..];
        let code = match step.as_slice() {
            // Nothing left to do afterwards: the tool can replace this process.
            [job] if rest.is_empty() => exec(job),
            [job] => run_one(job),
            jobs => run_parallel(jobs),
        };
        if code != 0 {
            let skipped: Vec<&str> = rest.iter().flatten().map(|j| j.name.as_str()).collect();
            if !skipped.is_empty() {
                eprintln!("{}", err_dim(&format!("Skipped: {}", skipped.join(", "))));
            }
            exit(code);
        }
    }
    exit(0)
}

fn run_one(job: &Job) -> i32 {
    eprintln!("{}", err_dim(&job.shown()));
    let code = match job.command().status() {
        Ok(status) => exit_code(status),
        Err(e) => {
            eprintln!("{}", err_red(&spawn_error(job, &e)));
            127
        }
    };
    report_failure(job, code);
    code
}

/// Runs the jobs together, each output line labelled with its task. Waits for
/// all of them; the exit code is that of the first failed one, as typed.
///
/// Only the last job gets the keyboard, like a shell's foreground command. If
/// they shared it, they'd take each other's keys, and one exiting could reset
/// the terminal under another (node does), breaking keys like vitest's `q`.
fn run_parallel(jobs: &[Job]) -> i32 {
    let width = jobs.iter().map(|j| j.name.chars().count()).max();
    let width = width.unwrap_or(0);
    let codes: Vec<i32> = thread::scope(|scope| {
        let running: Vec<_> = jobs
            .iter()
            .enumerate()
            .map(|(i, job)| {
                let label = |stream| {
                    let text = format!("{:<width$} │", job.name);
                    format!("{} ", style::label(i, &text, stream))
                };
                let (out, err) = (label(Stream::Out), label(Stream::Err));
                let has_keyboard = i == jobs.len() - 1;
                scope.spawn(move || {
                    let code = run_labelled(job, &out, &err, has_keyboard);
                    if has_keyboard && code == INTERRUPTED {
                        interrupt_all();
                    }
                    code
                })
            })
            .collect();
        running.into_iter().map(|t| t.join().unwrap_or(1)).collect()
    });
    for (job, &code) in jobs.iter().zip(&codes) {
        report_failure(job, code);
    }
    codes.into_iter().find(|&c| c != 0).unwrap_or(0)
}

/// The exit code of a tool stopped with Ctrl+C.
const INTERRUPTED: i32 = 130;

/// Stops the other jobs too when the one with the keyboard was stopped with
/// Ctrl+C. A tool that reads single keys gets Ctrl+C as a key, so the terminal
/// doesn't signal the others. This sends what it would have sent: SIGINT to
/// the whole process group, this process included.
fn interrupt_all() {
    if cfg!(unix) && std::io::stdin().is_terminal() {
        let _ = Command::new("kill").args(["-INT", "0"]).status();
    }
}

fn run_labelled(job: &Job, out_label: &str, err_label: &str, has_keyboard: bool) -> i32 {
    eprintln!("{err_label}{}", err_dim(&job.shown()));
    let mut command = job.command();
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    if !has_keyboard {
        // Not Stdio::null(): some dev servers quit when their input ends.
        command.stdin(Stdio::piped());
    }
    // Tools see a pipe and drop their colours, so ask for them.
    if style::enabled(Stream::Out) {
        for (var, value) in [
            ("FORCE_COLOR", "1"),
            ("CLICOLOR_FORCE", "1"),
            ("CARGO_TERM_COLOR", "always"),
        ] {
            if std::env::var_os(var).is_none() {
                command.env(var, value);
            }
        }
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            eprintln!("{err_label}{}", err_red(&spawn_error(job, &e)));
            return 127;
        }
    };
    // Kept open, and silent, until the job is done.
    let _stdin = child.stdin.take();
    let (out, err) = (child.stdout.take(), child.stderr.take());
    thread::scope(|scope| {
        if let Some(out) = out {
            scope.spawn(move || copy_lines(out, std::io::stdout(), out_label));
        }
        if let Some(err) = err {
            scope.spawn(move || copy_lines(err, std::io::stderr(), err_label));
        }
    });
    child.wait().map_or(1, exit_code)
}

/// Copies `from` to `to` a whole line at a time, so tasks never share a line.
/// Stops when `to` is closed (`run a // b | head`), which closes `from` too.
fn copy_lines(from: impl Read, mut to: impl Write, label: &str) {
    let mut from = BufReader::new(from);
    let mut line = label.as_bytes().to_vec();
    while from.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        if !line.ends_with(b"\n") {
            line.push(b'\n');
        }
        if to.write_all(&line).and_then(|()| to.flush()).is_err() {
            return;
        }
        line.truncate(label.len());
    }
}

fn report_failure(job: &Job, code: i32) {
    if code != 0 {
        let message = format!("{} failed (exit code {code})", job.name);
        eprintln!("{}", err_red(&message));
    }
}

/// The exit code, or 128 + the signal that stopped the process, like a shell.
fn exit_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + signal;
    }
    status.code().unwrap_or(1)
}
