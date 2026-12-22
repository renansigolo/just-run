# Just Run

**One command for every project's tasks.**

Every project runs its tasks differently: `npm run`, `make`, `just`,
`deno task`, `cargo`, `go`, `uv run`... With `run`, you don't have to
remember which. Type `run test` and it finds the project's task file and
calls the right tool.

```console
$ run
run — task runner  ~/code/my-app

package.json (pnpm) (npm:)
  dev    vite
  test   vitest

Makefile (make:)
  build  Compile the release bundle
  test     (use make:test)

$ run test
→ pnpm run test
```

## Install

With [Homebrew](https://brew.sh) (Apple Silicon macOS and Linux):

```sh
brew install renansigolo/tap/just-run
```

Then try it in any project folder:

```sh
run
```

<details>
<summary>Other ways to install, update or remove it</summary>

**From source** (also the way to try it on an Intel Mac), with
[Rust](https://rustup.rs) installed, in a copy of this repository:

```sh
cargo install --path .
```

**Update:** `brew upgrade just-run`, or rerun `cargo install --path .`

**Uninstall:** `brew uninstall just-run`, or `cargo uninstall just-run`

**`command not found: run`?** Open a new terminal. If it still happens with
Homebrew, check that `eval "$(brew shellenv)"` is in your `~/.zprofile`.

</details>

`run` only calls your project's tools (npm, make, cargo...). It doesn't install
them.

## Usage

| Command                | What it does                                                   |
| ---------------------- | -------------------------------------------------------------- |
| `run`                  | List this project's tasks (same as `run help`)                 |
| `run <task> [args...]` | Run a task. Extra arguments go to the task                     |
| `run <command>`        | Not a task? It's passed to the project's tool: `run add react` |
| `run <file> [args...]` | Run a script with the right interpreter: `run deploy.sh`       |
| `run <source>:<task>`  | Run a task from a specific file: `run make:test`               |
| `run <task> + <task>`  | Run tasks one after the other: `run lint + test`               |
| `run <task> // <task>` | Run tasks in parallel: `run lint // test`                      |

`run` shows the command it calls (`→ pnpm run test`) and exits with that
command's exit code, so it also works in scripts and CI.

You can run it from any subfolder: `run` looks in the current folder first,
then in each parent folder.

### Examples

```sh
run dev                    # start the dev server, whatever the project uses
run test --watch           # pass extra arguments to the task
run add react              # not a task, so it runs: pnpm add react
run make:build VERSION=2   # pick the Makefile's build when two files have one
run deploy.sh staging      # a script: bash deploy.sh staging
run lint // test + build   # lint and test in parallel, then build
```

### Several tasks

Put spaces around `+` and `//`. Each task can have its own arguments:
`run test --watch // dev --port 3000`.

- **`+` (in order)** stops at the first task that fails.
- **`//` (in parallel)** labels each line of output with its task. It waits for
  every task, even if one fails. Only the last task gets the keyboard, so put
  the one you want to control last: `run lint // test` lets you press `q` to
  quit Vitest. Ctrl+C stops them all.
- **Together,** `//` groups first: `run lint // test + build` starts `build`
  once `lint` and `test` have both passed.

If a task fails, `run` exits with its exit code. A `+` or `//` on its own is
always a separator, so it can't be passed to a task as an argument.

## Supported projects

| Project file         | Tasks you get                                                  | Runs with                                  |
| -------------------- | -------------------------------------------------------------- | ------------------------------------------ |
| `package.json`       | its `scripts`                                                  | npm, pnpm, yarn or bun (from the lockfile) |
| `Makefile`           | its targets                                                    | `make`                                     |
| `justfile`           | its recipes                                                    | `just`                                     |
| `deno.json`          | its `tasks`                                                    | `deno task`                                |
| `composer.json`      | its `scripts`                                                  | `composer run-script`                      |
| `pyproject.toml`     | Poe, PDM and Hatch tasks, project scripts, `test` for pytest   | uv, poetry, pdm or hatch                   |
| `requirements*.txt`  | `install`, `install:dev`, `test`                               | the project's `.venv` Python               |
| `Cargo.toml`         | `build`, `test`, `run`, `lint`, `release`... and cargo aliases | `cargo`                                    |
| `go.mod`             | `build`, `test`, `run`, `tidy`... and go tools                 | `go`                                       |
| `pom.xml`            | `compile`, `test`, `package`..., `run` for Spring Boot         | `./mvnw` or `mvn`                          |
| `build.gradle(.kts)` | `build`, `test`, `check`..., `run` for apps                    | `./gradlew` or `gradle`                    |

The details for each are [at the end](#details-by-project-type).

## Good to know

**Two files with the same task.** The file higher in the table wins. The other
task is greyed out in `run help`, and you can still run it with a prefix:
`run make:test`.

**Commands that aren't tasks** go to the project's main tool, so `run` works
as a shortcut for it: `run install` runs `pnpm install`, `run add serde` runs
`cargo add serde`. `run help` shows which tool that is on its last line. To
pick another tool, add its prefix: `run cargo:tree`.

**Scripts** run with the interpreter for their extension, even in a folder
with no project files:

| Extension                            | Runs with                                    |
| ------------------------------------ | -------------------------------------------- |
| `.sh`, `.bash`, `.zsh`, `.fish`      | `bash`, `zsh`, `fish`                        |
| `.js`, `.ts` (and `.mjs`, `.mts`...) | `node` (Node 24+ runs TypeScript directly)   |
| `.py`                                | the project's `.venv` Python, else `python3` |
| `.rb`, `.php`, `.pl`                 | `ruby`, `php`, `perl`                        |
| `.go`, `.java`, `.ps1`               | `go run`, `java`, `pwsh -File`               |

**Typos** are passed to the tool, which reports the error. In a project with
only a Makefile or justfile, `run` suggests similar task names.

**Colour** is on in a terminal. Set `NO_COLOR=1` to turn it off, or
`FORCE_COLOR=1` to keep it when piping.

## Details by project type

<details>
<summary><b>JavaScript</b> (package.json)</summary>

`run` uses the `packageManager` field in `package.json` if there is one.
Otherwise it goes by the lockfile (`pnpm-lock.yaml`, `yarn.lock`,
`bun.lock`/`bun.lockb` or `package-lock.json`), also looking in parent folders,
so packages in a monorepo use the root's lockfile. If there's none, it uses
npm.

With npm, extra arguments are passed after `--`: `run test --watch` runs
`npm run test -- --watch`.

</details>

<details>
<summary><b>Make and just</b></summary>

Task descriptions in `run help` come from:

- **Makefile:** a `## description` after the target, or a `#` comment on the
  line above. Targets starting with `.` and pattern rules (`%`) are hidden.
- **justfile:** a `#` comment above the recipe. Recipes starting with `_` are
  hidden.

Commands that aren't tasks never go to `make` or `just`; use the prefix
instead: `run make:out/app.o`.

</details>

<details>
<summary><b>Deno and Composer</b></summary>

Descriptions come from a deno task's `description` and from composer's
`scripts-descriptions`.

</details>

<details>
<summary><b>Python</b> (pyproject.toml, requirements.txt)</summary>

A `pyproject.toml` gives you:

- [Poe the Poet](https://poethepoet.natn.io) tasks (`[tool.poe.tasks]`), run
  with `uv run poe <task>`
- PDM scripts (`[tool.pdm.scripts]`), run with `pdm run <task>`
- Hatch scripts (`[tool.hatch.envs.<env>.scripts]`), run with `hatch run`.
  Scripts outside the default environment are named `<env>:<task>`.
- the project's own commands (`[project.scripts]`, `[tool.poetry.scripts]`),
  run with `uv run <name>`
- `test`, which runs pytest, if the project uses pytest and has no `test` of
  its own

The tool is uv, poetry or pdm depending on the lockfile, or on a
`[tool.poetry]`, `[tool.pdm]` or `[tool.hatch.envs]` section; otherwise uv.
Even with no tasks, `run sync` or `run add httpx` go to that tool.

**Without a pyproject.toml**, requirements files give install tasks.
`requirements.txt` gives `install`; `requirements-dev.txt` or
`dev-requirements.txt` gives `install:dev`. They run with the project's
`.venv` (or `venv`), so packages stay out of your system Python:

```sh
run install:dev    # → .venv/bin/python -m pip install -r requirements-dev.txt
run test           # → .venv/bin/python -m pytest
run freeze         # → .venv/bin/python -m pip freeze
```

With no virtualenv, `run help` says so and `python3` is used. Create one with
`python3 -m venv .venv`.

</details>

<details>
<summary><b>Rust</b> (Cargo.toml)</summary>

You get the common cargo commands (`build`, `check`, `test`, `run`, `bench`,
`doc`, `fmt`, `clippy`, `clean`, `update`) and three shortcuts, listed
separately in `run help`:

```sh
run lint       # → cargo clippy
run fix        # → cargo clippy --fix
run release    # → cargo build --release
```

Aliases from `.cargo/config.toml` (in the project, its parent folders or
`~/.cargo`) are listed too. An alias named `lint` or `release` replaces the
shortcut.

To pass arguments to your program, put them after `--`:
`run run -- --port 8080`.

</details>

<details>
<summary><b>Go</b> (go.mod)</summary>

You get `build`, `test`, `run`, `vet`, `fmt`, `generate` and `tidy` (for
`go mod tidy`). Each `tool` declared in go.mod (Go 1.24+) is a task under its
short name: `run stringer` runs `go tool golang.org/x/tools/cmd/stringer`.

There are also two shortcuts, listed separately in `run help`. A tool in go.mod named `dev` or `lint` replaces
the shortcut.

```sh
run dev        # → go run .
run lint       # → go vet
```

Go commands run in your current folder, so `run test` in a subpackage tests
that package.

</details>

<details>
<summary><b>Java</b> (Maven, Gradle)</summary>

**Maven** gives the lifecycle phases (`clean`, `compile`, `test`, `package`,
`verify`, `install`). `run` starts the app with the Spring Boot plugin
(`spring-boot:run`) or the exec plugin (`exec:java`). With Quarkus, `dev` runs
`quarkus:dev`.

**Gradle** gives `build`, `assemble`, `test`, `check` and `clean`. `run`
starts the app with the `application` plugin (`run`) or Spring Boot
(`bootRun`). With Quarkus, `dev` runs `quarkusDev`. Other Gradle tasks work
too, they just aren't listed, because asking Gradle for them takes seconds.
Gradle commands run in your current folder, so in a subproject they run its
tasks.

Both use the project's wrapper (`mvnw`, `gradlew`) when there is one.

</details>

## Development

```sh
cargo test                     # unit and end-to-end tests
cargo run -- help              # run it from source
cargo build --release          # target/release/run
```

To publish a release and update the Homebrew formula, see
[RELEASING.md](RELEASING.md).
