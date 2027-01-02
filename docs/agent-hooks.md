# Agents: when to ask, and the hooks that ask for them

## For agents: three moments, and evidence in every ticket

An agent loses the repository twice: when the session starts, and every time its context is
compacted. And it is about to write code at the moment it knows least about what is already
there. mcview is built for those three moments:

| moment | what the agent runs | what it gets |
|---|---|---|
| session start | `mcview` and `mcview --map` (or the `SessionStart` hook) | where the system goes, and whether the numbers are credible |
| after a compaction | the hook's reminder, then `mcview --orient TARGET --no-twins` on the areas in play | the users and dependencies the compaction erased |
| before a ticket | `mcview --orient TARGET --flow`, `mcview --exists FILE`, `mcview --duplicates TARGET`, `mcview --locks` | proof that it searched for duplicates and read the architecture before changing anything |

The third moment leaves a trace. A ticket that changes code carries an **mcview evidence**
block: each command and its pasted output, plus what mcview did not resolve and how that was
covered instead. A structural figure in a ticket ("N callers", "reaches K symbols") comes from
the query on the exact symbol, never from a grep of importers. The skill
(`skills/mcview/SKILL.md`, "Ticket evidence") has the block to copy.

Why the block and not a promise: the case that prompted it is in
[design-notes.md](design-notes.md).

## The pre-write gate

Detecting duplication means cleaning it up later; the gate is about it not happening. The query
behind it is the CLI's `--exists` (MCP `mcview_exists`): it checks a candidate file against the
index by name and by shape before the code reaches disk. It reads Python, TypeScript, Rust and
Go; pass `--lang ID` when the extension does not say which. The write hook asks it on its own
only for new Python files; for the other languages the agent asks it.

```bash
mcview --reindex          # build the cache
mcview --exists crates/cli/src/main.rs
```

The shape threshold (0.75 in `crates/views/src/exists.rs`) loses recall deliberately: lower would
catch more real duplication but fire far more often, and a gate that always shouts becomes
invisible. It is fixed: `[duplicates] jaccard_threshold` moves `--duplicates`, not this query.
`[duplicates] exclude` and `min_statements` do apply here.

## Agent hooks: orientation before the first read or edit

An agent that has mcview installed still has to remember to ask. `mcview hook` removes that
step: wired as a hook, it puts the orientation in front of the agent at the moment it reads or is
about to change a file.

| moment | what the agent gets |
|---|---|
| session start | a short guide: the index exists, which commands to use before writing code |
| first read of each file in a session | the same orientation an edit gets: who uses the file, what it depends on, same-name copies in other files; once per file, shared with the edit hook (a file oriented on read is not repeated on edit) |
| first opencode `grep` search inside a single file in a session | the same orientation a first read gets, appended to the search result; once per file, shared with the read and edit hooks; folder searches, a missing `path` and a missing file stay quiet and do not ask the binary |
| first edit of each file in a session | who uses the file, what it depends on, same-name copies in other files, liveness only when something is dead or weak, the caveat on the first orientation of the session |
| before a shell command that will write a file (`sed -i`, `>`, heredocs, python) | the same orientation for the files it will write that the session has not seen yet, up to three in one reply |
| before a terminal command that reads a code file (`cat`, `head`, `sed -n`, `grep`, `rg`, ...), when it writes nothing to orient | the same orientation for the code files it will read that the session has not seen yet, up to three in one reply, once per file and shared with the read and edit hooks; a write in the same command still wins |
| writing a new Python file | what already exists with that name or shape (`--exists`) |
| after a compaction | one line naming the files already oriented (at most 10, the latest), then they are shown again on their next edit, since the earlier context is gone |
| after a shell command that changed a file (`sed -i`, a heredoc, a script) | the orientation of the most recent file it changed, found with git (shell edits skip the edit tools, so the pre-edit hook never sees them) |

`PreCompact` prints nothing: it cannot add context to the model, so the reminder is delivered by
the `SessionStart` that follows the compaction.

The rules that keep it out of the way:

- **Fail-open.** Any error, no `mcview.toml`, no index, or a view slower than
  `MCVIEW_HOOK_TIMEOUT_MS` (default 3000) prints nothing and the edit goes on. The hook never
  blocks a tool and never builds the index; run `mcview --reindex` once.
- **Once per file per session**, at most 1500 characters. The caveat rides on the first
  orientation of the session only (the session guide already carries it);
  `MCVIEW_HOOK_VERBOSE=1` brings back the full format: the liveness line always and the caveat
  on every orientation; `MCVIEW_HOOK_READS=0` turns the read hooks off (the `Read` tool,
  terminal reads and opencode single-file searches; edits and shell writes still orient). What
  a session was already shown lives in `.mcview/hooks/`.
- **Fast after the first time.** Each orientation is stored in `.mcview/hooks/orient/` next to
  the index and served without opening it (about 20 ms instead of 0.5 s or more) while the index
  is unchanged, or for `MCVIEW_HOOK_CACHE_SECS` (default 600) after it changed: while an agent
  edits, the index changes all the time, but who uses a file hardly does. The session start
  brings the index up to date in a background process, so the first edit does not pay for it.
- **Right after an edit.** When files changed since the index was built, the orientation comes from
  the last complete index and says so: "From the index before the latest edits; being updated."
  The index is brought up to date in the background, one process at a time in each repository.
  Only the hook answers this way: the terminal and MCP always read the latest edits. Windows has
  no such index to answer from: there the hook updates it first, within its time limit.
- **Worktrees.** `.mcview/` is local state: when mcview creates it, it writes
  `.mcview/.gitignore` containing `*`, so git ignores it and a new worktree has no index. There the hook
  reads the main checkout's index (found with `git rev-parse --git-common-dir`). When your copy
  of the file differs from the indexed one, it drops from the orientation the symbols whose name
  no longer appears in your copy and the note says how many are gone, or that the file exists
  only in the worktree. A worktree with its own index uses it.

`mcview setup` installs these hooks by default for each agent it detects, merged into each
agent's config with a backup; `mcview setup --no-hooks` leaves them out, and `--hooks` is still
accepted and changes nothing. A step that fails (an unreadable config, say) does not stop the
others, and the installed Codex hooks still have to be approved with `/hooks`.

One entry serves every harness: `mcview hook` reads the event as JSON on stdin and replies in the
shape Claude Code reads. Print the config for yours and merge it by hand:

```bash
mcview hook --setup claude     # for ~/.claude/settings.json or <project>/.claude/settings.json
mcview hook --setup grok       # for ~/.grok/hooks/mcview.json
mcview hook --setup opencode   # a plugin for ~/.config/opencode/plugin/mcview.js
```

Grok also reads the hooks in `~/.claude/settings.json`, so install them in one of the two places,
not both. Claude Code resets what was shown on the `SessionStart` that follows a compaction, so
its setup has no `PreCompact`; Grok's compaction never fires `SessionStart`, so its setup uses
`PostCompact`. Grok shows a `SessionStart` reply to you, not to the model, so there the read, edit
and shell hooks add the context. The opencode plugin appends the orientation to the result of the
read, single-file `grep` search, edit or shell command (opencode plugin API v2) and, after a
compaction, orients each file
again. On opencode 2.6.4 and later it also adds the session-start guide: the plugin asks
`mcview hook` for its `SessionStart` reply once per session and adds that same text to the system
prompt of every request (asking again could change the text and break the model cache), which
also lets the binary refresh the index in the background. It does not add the line that names the
files already oriented after a compaction; on an opencode without the `context` hook it adds no
guide and the rest of the plugin still works. If the opencode service does
not see your shell's `PATH`, set `MCVIEW_BIN` to the binary's path.
The plugin also makes `edit` take a list of changes in one or several files, each still made by
opencode's own `edit`, and one orientation covers all of them. `MCVIEW_EDIT_LIST=0` in the
environment of that service leaves `edit` as opencode defines it. Set it if another plugin of yours
allows or blocks edits by their path: in a list the path is in `input.edits[].path`, not in `input.path`.
