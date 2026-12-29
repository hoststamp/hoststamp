# Development

## Project Commands

```sh
cargo check --all-targets
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
node --test crates/hoststamp-ux/tests/*.test.js
cargo llvm-cov --all-targets --locked --summary-only --fail-under-lines 90
cargo build --release --locked
docker build -t hoststamp:dev .
mise run docker-smoke
```

The same local checks are available through `mise`:

```sh
mise install
mise run check
mise run ci
```

Run individual `mise` tasks when you only need one check. Tool versions are
pinned in `mise.toml` and locked in `mise.lock`.

When updating pinned tools, refresh the lockfile for every supported developer
platform:

```sh
mise run lock-tools
```

That task keeps `linux-x64`, `macos-arm64`, and `macos-x64` checksums in
`mise.lock` for tools that publish platform artifacts, so locked installs can
verify those downloads on Linux and Mac machines.

### Updating Rust

Development, CI, and native release builds use the Rust pin in `mise.toml`.
When Dependabot updates the builder in `Dockerfile`, check the compiler in
that exact image, even if only the digest changed:

```sh
image=$(awk '$1 == "FROM" && $4 == "builder" {print $2}' Dockerfile)
docker run --rm "$image" rustc --version
```

Use the full `major.minor.patch` version in both the builder tag and
`mise.toml`. Keep the matching image digest. Refresh the lockfile and run
the same version check as the Docker pull request job:

```sh
MISE_TRUSTED_CONFIG_PATHS=$PWD mise run lock-tools
sh scripts/check-rust-version.sh
```

Commit `Dockerfile`, `mise.toml`, and `mise.lock` together.

## Local Dev Loop

Use the watched dev server when working on the API or local UX:

```sh
mise run dev
```

The task runs `cargo run -p hoststamp -- serve` under `watchexec` and restarts
the server whenever Rust source or Cargo metadata changes. The wrapper in
`scripts/dev-env.sh` uses the throwaway SQLite database at
`target/dev/hoststamp.db`, creates local admin and token-hash key files under
`target/dev/` when they are missing, and sets
`HOSTSTAMP_UX_STATIC_DIR=crates/hoststamp-ux/static` so the debug server reads
the admin HTML, CSS, and JavaScript from disk on each request. Edits to those
files automatically reload the browser. The admin bearer token for the browser
prompt is stored at `target/dev/admin-token`. To print the current local token:

```sh
mise run dev-token
```

Two narrower server loops are also available:

```sh
mise run dev-api
mise run dev-ux
```

Stop the dev server before resetting its local state:

```sh
mise run dev-reset
```

For a fast compile-only feedback loop, run:

```sh
mise run check
mise run watch-check
```

Production builds still embed the admin shell from
`crates/hoststamp-ux/static/` and keep a strict content security policy. The
disk-served path is debug-only, so the release binary does not depend on loose
asset files or the live-reload script.

## Worktrees

Give each change its own worktree, branch, and pull request, started from
`origin/main`. Keep the main checkout on `main` and use it for planning and
triage, not edits.

You need [mise](https://mise.jdx.dev) and
[BindPort](https://github.com/bindport/bindport).
[Paseo](https://github.com/getpaseo/paseo) is optional. Run this once in the
main checkout before you create a worktree:

```sh
mise trust
scripts/setup-worktree.sh
```

The script installs the pinned tools and fetches dependencies. In a new
worktree it reuses the main checkout's `mise trust` approval only when
`mise.toml` is identical. If the file differs, review it and run `mise trust`
yourself.

Paseo runs the script for you. Without Paseo:

```sh
git fetch origin
git worktree add -b feat/cli-example ../hoststamp-cli-example origin/main
cd ../hoststamp-cli-example
scripts/setup-worktree.sh
```

Paseo runs the setup command from the branch it checks out. Review a pull
request from a fork before opening it in a worktree.

### Ports

`mise run dev` listens on `127.0.0.1:8080`, so only one copy can run at a time.
To run a server in each worktree, let BindPort assign the port:

```sh
bindport run web
bindport port web
```

Each worktree keeps its port across restarts, and has its own database and
tokens in `target/dev/`. Edits to the UX files reload the browser. Restart the
server after a Rust change.

BindPort identifies a worktree by its path and branch, so renaming the branch
changes the port.

`mise run docker-smoke` can also run in several worktrees at once. Each run
tests the image it built and Docker picks the port. The image builds wait for
each other because they share a build cache.

### Paseo scripts

| Script | What it does |
| --- | --- |
| `web` | Runs the API and UX server on the worktree's BindPort port |
| `check` | Checks formatting and runs Clippy |
| `test` | Runs the Rust and UX JavaScript tests |
| `ci` | Runs the full local CI, one worktree at a time |

`ci` needs `flock`, which macOS does not include. Use `mise run ci` there.

### Keep the scope small

| What you found | What to do |
| --- | --- |
| An unrelated bug or cleanup | Open an issue or start another worktree |
| A problem that blocks this change | Fix it in its own pull request, merge that, then update this branch |
| The change is larger than expected | Split it and merge the part that stands alone first |

Dependabot branches follow the same rule. They contain the update and only the
changes needed to make it work.

Keep one open pull request at a time for changes to the database schema in
`crates/hoststamp-core/src/storage.rs`. Expect conflicts when two branches change
`Cargo.lock` or `mise.lock`.

### Post-merge cleanup

1. Confirm that the pull request is merged and that `git status --short` prints
   nothing in its worktree. If it lists files, stop and ask.
2. Archive the Paseo workspace, or run `git worktree remove <path>`. This also
   deletes the worktree's build output, which can reach several gigabytes.
3. In the main checkout, update `main` and delete the branch:

   ```sh
   git fetch --prune
   git merge --ff-only origin/main
   git branch -d <branch>
   ```

If `git branch -d` refuses, the branch may have commits that are not in `main`.
Check before forcing it.

`stale` entries in `bindport status` are expected after a server stops. Do not
run `bindport clean` as part of cleanup, because it covers every project on the
machine.

## Development Database

`.cargo/config.toml` points everything Cargo starts at `target/dev/hoststamp.db`,
the same throwaway database that `mise run dev` uses. Commands such as
`cargo run -p hoststamp -- generate` therefore cannot change your real profiles
or advance their counters, and each worktree has its own data.

- To use another database, pass `--database-url` or set
  `HOSTSTAMP_DATABASE_URL`. `storage.url` in a config file does not override the
  Cargo setting, because environment variables take precedence.
- Running `target/debug/hoststamp` or `target/release/hoststamp` directly skips
  the setting and uses your real database.
- `mise run dev-reset` and `cargo clean` delete the development database.
- Only the database is separate. Cargo commands still read your user config file,
  and `config init` still writes to it.

## Updating the dictionary

The embedded dictionary is `crates/hoststamp-core/data/artifact.json`. It comes
from `output/artifact.json` in the
[dictionary-normalizer](https://github.com/hoststamp/dictionary-normalizer)
repository, whose README explains how to build and validate one. To install an
artifact, pass its path:

```sh
mise run dictionary-update <path-to-artifact.json>
```

The task builds Hoststamp against the artifact, which runs the validation in
`crates/hoststamp-core/build.rs`. If that passes, it replaces the embedded copy
and regenerates `THIRD-PARTY-NOTICES.md` and the category table in
`docs/dictionaries.md`. If it fails, no tracked file changes. `cargo test` fails
when either generated file does not match the embedded artifact.

Review the diff before you commit. Stored profiles refuse to generate names when
their dictionary version, blocklist version, or word pools change. See
[Dictionaries](./dictionaries.md).

## Crate Layout

The workspace is split so applications can reuse Hoststamp without running it
as a microservice:

| Crate | Purpose |
| --- | --- |
| `hoststamp-core` | reusable generator, dictionary, profile, storage, config, auth, and notices code |
| `hoststamp-api` | Axum API server routes and serving helpers |
| `hoststamp-ux` | local UX shell assets and route handler |
| `hoststamp` | CLI binary that composes the core, API, and UX crates |

## Automation

CI validates formatting, clippy, tests with coverage, release builds,
third-party notice drift, workflow syntax, dependency advisories, secret leaks,
filesystem vulnerability/misconfiguration scans, and the Docker image. Pull
requests run a fast amd64 Docker smoke build and start the image with hardened
runtime flags. Cargo audit and Dependabot also run weekly. Release preparation,
stable tags, and nightly images are documented in
[Release](./release.md).

## Commit Messages

Use Conventional Commit-style subjects:

```text
<type>: <imperative summary>
```

Common prefixes:

- `docs`: documentation and repo guidance
- `feat`: user-facing features
- `fix`: bug fixes
- `ci`: CI and release automation
- `build`: build system, packaging, and dependency tooling
- `deps`: dependency updates
- `docker`: Docker image and base image updates
- `test`: tests and test infrastructure
- `refactor`: behavior-preserving code changes
