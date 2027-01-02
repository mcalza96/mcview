# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- In opencode, `edit` takes a list of changes in one or several files, each still made by
  opencode's own `edit`, and the plugin adds one orientation for all of them. To keep
  opencode's `edit`, set `MCVIEW_EDIT_LIST=0` in the environment of the opencode service. A plugin
  that allows or blocks edits by path must read `input.edits[].path`.

### Fixed

- `--orient` on a function also shows the blocks of it that are repeated in another function,
  which only `--duplicates` showed, and names the code on the other side instead of only the
  first name of the group. A twin is no longer lost when its file has many others.
  If more than 8 repeat, the terminal says how many it leaves out and `--json` has them all.
  `mcview_orient` with `twins` does the same. Files and modules answer as before.
- mcview no longer stops with "index out of bounds" on a Rust project where a function has the
  name of a type that mcview does not see, such as one created by a macro.
- Source files that git ignores inside a hidden folder, such as a compiled `.output`, are no
  longer part of the project. `--diff` counted them as new code and as duplicates, and
  `--orient` listed them as copies. A hidden folder that git does not ignore stays in, as
  before, and so does one that `mcview.toml` names, and everything in a project without git.
- In `--locks`, `--propose` and the `mcview_locks` tool, a bare name is that symbol, as in
  `--sequence`, and no longer every symbol of its file. `requires = "guard"` could pass
  without checking anything when `guard` was in the same file as one of the ends;
  `cannot_reach` could fail for a path that starts or ends at a neighbour.
  **A lock written with a bare name can change its verdict, and the exit code of `--locks`
  with it.** If one changes and you meant another symbol, write it as `file::symbol`; if
  you meant the whole file, write its path. Locks written with a path, a module or
  `file::symbol` keep their verdict.
- The block that `--propose` gives to paste names the step as `file::symbol` when its bare
  name would not pass, as when another symbol has the same name.
- `mcview_locks` returns `exit_code`, the code `--locks` exits with. Before, a badly
  written lock made the terminal exit 1 while the MCP answer only said `"broken": 0`.
  `--help` now says that a badly written lock exits 1 too.
- `--check-dead` no longer answers "no references" when it read nothing. If `--root` does
  not exist, is not a folder, cannot be opened or has no file this check reads, it is now
  an error and the exit code goes from 0 to 2. The message goes to stderr; with `--json`,
  stdout carries `{"error": "…"}`. With at least one file read, nothing changes.

### Changed

- `--help`, the skill and the docs tables name fewer commands: the ones used while working on a
  change. Nothing was removed: the others still answer as before and `docs/commands.md` names
  them in its last section.
- The MCP server lists 7 tools instead of 15: `mcview_orient`, `mcview_exists`, `mcview_diff`,
  `mcview_process`, `mcview_status`, `mcview_duplicates` and `mcview_init`. A client that calls
  one of the other eight by name still gets its answer.
- Before a console command that reads or writes several code files, the agent hook orients up
  to three that the session has not seen yet, in one reply of the usual size, and no longer only
  the first.
- Right after an edit, the orientation the agent hook adds comes from the last complete index
  instead of waiting for the new one, which in a large repository took longer than the hook
  may wait, so nothing was shown. It says so in one line, and the index is brought up to date
  in the background. The terminal and MCP do not change. On Windows the hook still updates the
  index first.

## [0.7.13] - 2027-01-01

### Fixed

- Every query to git is started in one place, with the same settings. A folder inside the
  project that only looks like a git directory is no longer taken for the repository, with
  any version of git. Updating is recommended for everyone.

## [0.7.12] - 2027-01-01

Updating is recommended for everyone who uses `--diff`, `--debt --since` or
`--procedencia`. The rest of the release is about speed: the first query on Alpine
and Linux ARM64, and using the terminal and the MCP server in the same repository.

These changes were checked with tests and by timing real projects, not with agents: no
saving in tokens per task or cost is claimed. The first run after updating rebuilds the
cache.

### Fixed

- `mcview update` also refreshes the skill copies and the global opencode plugin when
  the binary is already the latest release. Before, it stopped at "up to date" and
  left them at the older version if, for example, the binary had been renewed with the
  install script. It names only what it changed; copies modified by hand are still named
  and never touched, and `--check` still writes nothing. As with replacing the binary,
  this is only for a binary the installer put there from a release: then the `--json`
  answer also carries `skills_refreshed` and `skills_pending`.
- `--init` chooses Go when the project has no manifest at the root, its `go.mod` files are
  in subfolders, and Go has more files than any other language, JavaScript included. Test,
  example, tool, generated and third-party Go files do not count. Before, such a project was set up as
  another language. Each module without a `main` is a library. From the root, uses across
  packages are matched by name only, and `--init` says so and names the modules.
- The terminal and the MCP server share one cache. Before, each discarded what the other
  had computed, so using both in a large repository repeated the work on every change of
  channel and the hook could run out of time and say nothing.
- The musl binaries (Alpine and every Linux on ARM64) were several times slower than the
  others on the first query of a large repository. All threads waited for one memory lock,
  and text was compared one byte at a time. They now carry their own small allocator and
  comparison. Answers do not change, and the other binaries are not affected. In exchange
  they use more memory: about 15% more at the peak of a query, and up to twice as much in an
  MCP server left running, still less than the other Linux binary.
- `--diff`, `--debt --since` and the MCP `mcview_diff` reject a ref that starts with `-`
  before calling git, as `--diagram --since` already did. `-` alone, the previous branch,
  is accepted in all of them.
- `--procedencia` passes the names of the repository to git as plain text, so a name with
  punctuation in it finds its history.
- The index reads `mcview.toml` once, so a change made at that very moment cannot leave
  answers of the old configuration in the cache.

## [0.7.11] - 2026-12-31

`--orient` of a function answers only for the function, MCP answers are shorter, and
`mcview update` renews the opencode plugin.

These changes were checked against real projects and with tests, not with agents:
no saving in tokens per task, cost or time is claimed. Measured one change at a time,
`--orient` took up to about 9% longer. The first run after updating rebuilds the cache.

### Added

- `--orient` on a method that overrides one from a base class or trait lists the calls
  that can reach it through the base, with file and line (`reached_via` in JSON), apart
  from its firm users. Python, TypeScript and Rust.
- Python `--orient` follows functions that return one of several project classes
  (`factory_return: true` in `reached_via`). They never count as firm uses.

### Changed

- `--orient` of a function no longer repeats the brief of its whole file, in the terminal
  and in the default MCP answer: the file is reduced to its counts, with how to ask for
  the rest. `--json`, `full: true`, `--impact` and questions about a file, module or
  folder are unchanged.
- MCP answers that were pretty-printed carry no indentation: the same JSON value with
  24% to 34% fewer tokens in the most used ones (`o200k_base` tokenizer).

### Fixed

- `mcview update` renews the global opencode plugin when it comes from an earlier
  published version, with a backup; a modified one is left alone and named. `mcview
  doctor` recognizes the current plugin. When mcview is already up to date, `update`
  still ends without checking the plugin or the skill copies.
- TypeScript `--orient`: a class no longer counts as a user of its own members, and using
  one member of an object that groups functions counts for that member only.
- TypeScript `--orient` follows names that an index file imports and then exports.
- Go and Python `--orient`: calls to a project's own function named like a builtin
  (`max`, `open`) are no longer dropped.
- `--exists` lists the first three places of a repeated name by path and line, so the same
  question gives the same answer in every copy of a repository.

### Known limits

- TypeScript `--orient` accuracy still depends on the project: on four new projects, one
  reached 90% in both precision and coverage.

## [0.7.10] - 2026-12-29

`--orient` answers more kinds of targets and shows where a name is really used.
`--diff` counts every edited file, and `--exists` accepts a name before the code is written.

These changes were checked against real projects and with tests, not with agents:
no saving in tokens or time is claimed. The first run after updating rebuilds the
cache. On the projects measured, a cold run took up to about 9% longer.

### Added

- `--exists NAME` lists the definitions of a name, so it can be asked before writing
  the code. When nothing indexed has that name but the word is written in analyzed
  files, it says where. A path that is not on disk yet gets a clear message with the
  two ways to ask. The MCP tool `mcview_exists` accepts `name` as well.
- `--orient FILE` names the users that do not fit in the main rows, up to 40
  (`incoming_rest` in JSON), in every language.
- `import_only` in `--orient NAME` (Python and Rust): functions that import the name
  and never read it, kept apart from its uses.

### Changed

- `--diff` takes the files touched from git, so an edit inside a function body counts.
  New edges are grouped by destination, and a cold-zone note alone no longer makes the
  verdict REVIEW. The JSON keeps every edge.
- `--exists FILE` groups name-only matches in one line per name, after the matches by
  shape. Its JSON is unchanged.

### Fixed

- Python and Rust: `--orient NAME` shows the line of the first real use inside a
  function, not the line of its `import` or `use`.
- Rust `--orient`: `impl Trait for X` counts as a use of the trait, and the trait's file
  no longer appears as a user of the implementing file. `impl path::Trait` parameters
  and paths inside patterns count too. `Type::method` and `crate_name::module::item`
  resolve.
- `--orient FILE` answers for files that declare no function or class, such as constants,
  index files and `__init__.py`. Rust and Go say that users were not measured
  instead of printing 0.
- TypeScript: after `import * as NS`, `NS.Type` counts as a use of that type.
- Two `--diff` signals that came out in Spanish are now in English.

## [0.7.9] - 2026-12-29

Answers now show more of what mcview cannot confirm, and say when a list was cut.
`--sequence` marks loops in Python, Go and TypeScript as it already did in Rust.

These changes were checked against real projects and with tests, not with agents:
no saving in tokens or time is claimed. `--impact` takes about 7% longer with a warm
cache, and `--sequence` adds 1 to 5 ms.

### Added

- `--sequence` loop marks (`loop` / `loop, inside a loop` in text, `has_loop` /
  `inside_loop` in JSON) now also apply to Python, Go and TypeScript/JavaScript,
  not only to Rust.
- `--impact` doubtful uses (`impact[].ambiguous.files[]`) now name the recorded
  use line when the graph kept one, in text, `--json` and MCP alike; without a
  recorded site the caller's definition line stays, flagged
  `line_is_definition: true` in JSON/MCP and said in text. Each doubtful file
  also carries `may_use`, the destination function the shown line may be a use
  of (possibly an intermediate on the chain; text prints `may use NAME`). The
  doubtful list counts files past the default cap in `files_omitted`, and
  `--orient <file>::<symbol> --impact --full` (CLI) or `full: true` (MCP) lists
  every doubtful file. Counts, order and listed files are computed with the
  base line as before; only the shown line is replaced.

### Changed

- `--orient <file>::<function>`: `name_mentions` now separates files that only
  write the name for a different function (additive `other_symbol_total` and
  per-file `other_symbol`, both omitted when none) from files still to be
  checked, which come first. A use of the same method on a base class or trait
  stays to be checked. `name_mentions.note` says so in words — all other
  function, mixed, or none as before — without claiming completeness when
  nothing is left to check. Existing totals and first lines are unchanged.

### Fixed

- `--map` without `[modules]` called its rows folders; the rows are files
  and the text now says so (`--modules` keeps its directory-grouping note).
- `--status` named the total but not the `--limit` cut: text now adds
  `N omitted by --limit (showing X of Y symbols) — raise --limit …`, the
  same line goes to stderr for `--json` (whose stdout stays the bare
  array), and `mcview_status` carries it as `symbols_omitted`.
- `--exists`: when some candidate functions were too small to compare by
  shape, `nothing similar among the N symbols analyzed` claimed those
  too. On stdout it now counts both (`… among the C symbols compared by
  shape (K too small …)`); when everything was compared the sentence is
  unchanged. `--json` and MCP add `compared`/`not_compared` in that case.
- `--route` text cut chokepoints (12), seams (8) and the path (14)
  silently; each cut now ends with `… and N more … (full list in --json)`.

## [0.7.8] - 2026-12-29

`--orient FILE::FUNCTION` says whether its list of direct users is complete, and
Rust links more uses through tuples, `match` and `if let`.

The new completeness note was tested with 48 agent runs on three projects. Fewer
agents repeated the search on their own (5 of 24 with the note, 9 of 24 without
it), but the difference may be chance (p = 0.14). Answers were as accurate either
way, and no saving in tokens or time was shown.

### Added

- `--orient <file>::<function>` says whether other analyzed files write the name
  without being confirmed as users (`name_mentions` in JSON and MCP), and claims the
  direct-user list complete only when none do. `name_mentions.note` carries that
  conclusion in words: a shortened list says how many uses it shows out of how many,
  and ambiguous uses are never presented as confirmed users.
- Opencode plugin: a `grep` search whose `path` is a single file gets the same
  orientation as a first read, once per file and session.

### Fixed

- Rust: a variable taken from a tuple (`let (a, b) = f()`) or from the value of
  a `match` or `if let` now gets its type in more cases, so `--impact` and
  `--calls` find uses that were left as doubtful.

## [0.7.7] - 2026-12-28

`--impact` and `--orient` miss fewer users in Rust and claim fewer false ones
in Python. An agent that reads code from the terminal now gets the same
orientation as one that uses its read tool.

On six projects per language that had not been used to tune mcview, compared
with rust-analyzer and pyright, `--impact` went from .884 precision and .851
coverage to .887 and .888 in Rust, and from .850 and .892 to .860 and .894 in
Python. No agents were measured for this version.

### Added

- `mcview hook`: a terminal command that reads a code file (`cat`, `grep`,
  `sed -n` and others) gets the same orientation as the `Read` tool, once per
  file and session. `MCVIEW_HOOK_READS=0` turns it off.

### Fixed

- Python: calling a class at module level counts as a use of its `__init__`,
  its own or inherited.
- Python: `x.m()` no longer links firmly to a project method just because it is
  the only one with that name, when `x` comes from another package. It never
  links firmly to a function nested inside another one. Both are still listed
  as links by name only.
- Python: a written annotation keeps its type when a later assignment has no
  known type, and nested containers (`dict[str, dict[str, T]]`) are followed.
- Rust: a builder chain that starts at `Type::new()` keeps its type when `Type`
  comes from another crate of the workspace, or from the package's library as
  seen from `examples/`, `tests/` or a binary.
- Rust: a generic function passed as a value (`path::f::<T>`) counts as a use.

## [0.7.6] - 2026-12-28

`--orient` says why each use counts, and `--exists` and `--diff` find more
copies with fewer false alerts. In two Go projects, an agent asked who uses a
function read 34% fewer tokens with this version
([details and limits](docs/measurements.md#who-uses-a-function-in-two-go-projects)).

### Added

- `--orient` on a symbol shows why each use is of that symbol (`why`), and
  quotes the line that uses it (`text`, in JSON and MCP). A use matched only by
  name says that the receiver type is unknown. With no recorded reason, the
  field is left out.
- `--exists` and `--diff` find exact copies of small functions. The small ones
  left without a match are listed (`too_small` in JSON).

### Changed

- `--exists` and `--diff` no longer call two functions duplicates only because
  they have the same shape: they must also share names. What is left out is
  counted in `other_names`.
- Rust: `--orient` and `--sequence` no longer show as uses the links between a
  trait and its methods, or between the methods of one `impl`. They go in a
  separate `linked` list. `--status` does not change.
- `--sequence --all` marks more symbols with `~type`.

### Fixed

- `--exists` no longer reports a file as a copy of itself, and `--diff` no
  longer reports moved code as duplicated.
- Go: a call on an interface reaches the types that have all of its methods,
  instead of any type that shares one method name. When there are several, they
  are in doubt.
- Python: inherited methods and fields follow Python's own order (C3), and
  `super()` reaches the method Python would pick.
- Rust: packages used under another name and type aliases with parameters
  (`type Res<T> = Result<T, Error>`) lead to the code they name. One project
  with many of these links takes about 10 ms more per warm query.
- A use at module level gives its real line.

## [0.7.5] - 2026-12-26

Recommended for anyone using 0.7.4 on Rust: some projects with many glob
imports did not finish.

### Added

- `--sequence` (CLI and `mcview_process`) now marks loops split across two
  functions: a step whose function contains a loop or an iterator traversal
  gets `loop` in text and `has_loop: true` in JSON, and when the direct call
  also sits inside a loop of its caller it gets `loop, inside a loop` in text
  and `inside_loop: true` in JSON, plus a closing line suggesting where to
  measure. Both fields appear only when true; Python, TypeScript, `--all`,
  `--decisions` and `--mermaid` are unchanged.

### Fixed

- Rust: projects where thousands of modules import each other through globs
  (`use super::*` under a `pub use x::*` facade, as in generated bindings) are
  read in seconds again. Since 0.7.4 any command that needs the whole graph
  could take minutes there. The answers do not change.

## [0.7.4] - 2026-12-26

`--impact` finds more of the affected files in Python and Rust, and is more
precise in Go. The four languages now share the rules that link a use. No new
token measurement was made for this version.

### Changed

- Rust: `x.method()` no longer links firmly to the method of that name in the
  same file when the type of `x` is not known and the project has several. All
  of them stay, as weak evidence. In 8 projects the false firm links of this
  kind went from 633 to 12; 33 of the 36 correct ones are now weak too.

- Go, TypeScript, Rust and Python now follow the same rules when they link a
  use, checked by one table of cases for the four languages: a method call split
  over several lines is followed like one on a single line; what comes from a
  type outside the project is no longer linked to a project method that shares
  its name; and reading a field is not a use of the method with that name.
- A function named inside a table, a map or any other package- or module-level
  value now counts whoever uses that value, through as many values as it takes.
  TypeScript already did it. Go now does it when the value takes several lines,
  Rust when it is read inside a macro, and Python in every case: a dictionary of
  handlers, a list, `functools.partial`.
- `mcview doctor` names the files whose syntax it could not read in full, with
  the line, because uses near that line may be missing. It prints nothing when
  there are none.

### Fixed

- Rust: `f()` and `module::f()` no longer count as a use of a method called `f`
  when a function of that name exists.
- Rust, TypeScript and Python: the parameter of an anonymous function takes the
  type declared by the project function that receives it
  (`fn with_oven(f: impl Fn(&Oven))`, `f: (o: Oven) => void`,
  `Callable[[Oven], None]`).
- Rust: a type written by a macro that has its own `impl` (`bitflags!`), and
  `<Type>::new()`, are recognised as the type of a receiver.
- Rust: a receiver type written through a re-export, a wildcard-brought
  module or the root package's library name now resolves to the type that
  declares it, so `x.method()` and `Type::function` stay firm even with a
  same-named type elsewhere.
- Rust: `x.method::<T>()` is read as a method call, like `x.method()`; it no
  longer links firmly to a same-named function a nearby wildcard brings in.
- Rust: a name brought in by `use module::*` now resolves like the same name
  written in a `use`, for plain calls, `Type::function` and receiver types.
- Python: a file with a syntax error loses only what surrounds the error, not
  all its uses, and creating an object counts as a use of its `__init__`.
- Python: a parameter or a local variable that shares its name with an import
  hides it only inside its function. `def os(self, os)` made `os.chmod` in the
  rest of the file count as a use of a project method called `chmod`.
- Rust: a crate in a folder called `core`, `std` or `alloc` is no longer taken
  for the language's own library, so its functions keep the uses from other
  crates, and `crate::` starts at the package also when the workspace is not at
  the root of the repository.
- `mcview … | head` no longer ends in a panic when the reader closes the pipe
  early. Other printing errors, such as a full disk, still fail (#357).

## [0.7.3] - 2026-12-26

`--impact` and `--orient` follow a method call by the type of its receiver, in
Go, TypeScript, Rust and Python, and installing mcview leaves the agents ready
to use it. No new token measurement was made for this version.

### Changed

- `mcview setup` now includes the agents' hooks and the `AGENTS.md` block by default (and the same block in `CLAUDE.md` when Claude Code is detected, unless it links to or imports `AGENTS.md`); `--no-hooks` and `--no-agents-md` leave them out, `--hooks` and `--agents-md` are still accepted, and `--remove` also removes the `CLAUDE.md` block.
- `mcview doctor` now also checks each detected agent's hooks and the project `agent rules` (`AGENTS.md`, and `CLAUDE.md` with Claude Code): missing or different ones are `advice` lines fixed by `mcview setup` (counted in the closing line and in `--json`, without changing the exit code), unreadable files are `problem`s, and installed Codex hooks remind you to approve them with `/hooks`.
- `--orient <file>::<symbol> --impact` lists apart, under `only through a type`
  (`type_only` in JSON), the files reached only because a type or trait is used
  there and no use of the function was seen. They used to be mixed with the
  confirmed ones. No file is lost: both lists together are the previous one.
  Rust, and Go with embedded types; other languages answer as before.
- Go, TypeScript, Rust and Python: a method call now goes to the method of the
  receiver's type, when that type can be read in the project (a field, a
  parameter, a constructor, what a function returns, a parent class), instead
  of to whatever shares its name. TypeScript finds the uses of class methods,
  which used to have none. Against each language's own compiler or type checker,
  on 24 public projects, `--impact` confirms more of the affected files in 20,
  the same in 1 and fewer in 3 (two of them in Rust, because of the separate
  list above). [Table and limits](docs/measurements.md#how-many-affected-files-are-right).

### Fixed

- The pre-edit shell hook (`mcview hook`, `PreToolUse` on Bash) now also warns when the write target is a Python variable assigned a literal in the same command (`p='…'`, `open(p,'w')`, `p.write_text(`), a shell variable (`$F`, `${F}`, `"$F"`) in a redirection, `tee`, `sed -i` or `cd`, an unquoted `~`/`$HOME` path, or a command on the line after a `cd` (a heredoc is not cut). What the text cannot settle stays silent.
- Rust: a method call (`conn.execute()`) is no longer a firm use of a free
  function that happens to be the only `execute` of the project. It stays as
  weak evidence. In one project such a function showed 37 firm uses, 1 of them
  real; since 0.3.0.
- Rust: the `main` of a `build.rs` no longer seeds the heat map when the
  project has another entry point: it runs when the project is compiled, not
  when it is used. In a project with several build scripts, they and their
  shared helper held 37 % of the mass; since 0.4.0 this pushed the application
  down the map. They are still alive, and mass figures of Rust projects with
  build scripts change.
- Python: a bare name (`log()`) no longer means a method called `log`, and a
  name imported from outside the project no longer means its homonym inside.
- TypeScript: an import whose module is not resolved no longer reaches a name
  that the other file does not export.

## [0.7.2] - 2026-12-25

Following what a function calls costs an agent less, and more of those calls
are found.

**Tokens.** For five functions of Dokploy, an agent (Hy4 flash) listed what each
one calls directly and every file with code it can reach, 8 runs per side:

| Median of 8 runs | Without mcview | mcview 0.7.2 |
| --- | --- | --- |
| Input tokens, cached ones included | 3.77 M | 1.66 M |
| Input tokens not read from cache | 0.27 M | 0.16 M |
| Average score (F1) | 0.942 | 0.999 |

- 56 % fewer input tokens (p = 0.005). The uncached part alone is 40 % lower,
  which could be chance (p = 0.10).
- **This is one project where mcview's own answer is exactly right.** Where it
  misses calls, expect less.
- An earlier build, on another repository, read 22 % fewer tokens, which could
  be chance (p = 0.70).
- We still have not shown a saving when editing code.
- [How we measured it](docs/measurements.md#tokens-to-follow-what-a-function-calls).

**If you read the MCP answers from a program:** `mcview_process` with
`all: true` and `full: true` no longer returns `reachable_ids` or the weighted
`symbols` list. It returns `files`, `files_to_check` and `files_only_types`.
The CLI keeps `reachable_ids`.

### Added

- `--calls` and `mcview_calls` list the calls written in functions inside the target, each with `within`.
- `--sequence --all` and `mcview_process` (`all: true`) say how many of the reached symbols arrive only past a type, that is, through what a struct, interface or trait (in Rust, also a constant) names or implements, and mark them `~type` (`through_types` and, in each symbol, `through_type` in JSON). Nothing is removed from the reach. That part is much less certain: on one Rust workspace 8 % of it was right, against 92 % for the rest.

### Changed

- `--sequence` and `mcview_process` without a destination: every call the entry itself makes is shown (it used to stop at 8), and types are no longer steps. The answer says how many types were named (`types_left_out` in JSON). Deeper levels keep the cap of 8, and `--to` and `--all` do not change.
- `mcview_process` with `all: true` and `full: true` lists each reached symbol once, under its file: `files` are reached by calls, `files_to_check` have code but only a type leads there, and in `files_only_types` mcview found no function or class. The median answer is 64 to 77 % shorter on 15 projects.
- `mcview --init` writes lists longer than 400 characters one entry per line, so reading the start of `mcview.toml` no longer pulls in every test file. An existing `mcview.toml` is not rewritten.
- `--calls` answers can be longer, because they list more calls.

### Fixed

- TypeScript and JavaScript: `new C()` and components used as `<C/>` count as calls in `--calls`. Against the TypeScript compiler, the share of direct calls listed went from 29 to 97 % in chakra-ui, 68 to 97 % in heroui and 64 to 89 % in AiToEarn.
- TypeScript and JavaScript: a constant whose call chain wraps a function, such as `create().use(x).handler(fn)`, is now that function, so `--sequence`, `--calls` and `--impact` follow its body. `procedure.use(fn)` and `program.command().action(fn)` are still not recognised.
- TypeScript and JavaScript: a member of a module re-exported with `export * as X` resolves inside that module or stays unresolved, instead of matching by name anywhere.
- Rust: `use crate::m::{self, X}` now binds the module, so `m::f()` is a firm use instead of an ambiguous one.
- Rust and Go: the platform variants of one function (`#[cfg(unix)]` next to `#[cfg(windows)]`, `f_linux.go` next to `f_other.go`) are one destination, not homonyms. `--sequence` shows the first variant as the step; `--all`, `--impact` and `--orient` count every variant.

## [0.7.1] - 2026-12-25

Agents read less from mcview, and uses written in JavaScript are followed.

**Tokens.** One editing task on Mantine (change functions and everything that
depends on them), with one model (Hy4 flash), 7 runs per side:

| Median of 7 runs | Without mcview | mcview before this change | mcview 0.7.1 |
| --- | --- | --- | --- |
| Input tokens, cached ones included | 4.45 M | 5.96 M | 4.97 M |
| Input tokens not read from cache | 0.16 M | 0.28 M | 0.30 M |

- 0.7.1 reads 17 % fewer input tokens than the previous mcview (p = 0.019).
- **It does not save tokens on this task compared with not using mcview**, and
  it still sends more uncached tokens, which usually cost more.
- Quality did not fall: the automatic grader accepted 5, 4 and 6 of 7 runs.
  With that few runs, this does not show that quality improved.
- The groups did not all run at the same time.

**Large JavaScript projects take longer the first time.** The first analysis of
Babel went from 4.7 to 14.2 seconds, because its JavaScript is now read.

### Added

- MCP: `full: true` in `mcview_orient` returns an abbreviated answer whole.

### Changed

- Uses written in JavaScript files (`.js`, `.jsx`, `.mjs`, `.cjs`) are now followed like TypeScript ones — JavaScript over 256 KB is not read and is counted in the measured scope, and JavaScript itself never reports duplicates, homonyms or dead candidates.
- MCP: long `mcview_orient` answers are abbreviated. They say what was left out, and `full: true` returns them whole; the CLI `--json` output does not change. Tool descriptions and server instructions are shorter.
- Hook notices are shorter: nearby paths are relative, dependencies are a count, and the full-view command appears once per session.

### Fixed

- Mixed Go/Rust + TypeScript/Python repositories now resolve each file with its own language's rules (e.g. `tsconfig` aliases under `language = "go"`), and same-name lookups no longer cross languages.
- JavaScript names no longer fall back to unrelated same-name symbols: a file's own top-level declaration wins, `value.name` does not reach another script's top-level declaration (except through `window` or `globalThis`), a script does not see a module's exports without importing them, and a package that is not the project's is external.

## [0.7.0] - 2026-12-25

`--orient <file>::<symbol> --impact` answers "what is affected if I change
this function?", and imports resolve in many more projects.

**How far to trust `--impact`.** Before this release we compared it once with
the TypeScript compiler on five public repositories that were not used to
develop it, 60 random functions each. Files that only re-export the function
count neither way; a function without an answer counts as fully missed.

| Repository | Listed files that are right | Affected files that are listed |
| --- | --- | --- |
| better-auth | 100.0 % | 95.6 % |
| OpenMAIC | 100.0 % | 96.0 % |
| AiToEarn | 97.2 % | 95.4 % |
| agentmemory | 99.8 % | 89.6 % |
| styled-components | 97.0 % | 14.5 % |

- Our target was 95 % on both columns: three of the five reach it.
- **A file that is not listed may still be affected.** In styled-components
  nearly everything goes through one `Proxy` object that mcview does not
  follow. Two projects used during development, zod and jest, list 69 % and
  51 % of the affected files.
- Extra files are possible too: in the Prisma repository, also used during
  development, about one listed file in four is not affected.
- Python, Go and Rust were not part of this comparison.
- In a repository that mixes languages, check `language` in `mcview.toml`.
  With a `go.mod` or a `Cargo.toml` at the root, `--init` picks that
  language, and TypeScript imports through path aliases (`@/…`) are then not
  followed: `--impact` reports those uses as ambiguous and lists almost
  nothing. Set `language = "typescript"` to analyse the TypeScript side.

**Tokens.** On one private TypeScript repository, an agent (Hy4 flash) asked
which files five functions affect read a median of 2.2 million tokens with
mcview and 5.9 million without it (8 runs each, not run at the same time),
with equally correct answers. That is one model and one kind of question; we
have not shown a saving on everyday coding tasks.

When you upgrade:

- `project.root` in `mcview.toml` without a git repository has to stay
  inside the folder that holds `mcview.toml` (`.` or a subfolder).
  Point it there: a root outside that folder is now rejected instead
  of being read and given a `.mcview/` of its own.
- TypeScript: `.ts`, `.mts` and `.cts` files are now read with the TypeScript grammar instead of TSX, so an angle-bracket assertion (`<Tipo>valor`) no longer swallows the rest of the file as a JSX tag and symbols after it (classes included) are no longer lost; `.tsx`, `.jsx`, `.js`, `.mjs` and `.cjs` read as before, and a `.ts` carrying JSX by mistake still reads with TSX.

### Added

- TypeScript (since 0.7.0): `--impact` no longer skips links in a
  constant chain: a file that defines an intermediate constant
  reached through another constant is listed (with the line of the
  member that names it, even when nobody later uses the outer
  constant), the dynamic `import()` forms (`.then(m => m.X)`,
  destructured `await import(…)`, and inline
  `(await import(…)).X`) reach an exported constant like a static
  import, and type names (`typeof X`, generic arguments, type
  annotations, `satisfies`) inside a module-level constant count as
  members of that constant, so whoever uses the constant reaches
  them `via`; a `typeof` import (type-only import or namespace
  included) follows its binding, and a type alias that mentions a
  module constant through `typeof` (inside a generic argument, for
  instance) keeps the chain through `via` as well. Type-only
  mentions still do not change liveness.
- `--status NO_DIRECT_USE` and `mcview_status` with `level:
  "NO_DIRECT_USE"` (since 0.7.0): a query, not a liveness level, listing
  product functions and methods with no firm direct use from product
  code — `unused` (`nobody`, or `tests only (N)`) first, then `check`
  with the reason (ambiguous uses, re-exported only, public API, or the
  name appearing in another non-test text file). Use it for "what does
  the product not call?"; `DEAD_CANDIDATE` still answers "what is
  unreachable from every root?".
- TypeScript/JavaScript (since 0.7.0): when the measured root is a
  subfolder (`root = "src"`), the `tsconfig.json`/`jsconfig.json` and
  `package.json` above it — up to the folder holding `mcview.toml`,
  never beyond — are now read too: `paths`/`baseUrl`/`extends` resolve
  from the folder each file lives in, `package.json` dependencies and
  `#…` imports apply, and a package named by any `package.json` under
  that folder is never certainly external. Targets that land outside
  the measured root do not resolve into it, and no file outside the
  root enters the graph. With no `mcview.toml` (implicit root) nothing
  is searched above the root.
- TypeScript and Python (since 0.7.0): one function with overload
  signatures (`export function f(...): ...;` in TypeScript, `@overload`
  in Python — bare, dotted or imported under another name) is a single
  symbol, at the implementation's line; with signatures only (`.d.ts`,
  `declare`, `.pyi` stubs, ambient blocks) it is one symbol at the first
  signature. Same-named functions in other scopes, classes or Python
  `if`/`else` branches are not overloads and stay separate. A comment
  (`//`, `/* … */` or JSDoc) between TypeScript overload signatures, or
  between the last signature and the implementation, no longer splits
  the function into one symbol per signature: any other statement in
  between still does.
- TypeScript and JavaScript (since 0.7.0): a module-level `const` whose
  value is a call to a plain name whose first argument is a function
  written inline is a function, whatever the wrapper is
  called; the fixed wrapper list keeps covering dotted callees and
  identifier arguments. A method call on a value (`lista.map(fn)`) and
  a function that comes after another argument (`relations(table, fn)`)
  or nested inside an argument object do not count.
- TypeScript and JavaScript (since 0.7.0): `import { b }` from a file
  with `export { a as b }` is a firm use of `a` — also for
  `export { a as default }` and through files that re-export `b`.
- `--init` no longer narrows `project.root` to `src/`/`app/`/`lib/`/`source`
  when measured code lives outside it (since 0.7.0): it took a folder holding
  at least half the files, and the rest was never measured. Now the folder
  is the root only when every counted file is inside it — tests, examples,
  tooling, generated, external and excluded files do not count, and neither
  does loose root configuration (`setup.py`, `conftest.py`, `*.config.ts`);
  otherwise the root stays `.` and the note `--init` already prints says how
  many files are inside, how many would be left outside, and one example.
  Existing configurations are not rewritten: with `root = "app"` by hand,
  `--orient` on a target that names an existing file outside that root now
  says the file exists, names the configured root, and that it was not
  measured — and so does a file under the root that `[exclude]` keeps out,
  naming the rule. `--impact` answers are unchanged.
- Python and TypeScript (since 0.7.0): an explicit import from a module
  of the project now overrides a same-named function elsewhere instead
  of leaving the use ambiguous. In Python, `from <own module> import f
  [as g]` (absolute or relative, defined in `__init__.py`, re-exported
  through it by name or with `*`, or brought in with `import *` from a
  single such module) binds firmly to that module's `f`, and `m.f()` /
  `impl.f()` resolve against the imported module; a local definition
  still shadows the import. In TypeScript, a specifier naming an own
  package (the `name` of a project `package.json`, with or without a
  subpath) resolves through its `exports`/`main`/`module`/`types` when
  they point at a versioned file, then through a covering `tsconfig`
  alias, then through `src/index.*` or `index.*`, following re-exports
  as a relative import would. When the import does not resolve, or two
  own packages share a name, resolution is exactly as before.
- TypeScript and JavaScript: an own package whose declared entry points at unversioned compiled output (`dist/…`) now links to its source under the package's `src/` (direct counterpart first, then the only source ending in the same tail, test files excluded); a declared entry that exists still wins, and a covering tsconfig alias still resolves before this search.
- TypeScript and JavaScript (since 0.7.0): a name imported from a package
  that is certainly external — a Node.js builtin (`node:fs`, `fs`, `path`,
  subpaths included) or a package declared in a `package.json` of the
  project (the nearest one to the file, or an ancestor within the
  project) with a non-local version (`workspace:`/`file:`/`link:`/
  `portal:` do not count) and not named by any project `package.json` of
  its own — no longer counts as a use of a same-named symbol defined in
  the project. This covers named, renamed, default and namespace
  imports, `require` and re-exports; in every other case resolution is
  exactly as before.
- The `--impact` answer now shows why it can be trusted (since 0.7.0): each
  product row carries the proof of its step — `uses_line` and `uses_text`, the
  real line where the arriving symbol uses the next one and its text cut to
  120 characters (for a `via` step, the line where the constant is used; for a
  module-level step, the line where a table names the symbol) — and each chain
  carries an `evidence` block counting the firm steps followed by class
  (direct uses, `via` module-level constants, module-level uses) and the
  ambiguous uses of every symbol on the chain, stated as zero when there are
  none and split into those in already-listed files and the rest (exactly the
  `ambiguous` block's total). The MCP caveat now says only what no block can
  count: names built at runtime and plugins loaded by name. No file reached,
  state or mass changes.
- The `--impact` answer now fits whole and says what code it covers (since
  0.7.0): the MCP form is still one JSON document, but each product row is one
  compact line with no indent inside it, `product_files` (every reached product
  file, paths only, sorted) comes right after the symbol header, and the
  non-product side is summarized as its total plus the `other_files` routes —
  text and `--json` keep every row. Every impact answer (text, `--json`, MCP)
  carries one `scope` block: the measured root, how many files were indexed
  per language, and whether the project declares its tests in `[areas]`; when
  it does not, the block says tests may appear as product. No file reached,
  state or mass changes.
- `--orient <file>::<symbol> --impact` (since 0.7.0) now answers what breaks if
  that function changes: every file that reaches it directly or indirectly,
  following exactly the firm uses `--orient` lists (module-level constants
  included, flagged `via`) — one row per file on its shortest path (from product
  code when any reaches it), product
  first and tests and other non-product files apart with their own total, the
  complete list with no cap in text, `--json` and the MCP (`mcview_orient`
  with `impact: true`). A module-level use adds its file and ends that branch;
  the chain does not continue through a test; ambiguous uses are never
  followed, and a `not assured` section counts them, naming the first few files
  the list does not already hold, when there is something to warn about. It follows executing code: a file that only uses a
  derived type does not appear. No new edges: states, mass and `firm_users`
  do not move, and `--orient` without the option is unchanged.
- `--orient <file>::<symbol>` now lists who reaches a function through a
  module-level `const` table (`export const TABLE = { run: compute }` and
  whoever uses `TABLE`): those rows carry `via` (since 0.7.0) with the
  constant's name as written by the user — chains of constants included —
  and the text prints `(via TABLE)`. The module reference from the file
  that defines the table now carries the real line where the function is
  named. This is brief information only: no new edges, so states, mass
  and `firm_users` do not change; whoever uses a table counts as using
  every function named in its value.
- `--orient <file>::<symbol>` (since 0.7.0) now starts with the symbol
  itself: its file and line, its liveness state and who uses it — firm
  uses first (same-file ones apart), ambiguous ones counted apart, the
  full list in `--json` under `symbol_targets`. The MCP `mcview_orient`
  tool carries the same section. The rest of the brief still describes
  the file, and now says so.
- The opencode plugin now adds the session-start guide to every request of
  a session (asked once per session, on opencode 2.6.4 and later): the same
  orientation-before-writing guidance Claude Code gets at `SessionStart`.
  On an opencode without the `context` hook the plugin adds no guide and
  keeps working as before.
- `mcview setup --agents-md` (since 0.7.0) adds a short block for mcview
  between markers (`<!-- mcview:start -->` / `<!-- mcview:end -->`) to the
  project's `AGENTS.md`, creating it if needed, so an agent that never
  opens the skill still orients with mcview before anything else; the plan shows the
  file and the full block before applying. Without the option, `AGENTS.md`
  is not touched. `mcview setup --remove` removes the block again (and
  deletes `AGENTS.md` if it only held the block).
- Every query that names a function — `--orient`, `--sequence` (entry
  and `--to`), `--duplicates` and `--calls`, plus their MCP tools —
  accepts the same six forms (since 0.7.0): `name`, `path::symbol`,
  `path:symbol`, `path:line`, `path:line:symbol` and `path#symbol`.
  `--calls` now resolves through the shared resolver (an ambiguous name
  is still an error listing the exact ids), an exact id whose line has
  moved still resolves by name within its file, and an unresolved
  qualified target shows a valid-form example plus similar names from
  that file.

### Changed

- `mcview setup` now registers the opencode MCP server with
  `"codemode": false`, so opencode shows mcview's tools directly instead
  of grouping them behind its search. A registration that already exists
  is left unchanged; `mcview doctor` then says what to add and in which
  file (a hint only: the exit code does not change).
- A source file that is a symbolic link to a target outside the project
  root is no longer indexed; the warning counts how many were omitted.
  Links whose target stays inside the project are indexed as before.
- A `build`, `out` or `coverage` folder holding a git-tracked source
  file (Python, TypeScript/JavaScript, Go or Rust, at any depth) is no
  longer pruned: tracked files inside are indexed and untracked ones
  stay out, a folder declared in `[exclude].dirs` still prunes always,
  and without git the behaviour is unchanged.

### Fixed

- `value.name` no longer counts as a firm use of a same-named free
  function of the project (since 0.7.0) in Python, TypeScript/JavaScript
  and Go: a member of something that certainly comes from an external
  package (a direct or namespace import, a Go package outside the
  module, a Python absolute import with no matching project module, a
  name that can only come from a barrel's `export *` to an external
  package) is not a use of any project symbol at all, and a member
  access on a value of unknown origin stays ambiguous instead of firm
  when the only destination would be a module-level function. Methods
  and known receivers (a project's own module, a class, a local
  constant table, `require("./x").f()`, `import("./x").then((m) => m.f())`)
  keep their firm resolution. In TypeScript, an object-literal key
  (`{ ok: true }`) is no longer a use either; the shorthand (`{ ok }`)
  still is.
- A name after a dot (`x.f`, `x?.f`, `x["f"]`) no longer counts as a
  firm use of a same-named module-level symbol of another file
  (since 0.7.0) in TypeScript/JavaScript and Python: it is firm only
  when the receiver leads to that symbol — an imported module or
  namespace (also through a re-export chain), a constant table that
  contains it, the class that owns the member, or a known receiver
  type. An imported receiver that is not a module (an object, an
  enum, an instance) gives no firmness by itself, so `stores.auth`
  and `Svc.Asana` stay ambiguous for a free function, class, type or
  constant of a third file instead of dragging it into `--impact`.
  The use does not disappear: it becomes ambiguous, so it does not
  create false dead candidates. In TypeScript the name being
  declared — an enum member, a class/interface/type property, a
  parameter, `catch` binding or destructuring key — is not a use of
  a same-named symbol either; the shorthand `{ ok }` still is.
- TypeScript/JavaScript (since 0.7.0): `X.f()` (also `X?.f()`, `X["f"]` and `X.g.f()`) with `X` imported from a specifier that resolves to no project file no longer counts as a firm use of a same-named top-level symbol in another file; it stays ambiguous, so it does not drag that file into `--impact`, while an own package with no entry found keeps its firm reading and a certainly external specifier still joins nothing.
- TypeScript and JavaScript (since 0.7.0): `tsconfig.json`/`jsconfig.json`
  are now read as TypeScript reads them: `//` and `/* */` comments,
  trailing commas and a leading BOM no longer discard every `paths`
  alias, and `extends` also accepts a list (TypeScript 5), with the
  last entry that defines each field winning after the file itself. A
  config file that exists but still cannot be read says so once on
  stderr, naming the file and that its aliases were not applied.
- A lazily loaded component (`dynamic(() => import("./Badge").then((m) => m.Badge))`,
  `lazy(...)` likewise) is now a firm use of the imported module's export even
  when the local constant receiving it has the same name (since 0.7.0): `m.X`
  in the `then` callback — direct, as `{ default: m.X }`, destructured as
  `({ X }) => …`, or returned from a `return` — resolves to export `X` of the
  `import()` literal (relative or tsconfig alias) only, instead of landing
  ambiguously on the same-named local and leaving the component with no
  firm user.
- A Rust function called through a `#[path]` module (for example
  `crate::a::f()`) while the caller binds a same-named local no longer
  shows up as a dead candidate: `#[path]` modules now resolve to their
  files, and the local-variable trim only drops bare names.

## [0.6.0] - 2026-12-23

A security fix: update before opening a repository you do not trust. Linux on
ARM64 and musl systems get their own binaries, and the flow and sequence
pages are easier to read.

### Security

- mcview no longer follows symbolic links inside a project's `.mcview/`
  folder. A cloned repository could carry one, and with the agent hook
  installed, starting a session there was enough for mcview to delete or
  overwrite files outside that repository. Versions 0.3.0 to 0.5.0 are
  affected. With such a link mcview now runs without its cache, and the
  command line says so.

### Added

- Linux musl binaries: `x86_64-unknown-linux-musl` (such as Alpine) and
  `aarch64-unknown-linux-musl` (Linux ARM64, built and smoke-tested on an
  ARM runner). The installer and `mcview update` choose the same file on
  the same machine: gnu on glibc x86_64, musl on musl systems and on ARM64.
  Musl measured more than 10% slower than glibc on glibc x86_64, so the
  gnu binary — same file name as before — is kept where glibc works.

### Changed

- `--orient X --flow --html` draws the route and the neighbourhood with
  mcview's own layout. `--sequence X --html` folds consecutive steps of one
  lane into a group that states its count and opens on click. Both pages are
  in English only; `--mermaid` prints the same text as before.

### Fixed

- `mcview doctor` checks the MCP registration of Claude Code, Codex and
  opencode, and reports one that is missing or runs another program. It reads
  their configuration files and still runs no agent.

## [0.5.0] - 2026-12-23

One command, `mcview setup`, now gets a machine and a repository ready.
`--diagram` draws the modules, and what changed between two commits. Go
projects get their product roots, and far fewer false dead candidates.

When you upgrade:

- `project.root` in `mcview.toml` has to stay inside the git repository that
  holds the file. A `mcview.toml` outside any repository can point anywhere.
- A new Codex skill copy goes to `~/.agents/skills/mcview`. A copy in the old
  folder is still refreshed, and `mcview skill --remove codex` removes it.
- An unknown argument prints a short error and a suggestion instead of the
  whole help. The exit code is still 2.

### Added

- `mcview setup [--yes] [--dry-run] [--json]` finds the project and the
  installed agents (Claude Code, Codex, opencode, Grok), shows a plan and
  applies it after one confirmation: `mcview.toml`, the skill, the MCP server
  and `PATH` in the shell profile, with a copy of the profile saved first.
  `--no-path` leaves the profile alone. A second run finds nothing to do.
- `mcview setup --hooks` also installs the hooks for Claude Code and Codex.
  It keeps what the file already had, saves a copy, and leaves a file it
  cannot read untouched. Codex asks you to approve them with `/hooks`.
- `mcview setup --remove` undoes what `setup` did, after showing the plan. It
  edits the current files, so your later changes stay, and it names whatever
  it leaves. `mcview.toml` and your runtime censuses are kept.
- `scripts/uninstall.ps1`, the Windows counterpart of `uninstall.sh`.
- `mcview doctor [--json]` says what is missing in the project, in `PATH` and
  in each agent's skill, with the command that fixes it. It only reads.
- `mcview --diagram` draws the modules and their firm dependencies as a
  standalone page, with no external tool. `--svg` prints only the drawing and
  `--archify` prints archify JSON with `file:line` evidence.
- `mcview --diagram --since REF` draws what changed: dependencies added,
  removed, or with a different number of uses.
- `mcview --calls FUNCTION` and the MCP tool `mcview_calls` list the calls of
  a function in order, with where each one goes. A call without a known
  destination is listed as `unresolved`.
- `mcview skill --remove AGENT [--project]` deletes the files it installed
  and names the ones you changed, which it leaves.
- `mcview --init` declares the product of a Go project: each `main`, or the
  packages of a library in the new `[roots] go_packages` key.
- `mcview --init` declares the route files of React Router projects, and the
  template folder of packages that use react-email.
- Contributing guide, security policy and issue templates.

### Changed

- The module level of `--atlas` uses the boxes of `--diagram`, with the
  number of uses on each arrow, and its text is in English.
- `--help` groups the commands by question, one per line.
- The installers speak English and end with the `mcview setup` command to run.
- Text that comes from the analysed repository looks the same in every
  output: control and invisible characters are written visibly and very long
  names are shortened. In JSON, the fields used to ask again keep their exact
  value. The agent hook adds one sentence saying that names are data, not
  instructions.
- `--debt` sets aside the duplicate groups and near pairs made only of test
  code, and says how many. `--duplicates` still lists them all.
- mcview keeps `.mcview/` out of git by itself, with a `.gitignore` inside
  that folder. Yours is not touched.
- `--init` in a folder without supported code writes nothing and exits 1. In
  a subfolder it says where the project root seems to be, and it warns when
  it only found test roots.

### Fixed

- Go: types, constants and package variables count as used when the code
  names them. Dead candidates went from 60 to 2 in glow, 34 to 4 in gum, 282
  to 7 in fzf and 28 to 0 in cobra.
- Go: several `// +build` lines are all required, and a negation counts only
  when everything inside it is understood.
- Rust: calling a standard-library method no longer counts as a firm use of a
  project method with the same name.
- Rust: a trait used only through a macro, and two tests with the same name
  under opposite `cfg`, are no longer dead candidates.
- `--sequence` keeps calls with the same name to different files as separate
  steps.
- `--sequence --runtime --json` prints valid JSON when there is no runtime
  census.
- `--orient`, `--sequence`, `--duplicates` and the MCP tools accept a path
  typed from the repository root when `root` is a subfolder. When nothing
  matches, the error suggests similar names.
- `--init` finds `[project.scripts]` entries that point at a Python package,
  and `python -m package` in workflows.
- The duplicates header shows the minimum number of statements that was
  really applied.
- The MCP tools `mcview_map`, `mcview_status` and `mcview_diff` reject a
  negative limit instead of accepting it.
- mcview no longer recreates the folder of a project that was deleted while
  it was running.
- Three warnings that were still in Spanish are in English.

## [0.4.0] - 2026-12-23

`mcview update` and `mcview skill` install and refresh mcview without a
clone, `--debt` puts the structural-debt signals in one panel, and seams are
detected in Python and TypeScript. Commands that ignored part of what you
typed, or answered from the wrong place, now say so.

When you upgrade:

- 0.3.2 has no `mcview update`: run the installer once more. From 0.4.0 on,
  `mcview update` is enough.
- Scripts that read exit codes should check the first two entries under
  Changed.
- With opencode, print the plugin again: `mcview hook --setup opencode`.
- The cache format changed, so the first run in each repository parses every
  file again.

### Added

- `mcview --debt [--since REF] [--json]` puts the structural-debt signals in
  one panel: identical and near duplicates, split declared lines,
  concentration, liveness grades and product files over 1500 lines, each
  with its three heaviest examples and the command that lists the rest.
  `--since REF` adds before → after for each one. There is no total score,
  on purpose. Test code is set aside in the liveness grades; repeated tests
  still show under duplicates.
- `mcview update [--check] [--json]` updates the binary in place from the
  latest release: it downloads with the system `curl` (or `wget`), verifies
  the published `sha256`, and replaces the binary atomically (a Windows
  `.exe` in use is renamed aside first). It refuses a binary the installer
  did not put there from a release — cargo, a package manager, or a source
  build (`install.sh --from-source`) — and says where it came from and how
  to update it. `--check` only reports; `--json` prints one object. The
  network is used only by `update`. On finishing, it refreshes the intact
  skill copies with the new binary and names what is left (open MCP
  servers to restart, hand-modified copies).
- `mcview skill --setup claude|codex|opencode [--project] [--force]
  [--json]` installs the skill shipped inside the binary into that agent's
  folder (personal by default, the project's with `--project`), annotating
  its version; a copy modified by hand is not overwritten without
  `--force`.
- The skill now walks a first-time setup in a repository step by step
  (`references/primera-vez.md`): installed and current, skill in this
  agent, a config, credible roots (root count, `DEAD_CANDIDATE`, the map,
  a question whose answer you already know), MCP answering and the hook,
  asking permission before installing or touching an agent's
  configuration. The missing-config message in the CLI and the MCP now
  names `mcview --init` (for a named project or a `--config` path, it
  says to derive `mcview.toml` and copy it, since `--init` writes only
  that file), and `--init` closes with the next steps in order. Claude
  Code is registered with user scope in both the README and the install
  reference.
- `[seams]` is detected in Python and TypeScript: `--seams`, `--bridges`,
  `--reach` and `mcview_seams` list the tools, routes, tables and RPCs it
  declares, and `--orient` takes one of those literals as its target. In any
  other language they say that seams are not detected.
- `--diff <ref> --from <entry>` (repeatable; `from` in `mcview_diff`) lists,
  per entry, the symbols it reached at the ref and no longer reaches in HEAD
  (`alcance_perdido`), with their HEAD liveness level. An entry deleted in
  HEAD says so and still lists what it reached. Firm reach only: it does
  not cross processes.

### Changed

- A modifier the chosen command does not read is a usage error (exit 2) that
  names the commands that do read it; it used to be ignored. `--map --flow`,
  `--atlas --html`, `--orient X --html` without `--flow` and `--config` with
  `--mcp` are examples. A negative `--limit` is also a usage error.
- `--duplicates`, `--sequence` and `--propose` exit 2, with the message on
  stderr, when a target does not resolve; they exited 0. Two forms still
  exit 0: `--duplicates X --json` and `--sequence 'project▸X' --json`.
- `--exists` skips files under `[duplicates] exclude`, so a copy that lives
  only there is no longer offered as a match.
- `--orient` and `mcview_orient` no longer list test code as homonyms:
  symbols in the `test` area, or in Rust under `#[cfg(test)]`, are left out.
- `--init` recognizes more test files by name, such as `*_test.ts`,
  `*_tests.py` and `*-test.py`. A config written by an earlier version may
  now get the out-of-date warning.
- `--init` no longer writes `dirs = ["./"]` when it finds no root: that line
  matches no file. It says that no root is declared and how to declare one.
  `--status` and `mcview_status` warn about a config that already has it.
- `--locks`: a `src`, `dst` or guarantee that is not text gives EMPTY and exit
  1, and names the contract and the field.
- `mcview_orient` returns `flow` only when it is asked for.
- `--status`: a TypeScript or JavaScript file such as `install-test.ts` is no
  longer taken for a test by its name, so its symbols can carry the
  `chequeo` signal.
- `--atlas --from` with a door declared as a bare name starts from that
  symbol, not from its whole file.
- Files in the declared `test` area no longer carry mass, even when they are
  not in `[roots] dirs` or sit under `product_dirs`. In those projects the
  percentages of `--map`, `--modules`, `--atlas`, `--blueprint` and `--orient`
  change; liveness levels do not.
- `--seams --json` lists in `in_product` the literals that product code
  writes, as `mcview_seams` already did.
- `--orient X --flow --cross` also works with `--mermaid sequence` and
  `--html`, which draw the crossings; `--mermaid map` still refuses it.
- `--bridges` names the projects that do not declare `[seams]` when it finds
  no bridge, and no longer suggests it when all of them do.
- The first analysis in a new linked git worktree starts from the main
  checkout's cache, which it only reads, instead of parsing every file.
- `--orient` with a warm cache answers in half the time or less: it read the
  files that hold same-named functions twice, one at a time.

### Fixed

- A Rust `Command` built in parts sums its words by position in the file:
  `c.env(…).arg("config")` before `c.arg("limpiar")` no longer reports
  `config limpiar` as a lost invocation.
- `--atlas`, `--decisions --html` and `--route --html` opened as an empty
  canvas; they draw their nodes and edges again.
- The runtime census is read from `.mcview/` and `.salud/`, as the README
  says. It was looked for in `mcview/` and `salud/`, which are no longer
  read: move your `*liveness*.jsonl` files if you had them there.
- `--duplicates`, `--exists` and their MCP tools respect `[duplicates]
  min_statements`; they always used 4, which is still the minimum.
- `--exists` recognizes a Python copy with one extra statement, as it
  already did in the other languages.
- `--islands` shows again where to cut the first file it says to split.
- An invalid `consumes_tool` pattern in `[seams]` is a warning that names it,
  and the other keys are still read; it used to stop the command.
- `--check-dead` prints where it found each match, up to three per symbol,
  and with `--git` the date and commit in which each symbol was born.
- `--check-dead --git` gives the oldest commit that names the symbol, not the
  newest, and looks in the repository of `--root`.
- `--diff` and `--views` read the git repository of the config file, so
  `--config` works from any directory.
- `--reindex` counts the symbols and files of every language, the same totals
  as the summary; it only counted Python files.
- `--views`: the evolutionary view counts files of every language, not only
  Python.
- `path::symbol` and `path:line` work as doors in `--atlas --from` and
  `--blueprint`, and as `project▸path::symbol` or `project▸path:line` in
  `--sequence` and `--route`. `--decisions` also accepts `project▸name` and
  `project▸door`.
- `--sequence --html` shows the `×N` of repeated steps, as the text does.
- The `--init` summary counts the roots it writes to `mcview.toml`; it kept a
  separate count that could announce more.
- A running MCP server notices edited, new and deleted files in every
  supported language.
- Python: `globals()["name"]` and `globals().get("name")` with a literal name
  count as a use of that function or class of the same file, which was listed
  in DEAD_CANDIDATE. A computed key still resolves to nothing.
- Rust: a variable taken from a struct or enum pattern (`match`, `if let`,
  `while let`, `let … else`) has the type its field declares, so
  `attribution.name()` counts as a use of `Attribution::name` and `--diff`
  reports it when the last one goes away.
- Rust: a name imported from another crate no longer points at a project symbol
  that only shares its name (#232). `json!` resolves only to macros, `gpui::Task`
  only to that crate or to what it re-exports, `ChangeKind::Delete` only through
  `ChangeKind`, and a private symbol takes no uses from another crate.
  Dependencies declared as `name.workspace = true` or `[dependencies.name]` are
  recognized, and a function called through `$crate::…` inside a macro counts as
  used.
- Rust: the name a closure binds (`|name| …`) no longer counts as a use of a
  function or method called `name`. It kept unused symbols alive and hid from
  `--diff` that their last real use was gone.
- Rust: a method call through a chain (`a.field.method()`, or a call on what
  a project function or method returns) resolves to the type the code
  declares, so a method used only that way is no longer listed in
  DEAD_CANDIDATE. An ambiguous chain stays as it was.
- Rust: a closure parameter without a type (`|x| x.name()`) no longer takes
  the type of an outer `x`, and a `let` inside the value of
  `let (a, b) = { … }` shadows the outer variable too.
- `mcview_locks`, `mcview_orient` and `mcview_status` give the same answers as
  the terminal, and `mcview_route` and `project▸door` work in a workspace.
- `mcview hook` no longer says that a file the session created, with the Write
  tool or a redirection, was changed by a shell command.
- The opencode plugin also orients the file a command changed when the command
  already carried a note, and orients each file again after a compaction. Print
  it again with `mcview hook --setup opencode` to get both.
- Rust: a `main.rs` declared as an exact file in `[roots] dirs` now seeds
  only its top-level `main` as a root, so an unused function in that file
  is reported `DEAD_CANDIDATE` instead of silently kept alive by its file.
  Declared folders, a declared `src/lib.rs`, `#[test]` code and `build.rs`
  are unchanged. What the compiler or linker enters on its own
  (`#[global_allocator]`, `#[panic_handler]`, `#[no_mangle]`,
  `#[export_name]`, also wrapped in `#[unsafe(...)]`) and a function called
  bare from an invoked `macro_rules!` body stay alive.

### Removed

- The standalone `mcview-extract` binary; 0.3.2 is the last release that ships
  it. `mcview` has the extractor built in and never called it. The installers
  no longer install it, and on update they delete the old copy only when they
  can verify that they installed it; otherwise they leave it and say so.

## [0.3.2] - 2026-12-22

Patch release, and the first one published since 0.3.0: 0.3.1 was tagged but
its binaries never came out, so upgrading also brings everything listed under
[0.3.1](https://github.com/mcalza96/mcview/blob/v0.3.2/CHANGELOG.md#031---2026-12-22),
including the fix for the panic on Go code with non-ASCII text. On top of
that, `--diff` notices subcommands nobody launches any more, `--init` reads
each manifest one way, and four misreadings of Rust, Go and Astro are fixed.

### Added

- `--diff`: `invocaciones_perdidas` lists the project's own subcommands that
  production code launched in the base and no longer launches in HEAD, with
  the `file:line` of each lost invocation. It reads calls in Python and Rust;
  shell scripts and commands built as text are not seen.

### Changed

- `--exists` names the modified copies of one function, not only the
  identical ones: a copy with one extra statement or one changed call still
  counts, and every entry named in a tie is a version of the first.
- `--init` reads each manifest the same way at the root and in a package.
  `[project.scripts]` is parsed as TOML (single quotes, inline tables,
  `[extra]`, modules under `src/`) and `external` is written relative to
  `[project] root`.
- `--init`: an invalid `pyproject.toml` or `package.json` no longer
  contributes entry points, and a root `main` that is not code (`.d.ts`,
  `.css`, `.json`) is no longer listed.
- `--init --json` also reports the convention folders the config already
  declared, and the out-of-date config warning respects `[exclude]`.
- `mcview-extract` no longer emits `depends`, `conditional` and `in_loop` on
  await steps; no view read them.
- `uninstall.sh` exits 1 when it cannot restore what it replaced.

### Fixed

These can change `--status`, `--duplicates` and `--decisions` in Rust, Go and
Astro projects.

- Rust: `#[cfg(test)]` is read as a predicate and per item. `not(test)` and
  `feature = "test"` no longer count as test code, and only `#![cfg(test)]`
  marks the whole file.
- Go: in `// +build` lines a space means OR and a comma means AND.
- Astro: a renamed import keeps its original name, so what it imports is no
  longer reported dead.
- Rust and Go: two independent `if` statements are no longer reported as one
  fork; each branch names its `if` and its arm, as in Python.

### Removed

- Leftovers of the retired Python version and code no command used, with no
  change in what the commands answer.

### Performance

- The out-of-date config check inside `--status` went from 288 ms to 65 ms
  on a large TypeScript repository (smallest of three runs).

## [0.3.1] - 2026-12-22

Tagged but never published; its changes ship in 0.3.2.

Patch release: Go code with non-ASCII text no longer panics, and the round of
work after 0.3.0 lands: sharper `--diff`, `--exists` and `--orient` answers,
a one-command install, and a faster analysis with less memory.

### Added

- `--diff --json`: `lost_last_product_use` (symbols defined in both sides
  with a direct product use in the base and none in the head, plus their
  base evidence lines), `movidas` (moved twins, counted apart) and, per
  changed body in Rust, `changed_symbols[].untouched_arms` (the sibling
  `match`/`if` arms the diff did not touch, as `{loc, arm}`). Each
  introduced twin carries its `confidence` and the `components` behind it.
- `--exists`: a second signal besides the skeleton's shape, from the names a
  symbol references (calls, methods and fields, types); each match says
  which one found it (`signal`: `shape`, `calls` or `both`) and its
  `overlap`.
- One-command install without a Rust toolchain: `scripts/install.sh`
  (macOS/Linux) and the new `scripts/install.ps1` (Windows) download the
  latest release, check its `sha256` and report the version, `PATH` and the
  next step; `--from-source` keeps the build-from-checkout path.
- `xtask oraculo-rust`: a compiler oracle that measures Rust call
  resolution against `rustc`'s MIR over pinned crates (a measurement apart,
  never part of the gate).

### Changed

- `--orient`: the text starts with `firm users: N (M in production)` and
  `--json` adds `firm_users` and `firm_users_production`. A symbol target
  counts firm references to that symbol (a module-level reference counts
  when it comes from a product file) and production counts only origins in
  product code.
- Targets accept `path::symbol` and `path:line` to pin one definition, in
  `--orient`, `--sequence`, `--process` and the MCP (its tool descriptions
  say so); product definitions come before external homonyms, and a name
  with several definitions lists each candidate (`candidates`/`excluded` in
  the JSON) instead of guessing.
- `--diff`: the headline counts one row per new function by its best twin
  and reads `N likely duplicates, M shape-only`; a moved original is
  reported apart (`N moved twin(s), not counted`), test-test pairs are not
  listed (also under `#[cfg(test)]` in `src`), and shared calls and fields
  weigh by rarity. The signals are in English and capped at five names.
  `perdieron_produccion` (reachability from product roots) stays apart from
  the new direct-call list.
- `--status` with an unknown state exits 2 and names the valid states (also
  when the value is missing), and `mcview_status` returns an error instead
  of an empty level.
- `[exclude].dirs` entries with a trailing slash or a path now exclude for
  real, by one rule shared by the index, `--exists`, `--reindex`, `--reach`,
  the MCP stamp and `mcview-extract`; an entry that matches nothing warns
  once on stderr.
- The hook's session guide, the MCP instructions and `--init` share one
  five-line question→command card (`skills/mcview/references/card.md`), and
  the compaction reminder keeps its label and the most recent file names
  when it is trimmed.
- Rust resolution: `self.m()` inside `impl T` resolves as `T::m` when the
  impl lives in another file, and does not stay firm on a homonym `T` from
  another module; a trait method declared in the local crate is local for
  generic, `Self` and associated-type receivers.
- The on-disk caches changed format: the first command after upgrading
  analyzes once and later ones are warm again.
- The release profile uses thin LTO and one codegen unit.

### Fixed

- Go: non-ASCII text in comments, strings, struct tags, interfaces or
  identifiers no longer panics the graph or the extractor (the scan cut
  `&str` in the middle of a character). Both scans advance by whole
  characters now.
- `--orient <target>` that does not resolve exits 2 with the message on
  stderr, instead of printing an empty orientation and exiting 0;
  `mcview_orient` returns `isError: true` with the same error payload.
- `--diff`: `callers_outside_diff` and `callers_total` count only real call
  sites, with the caller's real line; synthetic graph links (trait→impl
  dispatch, owner→item, impl star, Go embedding) are not callers.
- `--exists`: a tie between two copies of the same original no longer
  silences every warning; all copies are named before any other look-alike.

### Performance

The optimization round after 0.3.0. Each row is the smallest of three runs
in its ticket's report, against that ticket's own base, on a 1.4M-line
TypeScript repository (the `--views` row on the project's workspace), so the
rows do not add up to one before/after:

| command | before | after |
|---|---|---|
| cold analysis | 240.05 s CPU | 47.59 s CPU |
| `--atlas` | 21.60 s | 2.88 s |
| `--services` | 4.07 s | 0.91 s |
| `--exists` | 2.32 s | 0.41 s |
| `--hierarchy` peak memory | 1785 MB | 507 MB |
| `--views` peak memory | 1484 MB | 1095 MB |

`--orient --flow` went from 8.64 s to 0.66 s and `--blueprint` from 7.07 s
to 0.43 s. Generated files are detected once per tree stamp, not per
command; facts are stored per field and decoded only as used; `--exists`
reads its fingerprint and signature from a per-file memo; `--views`
memoizes its result; duplicates use dense signatures, sequence walks a
cursor, and matrix products no longer retain pruned memory.

## [0.3.0] - 2026-12-21

Performance release: the round of 2026-12-17 made the daily commands faster
and a few visible changes ride along, which is why this is a minor and not a
patch. The full timing table, regenerated with `xtask latencia`, is in the
README's «How fast».

### Added

- `mcview hook`: orientation before the first read or edit of a file, for
  Claude Code, Grok and opencode (`hook --setup <editor>`), also from a
  worktree and for the files a shell command names.
- MCP: `mcview_exists` and `mcview_diff` now answer (they were declared but
  stubbed), and the server instructions say when to use each tool.
- `--sequence --all --full` (every reached symbol) and `--sequence --all --weak`
  (follow the weak edges too), `--exists --lang ID` (the candidate's language)
  and `--diff --fan-in N` (new edges into symbols that already had N callers).
- `google/shlex` joins the regression corpus.
- Windows: the binaries build and ship as `.exe` in the release `.zip`, and
  the install script checks the real MCP configuration instead of assuming it.

### Changed

- A repository that has not been measured before pays the cold analysis once:
  the tree stamp and the packed facts make every later run warm.
  `--exists` reads the facts cache instead of opening the index, `--diff`
  reuses its base snapshot, `--orient` decodes only the homonym files of its
  target, and communities are cached for `--hierarchy`, `--islands`, `--k` and
  the `--modules` groups.
- `--diff` lists `changed_symbols`, the new edges into already-shared symbols,
  and what a removal leaves alive only through tests or an ambiguous name.
- `--orient` of a module or file lists firm callers per public function and
  prints `end_line`; `--sequence` starts at the symbol you ask for (or at a
  declared surface) and `--all` follows firm edges.
- `--locks` exits 1 when a contract is BROKEN, and the MCP reports it.
- Rust resolution: cross-crate calls written with the package name resolve
  firm, a project glob no longer makes receiver calls firm, trait-to-method
  edges are scoped when traits share a name, and a native receiver without
  evidence no longer spreads edges.
- Homonyms: a project's own `use super` is not delegation, and delegation is
  no longer read as an identical body.
- `--init` skips build output marked with `CACHEDIR.TAG`.

### Fixed

- The derived cache is invalidated when the code that derives it changes, and
  indexing no longer enters worktrees or nested repositories.
- The per-file facts in the pack are now compressed and versioned (MCF1); the
  derived cache is a compact blob with interned strings.

### Performance

Before: the 0.2.0 code measured during the performance round (T-RUST-19CS and
T-RUST-19CT reports, and the ticket for `--exists`/`--hierarchy`). After: this
release, `xtask latencia`, on the same 1.4M-line corpus repository (openship).
Each row names its own arguments; the machine differs between rounds, so read
the ratio, not the decimals.

| command | before | after |
|---|---|---|
| `--json` (summary) | 2.86 s | 1.20 s |
| `--map` | 4.43 s | 0.90 s |
| `--hierarchy` | 13.8 s | 2.46 s |
| `--exists <file>` | 161 s | 4.35 s |

`--json` and `--map` before come from the T-RUST-19CS report; `--hierarchy`
and `--exists` from the ticket. The ticket does not say which file `--exists`
was measured on, and the "after" uses the largest file of the repository: the
inputs may differ, so that ratio is not exact. The other commands of the round
are in the README table.

## [0.2.0] - 2026-12-15

First public release: mcview measures a repository you have not read and tells
you what shape it has, from today's AST, in seconds.

### Added

- Two Rust binaries with no runtime interpreter: `mcview` (all views, CLI and
  MCP server) and `mcview-extract` (per-file fact extraction for Python,
  TypeScript, Go and Rust, compiled in).
- Views over the measured graph: census, `--map` (usage mass), `--orient`
  (what an area is and how it works), `--sequence` (what happens, in what
  order), `--blueprint`, `--seams`/`--bridges` (how repositories join),
  `--locks`/`--propose` (whether a connection still holds), `--diff` (what a
  change did), `--services`, `--latency`, `--walkthrough`, `--status`
  (`DEAD_CANDIDATE` hypotheses, never deletion orders), duplicates, modules
  and communities. Every number ships with what it does not claim.
- MCP server (`mcview --mcp`, 14 tools) over the same index as the CLI, plus
  the `skills/mcview/` agent skill.
- `mcview --init`: derives `mcview.toml` (entry points, surfaces) from what
  the project already declares instead of from memory.
- `mcview --version` prints the workspace version.
- Warm queries in ~0.1 s via the packed per-file facts cache
  (`.mcview/cache/pack.frm`); the cache holds facts, never the resolved graph.
- CI on every PR and push to `main` (Linux + macOS) and downloadable release
  binaries with `sha256` checksums (see `## Install` in the README).

### Changed

- The Rust binary pair replaces the old Python script: installing and running
  mcview no longer needs an interpreter or package-manager modules — only the
  build needs a Rust toolchain.
- The pre-write gate, the strict gate (`cargo run -p xtask -- .`) and the
  19-check real-repo regression run on the Rust workspace.
