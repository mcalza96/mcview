# First time in a repository: from zero to one reliable answer

Run these steps in order and skip each step that is already done. Before
installing anything or touching an agent's configuration (the skill folder,
the MCP registration, the hook), show the user exactly what will change —
the commands and the paths — and ask for permission. Reading and measuring
changes nothing and needs no permission.

## 1. Installed and current?

```bash
mcview --version
```

Done looks like: a version number on screen. If the shell cannot find the
command, install it with the one-liner in `references/instalar.md` (it
downloads the release for this system, verifies its `sha256` and installs
into `~/.local/bin` unless a prefix says otherwise); show that command and
the target folder first, then re-run `mcview --version`.

```bash
mcview update --check
```

Done looks like `is up to date`. If it reports an update available, propose
`mcview update` (see "Update" below) and ask before running it.

## 2. The skill, in this agent

```bash
mcview skill --setup claude   # or codex | opencode | grok
```

Done looks like the path of the copy it wrote (personal folder by default;
add `--project` only if the user wants it in this repository alone). A copy
modified by hand is not overwritten: if the output says so, propose
`mcview skill --setup <agent> --force` and wait for the user's OK.

## 3. A config: `mcview.toml`

```bash
mcview --map
```

If this says it could not find `mcview.toml`, derive one and read it before
measuring anything:

```bash
mcview --init
```

`--init` writes `./mcview.toml` in the current directory — never a named
variant (`mcview.<project>.toml`) and never a `--config` path; copy the
result there if the user pins one of those. Every root says where it came
from. Roots it could not decide are written as commented candidates: those
are the user's to judge, not yours to uncomment silently.

## 4. Are the roots credible?

This is the only step the user has to decide, and the one that most often
ruins the numbers. Judge it with concrete signals, in this order:

1. **Read `mcview.toml`.** Ask the user about each commented candidate and
   about any root whose provenance does not match how the project starts.
   Apply what they decide; the file is theirs.
2. **Root count vs file count** (`mcview`, the census). If they are close,
   whole directories were declared: when everything is an entrance, there
   is no "how do you get in".
3. **`DEAD_CANDIDATE` count.** Hundreds in a healthy repository usually
   mean missing roots (often a registration decorator `--init` did not
   see). Zero in an old repository usually means too many roots.
4. **`mcview --map`.** Does the mass look like your system? If something
   marginal tops it, ask what an edge means in this codebase before
   reading any mass.

Then finish with a question whose answer the user already knows:
`mcview --orient <X>` for something they use every day must agree with
what they know. If it does not, fix the roots and measure again from signal 2.
The step ends when those four signals and the known answer fit.

## 5. The MCP server, registered and answering

Register `mcview --mcp` in the agent being used, with the block for that
agent in `references/instalar.md` (identical to the README's). Then verify
without opening the agent:

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | mcview --mcp
```

Done looks like a JSON object listing the tools. If the shell cannot find
the binary, fix the install (step 1), not the registration. If the list
answers but the agent shows no `mcview` tools, the registration did not
land: re-check the block for that agent, and restart the agent so it
re-reads its configuration.

## 6. The hook (optional)

```bash
mcview hook --setup claude   # or grok | opencode
```

This only prints the block and says which file it goes in; it writes
nothing. Merge it there, keeping what the file already has, with the same
permission as step 5. The hook only orients the first read or edit of each
file; it does not replace steps 3–5.

## Update

`mcview update --check` only reports; it installs nothing.
`mcview update` installs the latest release (`sha256` verified, replaced
atomically). A binary that came from cargo or a package manager is not
overwritten: the output says where it came from, and that tool is how it
gets updated. Run it when the user asks, when `--check` offers a release,
or when a zero-to-one setup behaves like an older binary.

After an update, two restarts matter, and neither happens by itself:

- **Restart every open MCP server** (usually by restarting the agent):
  until then it keeps answering with the previous binary.
- **Start a new session** so the agent reloads the skill: `update`
  refreshes the intact copies it installed and renews the global opencode
  plugin when it is from an earlier published version (with a backup), and
  names what was modified by hand, which it leaves alone. Replace those
  only with the user's OK: a skill copy with
  `mcview skill --setup <agent> --force`, the plugin with `mcview setup`.

## When mcview does not answer

Work from the outside in: `mcview --version` (installed?), then
`mcview --map` in the repository (config present and roots credible, step
3–4), then the `tools/list` line above (the server itself). A missing
config error from any tool means step 3, in that repository — the server
cannot write configs from inside a call.
