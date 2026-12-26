# Contributing to mcview

Thanks for looking. You do not need to know the whole project to help: a wrong answer from
mcview on your own code, with a small example, is one of the most useful things you can send.

## Ways to help

- **Report a wrong answer.** Use the "Wrong answer" issue form.
- **Take a [good first issue](https://github.com/mcalza96/mcview/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22).**
  Comment on it first so two people do not do the same work.
- **Propose something bigger.** Open an issue before writing code. It saves you from building
  something that does not fit.

## Set up

You need stable Rust and Git. Some tests convert diagrams to PNG and use `rsvg-convert`:

- Debian or Ubuntu: `sudo apt-get install librsvg2-bin`
- macOS: `brew install librsvg`
- Windows: see the install step in `.github/workflows/ci.yml`

```bash
git clone https://github.com/<you>/mcview
cd mcview
git remote add upstream https://github.com/mcalza96/mcview
cargo build -p mcview-cli
target/debug/mcview --orient crates/graph
```

## Where things are

| Folder | What it does |
|---|---|
| `crates/extract` | Reads source files (Python, TypeScript, Rust, Go) and produces facts |
| `crates/facts` | The shared data types and the configuration |
| `crates/graph` | Joins those facts into a graph and resolves names |
| `crates/index` | Cache and project index |
| `crates/views` | Computes each answer from the graph |
| `crates/cli` | The commands, the MCP server and the agent hooks |
| `xtask` | The project's own checks |

Some comments and internal messages are in Spanish. Write yours in English; you do not need to
translate the existing ones.

## Make a change

1. Create a branch from the current `main` of this repository, not from an old copy in your fork:

   ```bash
   git fetch upstream
   git switch -c my-change upstream/main
   ```

2. Add a test that fails without your change.
3. Run the tests of the crate you touched, for example `cargo test -p mcview-extract`.
4. Before opening the pull request, run the full check, the same one CI runs:

   ```bash
   git fetch origin
   cargo run --quiet -p xtask -- .
   ```

Keep one change per pull request. If the change is visible to users, describe it in the pull
request and we will help place it in the changelog.

### If a golden file changes

Files under `crates/*/tests/golden/` are snapshots of mcview's output. If your change alters one
on purpose, regenerate it and name the file in the commit message, with the reason:

```bash
MCVIEW_BLESS=1 cargo test -p <crate> --test <test>
```

The `views` tests link as one program (`crates/views/tests/it/`), so there
`<test>` is the module filter instead: `cargo test -p mcview-views --test it <module>`.

If you did not expect it to change, that is a result worth looking at, not a file to update.

## Using AI tools

You may use them. You are responsible for what you send: read it, run it, and be ready to explain
it. Say in the pull request which parts you did not verify yourself.

## Review

A maintainer reviews every pull request. First-time contributors may need a maintainer to approve
the CI run. If you get no answer in a week, please comment on the pull request.
Pull requests that touch sensitive files (agent instructions, CI, build scripts, manifests, `xtask/`)
get a red check listing them when the author is not the maintainer — it only means an extra look at
those files, and naming the change in the pull request description helps the reviewer.

By contributing, you agree that your work is released under the [MIT license](LICENSE).
