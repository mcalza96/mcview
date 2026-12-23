## The runtime census

Where code is resolved by name — plugins, platform adapters, dispatch tables, an agent's tools —
no static analysis reaches, and a low number there means "I cannot see it", not "unused". This is
the 0.05%-of-mass subsystem from earlier: half of it had run.

**mcview ships no probe** (T-RUST-14C, D-18: zero `.py` files versioned in this repo). The
reference Python probe that lived in `docs/liveness_probe.py` was deleted with that decision.
What remains is the Rust reader — `--runtime` — because the contract was always the **format**,
never the probe: a producer has to run inside the measured project's deployed process, so if a
project wants a census it writes or copies its own probe there, and mcview reads only the JSONL
it leaves behind. Format: one JSON object per line, appended:

```json
{"f": "/app/api/routers/x.py", "q": "create_user", "l": 42, "t": 1786055053}
```

- `f` — absolute path inside the running process; mcview trims it to a project-relative path by
  the longest suffix that is a known file, with no declared prefix to age out.
- `q` — qualified name of the code object; mcview takes the last dotted segment, so methods
  match their own name.
- `l` — first line of the code object; matched against the inventory with ±3 tolerance, because
  a probe stamps the code object's first line and the inventory stamps the `def` line.
- `t` — unix seconds of first sighting; used for the observed window and ordering.

It only promotes to alive, never demotes to dead.

### What has to be true for anything to be recorded

That is the producer's side, and mcview cannot verify it from outside. Its failure modes —
probe not shipped in the image, switched off by default, running in a process the census never
sees — all fail **silently and identically**: an empty census, which reads as "nothing ran" when
it means "nothing was measured". Before believing a census, check that it MEASURED (the file
exists and has lines), not that a switch was set.

### What has to be true for mcview to read it

| condition | note |
|---|---|
| Files land in `<project root>/.mcview/` or `<project root>/.salud/` | the producer writes there, or copy them in. (`.salud/` is read too, for censuses predating the rename.) |
| Filename contains `liveness` | anything else in that directory is ignored. |
| The path resolves to a file in the project | the container path (`/app/api/x.py`) is trimmed by the longest suffix that is a known file — no declared prefix to age out. |
| Symbol matches file **+ name + line** (±3 tolerance) | by name alone, a project's 96 `main`s would all be confirmed by the one that ran. The tolerance exists because the probe stamps the code object's first line and the inventory stamps the `def` — with decorators those differ. |

### Two traps that produced an empty census, both measured

- **The probe was not in the baked image.** The variable was set, the service was up, the file was
  never written.
- **The container started the service in-process**, so the `main()` holding the call never ran.
  Wiring it at module import fixed it.

Both looked identical from outside: producer "on", census empty. A probe wired to never block
startup fails quietly by the same choice, so the cheap countermeasure is on the producer's side:
expose whether it is actually recording somewhere reachable.

### Reading it

Something absent may have run outside the observed window, sat behind an `if`, or run in a process
with no probe. And it is **one window**: a module that only runs in a scheduled task shows zero
and is not dead. For fine-margin decisions, leave it running for days, not minutes.

If a `DEAD_CANDIDATE` shows up as executed, that is not a detail: the static analysis was wrong and
a root is undeclared. Fix the `.toml` before reading anything else in that run.
