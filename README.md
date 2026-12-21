# Just Run

A simple runner to streamline the muscle memory when running task's commands.

Every project keeps its tasks somewhere different: `npm run`, `make`, `just`,
`deno task`, `composer run-script`, `uv run poe`, `cargo`, `go`. `run` finds
the task file for you and calls the right tool, so `run test` works whatever the project uses.

```console
$ run help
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

## Requirements

- The tool for each task file you use (`npm`/`pnpm`/`yarn`/`bun`, `make`,
  `just`, `deno`, `composer`, `uv`/`poetry`/`pdm`/`hatch` or `pip`, `cargo`,
  `go`, `mvn` or `gradle`). A project's `mvnw` or `gradlew` is used when it has
  one.
  `run` only calls them and does not install them.

`run` itself is a single binary with nothing else to install.

## Install

### Homebrew (macOS and Linux)

```sh
brew install renansigolo/tap/just-run
```

This installs the `run` command. `brew upgrade just-run` updates it.

### From source

With [Rust](https://rustup.rs) installed, from a copy of this repository:

```sh
cargo install --path .
```

This builds `run` into `~/.cargo/bin`, which the Rust installer puts on your
`PATH`.

### Check that it works

```sh
run help
```

If you get `command not found: run`, open a new terminal. With Homebrew, also
check that `brew shellenv` is in your `~/.zprofile`.

### Using a different name

The command uses whatever name you run it by, for example in its help
output. To call it `jr`, link it under that name from a folder on your `PATH`:

```sh
mkdir -p ~/.local/bin
ln -s "$(command -v run)" ~/.local/bin/jr
```

`~/.local/bin` is often not on your `PATH`, including by default on macOS. If
`jr help` says `command not found`, add this line to your `~/.zshrc` (zsh, the
macOS default) or `~/.bashrc` (bash), then open a new terminal:

```sh
export PATH="$HOME/.local/bin:$PATH"
```

Avoid names your shell already uses: in zsh, for example, `r` is a built-in
command and runs instead of `run`.

### Uninstall

```sh
brew uninstall just-run      # if you installed with Homebrew
cargo uninstall just-run     # if you installed from source
```

## Usage

```sh
run help                  # list the tasks in this project (also: ls, list, -h, --help, or no arguments)
run <task> [args...]      # run a task, passing any extra arguments to it
run <source>:<task>       # run a task from a specific task file
run <command> [args...]   # not a task? it's passed to the project's tool (see below)
run <file> [args...]      # run a script with the interpreter for its extension
```

Before starting a task, `run` prints the command it calls (for example
`→ make -f Makefile build`). It exits with the task's own exit code, so it
works in scripts and CI.

### Where tasks come from

`run` looks in the current folder for these files. If there are none, it
checks each parent folder in turn and uses the first one that has any. Tasks
run in that folder, except Python, cargo and go commands, which run in your
current folder because those tools find their project file themselves (so
`run test` in a Go subpackage tests that package).

| Source     | Files                                         | Runs                                                            |
| ---------- | --------------------------------------------- | --------------------------------------------------------------- |
| `npm`      | `package.json` (`scripts`)                    | `npm run <task> -- <args>`, `pnpm run`, `yarn run` or `bun run` |
| `make`     | `GNUmakefile`, `Makefile`, `makefile`         | `make -f <file> <task> <args>`                                  |
| `just`     | `justfile`, `Justfile`, `.justfile`           | `just --justfile <file> <task> <args>`                          |
| `deno`     | `deno.json` (`tasks`)                         | `deno task <task> <args>`                                       |
| `composer` | `composer.json` (`scripts`)                   | `composer run-script <task> -- <args>`                          |
| `python`   | `pyproject.toml`                              | see below                                                       |
| `pip`      | `*requirements*.txt`                          | see below                                                       |
| `cargo`    | `Cargo.toml`                                  | `cargo <task> <args>`                                           |
| `go`       | `go.mod`                                      | `go <task> <args>`                                              |
| `maven`    | `pom.xml`                                     | `./mvnw <goal> <args>` or `mvn`                                 |
| `gradle`   | `build.gradle(.kts)`, `settings.gradle(.kts)` | `./gradlew <task> <args>` or `gradle`                           |

**Package manager:** for `package.json`, `run` uses the `packageManager` field
if there is one. Otherwise it uses the lockfile it finds (`pnpm-lock.yaml`,
`yarn.lock`, `bun.lock`/`bun.lockb` or `package-lock.json`), also checking
parent folders so packages in a monorepo use the root's lockfile. If it finds
neither, it uses `npm`.

**Python:** a `pyproject.toml` adds:

- [Poe the Poet](https://poethepoet.natn.io) tasks (`[tool.poe.tasks]`), run
  with `uv run poe <task>` (or `poetry run poe`, and so on)
- PDM scripts (`[tool.pdm.scripts]`), run with `pdm run <task>`
- Hatch scripts (`[tool.hatch.envs.<env>.scripts]`), run with `hatch run
  <task>`; scripts outside the default environment are named `<env>:<task>`
- the project's own commands (`[project.scripts]`, `[tool.poetry.scripts]`),
  run with `uv run <name>`
- `test`, running `uv run pytest`, when the project uses pytest (a
  `[tool.pytest.ini_options]` section, a `pytest.ini` or `conftest.py`, or
  pytest in its dependencies) and doesn't define its own `test`

The tool is found from the lockfile (`uv.lock`, `poetry.lock` or `pdm.lock`,
also in parent folders), then from a `[tool.poetry]`, `[tool.pdm]` or
`[tool.hatch.envs]` section. If there's neither, it's uv. A `pyproject.toml`
with no tasks still counts, so `run sync` or `run add httpx` reach uv.

**Requirements files:** in a folder with no `pyproject.toml`, any `.txt` file
whose name contains `requirements` adds an install task: `requirements.txt`
gives `install`, and `requirements-dev.txt` or `dev-requirements.txt` give
`install:dev`. `test` runs pytest when a requirements file lists it (or there's
pytest config). Everything runs with the project's virtualenv, so packages
don't end up in your system Python:

```sh
run install:dev    # → .venv/bin/python -m pip install -r requirements-dev.txt
run test           # → .venv/bin/python -m pytest
run freeze         # → .venv/bin/python -m pip freeze
```

`run` looks for `.venv`, then `venv`, in the project folder. If there's neither,
it uses `python3` from your `PATH` and says so in `run help`; create one with
`python3 -m venv .venv`. These commands run in the project folder, so paths in
`-r` lines work from anywhere inside it.

**Cargo:** a `Cargo.toml` adds the common cargo commands as tasks (`build`,
`check`, `test`, `run`, `bench`, `doc`, `fmt`, `clippy`, `clean`, `update`),
so `run test` runs `cargo test`. It also adds any aliases from
`.cargo/config.toml` in the project, its parent folders and `~/.cargo` (or
`$CARGO_HOME`). To pass arguments to your program, put them after `--`:
`run run -- --port 8080`.

**Go:** a `go.mod` adds the common go commands as tasks (`build`, `test`,
`run`, `vet`, `fmt`, `generate`, and `tidy` for `go mod tidy`), so `run test
./...` runs `go test ./...`. It also adds each `tool` the go.mod declares
(Go 1.24+) under its short name, so `run stringer` runs
`go tool golang.org/x/tools/cmd/stringer`.

**Maven:** a `pom.xml` adds the lifecycle phases as tasks (`clean`, `compile`,
`test`, `package`, `verify`, `install`). With the Spring Boot plugin, `run`
runs `spring-boot:run` (or `exec:java` with the exec plugin), and with Quarkus,
`dev` runs `quarkus:dev`. Maven commands run in the folder with the `pom.xml`.

**Gradle:** a `build.gradle(.kts)` or `settings.gradle(.kts)` adds `build`,
`assemble`, `test`, `check` and `clean`. With the `application` plugin `run`
runs `run`, with Spring Boot it runs `bootRun`, and with Quarkus `dev` runs
`quarkusDev`. `run` doesn't ask Gradle for its full task list, because that
takes seconds; other tasks still work, as below. Gradle commands run in your
current folder, so in a subproject they run that subproject's tasks.

Both use the project's wrapper (`mvnw`, `gradlew`) from the project folder or a
parent folder, and `mvn` or `gradle` from your `PATH` if there's none.

Cargo, Go, Maven and Gradle are checked last, so a task with the same name in
another task file wins, including Python's.

**Task descriptions** in `run help` come from:

- **Makefile:** a `## description` after the target, or a `#` comment on the
  line above. Targets starting with `.` and pattern rules (`%`) are hidden.
- **justfile:** a `#` comment above the recipe. Recipes starting with `_` are
  hidden.
- **composer.json:** `scripts-descriptions`.
- **deno.json:** a task's `description`.
- **Cargo aliases:** the command they expand to.
- **Go tools:** the package path.
- **Poe, PDM and Hatch:** the task's `help` if it has one, otherwise its
  command.
- **Python commands:** the function they call.
- **Anything else:** the command itself.

### When two files have a task with the same name

The source listed first in `run help` wins (in the order of the table above).
The other one is greyed out in the help, and you can still run it with a
prefix:

```sh
run test        # runs the package.json script
run make:test   # runs the Makefile target
```

### Commands that aren't tasks

If the name isn't a task, `run` passes it and its arguments to the project's
own tool, so `run` works as an alias for it:

```sh
run add serde               # → cargo add serde            (in a Rust project)
run install                 # → pnpm install               (in a pnpm project)
run get golang.org/x/text   # → go get golang.org/x/text   (in a Go project)
run dependency:tree         # → ./mvnw dependency:tree     (in a Maven project)
run :app:dependencies       # → ./gradlew :app:dependencies (in a Gradle project)
run add httpx               # → uv add httpx               (in a uv project)
run --version               # → cargo --version
```

The tool is the first of npm (or pnpm, yarn, bun), deno, composer, the Python
tool (or pip), cargo, go, Maven and Gradle that the project uses. `run help` names it on its last line. `make` and `just`
are never picked this way, so in a project with a Makefile and a Cargo.toml,
`run tree` runs `cargo tree`.

To send a command to a particular tool, prefix it with the source, which also
works for `make` and `just`:

```sh
run cargo:tree         # → cargo tree       (when package.json would be picked)
run make:out/app.o     # → make -f Makefile out/app.o
```

Mistyped names are passed on too, and the tool reports the error. In a project with only a Makefile or
justfile, `run` reports an unknown task itself and suggests similar names.

### Running scripts

`run` followed by a file runs it with the interpreter for its extension, in any
folder, even one with no task files:

```sh
run test.sh            # → bash test.sh
run scripts/seed.py    # → .venv/bin/python scripts/seed.py
run tools/gen.ts -v    # → node tools/gen.ts -v
```

| Extension             | Runs with                                                   |
| --------------------- | ----------------------------------------------------------- |
| `.sh`, `.bash`        | `bash`                                                      |
| `.zsh`, `.fish`       | `zsh`, `fish`                                               |
| `.js`, `.mjs`, `.cjs` | `node`                                                      |
| `.ts`, `.mts`, `.cts` | `node` (Node 24+ runs TypeScript directly)                  |
| `.py`                 | the project's `.venv` or `venv` Python, otherwise `python3` |
| `.rb`, `.php`, `.pl`  | `ruby`, `php`, `perl`                                       |
| `.go`                 | `go run`                                                    |
| `.java`               | `java` (Java 11+ runs a source file directly)               |
| `.ps1`                | `pwsh -File`                                                |

The script runs in your current folder, and the path is used as you typed it.
A task with the same name still wins (a Makefile target called `build.sh`, for
example). If the file doesn't exist, `run` says so and doesn't pass it to the
project's tool.

### Examples

```sh
run dev                     # start the dev server, whatever the project uses
run test --watch            # extra arguments are passed to the task
run make:build VERSION=2    # pick the Makefile when names clash
run add react               # not a task: runs pnpm add react
run deploy.sh staging       # a script: runs bash deploy.sh staging
```

## Colour

Output is coloured when it goes to a terminal. Set `NO_COLOR=1` to turn colour
off, or `FORCE_COLOR=1` to keep it when piping.

## Development

```sh
cargo test                     # unit and end-to-end tests
cargo run -- help              # run it from source
cargo build --release          # target/release/run
```

To publish a release and update the Homebrew formula, see
[RELEASING.md](RELEASING.md).
