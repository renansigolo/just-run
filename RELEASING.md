# Releasing

Pushing a version tag runs [the release workflow](.github/workflows/release.yml), which:

1. checks that the tag matches the `version` in `Cargo.toml`
2. builds `run` for macOS (Apple Silicon and Intel) and Linux (x86_64 and ARM,
   statically linked)
3. publishes them as a GitHub release, each with a `.sha256` checksum file
4. writes the Homebrew formula from those checksums, attaches it to the
   release as `just-run.rb`, and commits it to your tap

Users then install with `brew install renansigolo/tap/just-run`.

## One-time setup

1. **Create the tap**, a public repository whose name starts with `homebrew-`.
   `renansigolo/homebrew-tap` is what makes `brew install renansigolo/tap/just-run`
   work:

   ```sh
   gh repo create renansigolo/homebrew-tap --public --add-readme
   ```

   To use a different name, set a repository variable `HOMEBREW_TAP_REPO` (for
   example `renansigolo/homebrew-tools`) on the just-run repository.

2. **Let the workflow push to the tap.** Create a
   [fine-grained token](https://github.com/settings/personal-access-tokens/new)
   with access to the tap repository only and the **Contents: Read and write**
   permission. Save it as a secret on the just-run repository:

   ```sh
   gh secret set HOMEBREW_TAP_TOKEN --repo renansigolo/just-run
   ```

   Without this secret the release still works, but you copy `just-run.rb` from
   the release into the tap's `Formula/` folder yourself.

## Each release

1. Set the new version in `Cargo.toml`, then run `cargo build` so
   `Cargo.lock` picks it up. Commit both.
2. Tag and push:

   ```sh
   git tag v0.2.0
   git push origin main v0.2.0
   ```

3. When the workflow finishes, check the installed formula:

   ```sh
   brew update
   brew install renansigolo/tap/just-run   # or: brew upgrade just-run
   brew test just-run
   run help
   ```

If a build fails, fix it, delete the release and the tag
(`gh release delete v0.2.0 --cleanup-tag`), and tag again.

## Checking a formula by hand

`packaging/homebrew-formula.sh` is the script the workflow uses. Run it on a
folder of `.sha256` files to see the formula a release would get:

```sh
gh release download v0.2.0 --pattern '*.sha256' --dir /tmp/sums
packaging/homebrew-formula.sh 0.2.0 renansigolo/just-run /tmp/sums
```
