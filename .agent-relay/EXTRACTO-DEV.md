# Extracto para devs

> Generado por `relay generar` desde la skill. No editar a mano.

## Entrega

**One-shot devs, strictly.** Each dev session receives exactly one task: one ticket part or
   one return. It completes the report in place (the launcher creates it
   first; `entregar` recreates it when missing), registers it with
   `entregar`, and stops (the board row is derived; it does not edit it). It does not
   accept a second task, a follow-up question, or a «while you're at it».
   - Questions for the dev go into the next task's prompt, in a new session.
   - The supervisor checks this in the runtime's records: a session with more than one prompt is a process failure,
     and it is recorded.
   - Why: in the project this skill comes from, 7 of 18 sessions on one day took several tasks. The
     longest one took 7 prompts and ran for 3.5 hours with 58 test runs. A prompt meant for one
     agent landed in another agent's session. Old context made later tasks slower and harder to
     verify.

### 2. The logbook

The report ends with a section `## Logbook` of at most 10 lines, **without times**:

- the phases, in the dev's words: «read X, tried Y, Y failed because Z, switched to W»;
- what was repeated, and why;
- where it got stuck or waited;
- what would have saved time: missing context in the ticket, a command, a permission.

No times and no counts, because those come from the runtime's records. Agents estimate and invent times, and
in the original project an agent wrote 23:00 for work done at 18:26. The logbook is the editorial
part: why the agent took the path it took. The records are the verifiable part.

The supervisor compares them. If the logbook says «ran the suite once» and the records show six runs, that
is a finding, just like a mismatch in the evidence.

## Evidencia literal

**Evidence is literal.** Every claim in a report comes with the exact `$ command` and its
   output, pasted as is: no `...`, no hand-written diffs, no hand-written `ls -l`, no estimated
   times.

## Prohibido

### Evidencia visual

El dev no saca capturas ni hace verificaciones que necesiten login. No usa la cuenta del dueño, ni
cookies firmadas, ni cuentas de prueba, ni previews con sesión. Su evidencia es código, tsc, tests y
cualquier comprobación sin sesión. En el reporte deja la sección `## Qué mirar con sesión`: rutas,
viewport, tema y qué debe verse. El PO la usa para levantar un localhost y mostrársela al dueño. El
guard bloquea los intentos (regla `sesion-solo-po`).

Por qué: en una semana, 9 de 31 devoluciones fueron por capturas con el código ya aceptado. Para
conseguirlas, los devs forjaron la cookie del dueño contra producción.

- El supervisor **no devuelve** un ticket por falta de capturas. Si `Qué mirar con sesión` falta o es
  vaga, es una nota, salvo que el cambio no se pueda revisar sin ella.
- Un ticket o prompt no pide capturas al dev. Si la vista no necesita sesión (una página pública),
  la mira el PO en su localhost igual.

### Forbidden tests

- **«The real output of case X passes.»** That test encodes the overfit: it turns the flagship
  case into a constant.
- **Production code that names a known case.** Add a guard test that scans the production code for
  the names of the iteration and validation cases, and fails if any appears.
- **Tests built from items of the hidden set.** Use a new synthetic example, with invented names,
  that reproduces the shape of the problem.

## Antes de tocar código (regla 13)

**Orient before touching code.** Before changing code, the dev and the supervisor ask a structural
    tool what is already there. A duplicate is born from code nobody looked at. With mcview:
    - `mcview --orient <file>` before the first edit of a file you did not write. Read the users
      it lists with firm evidence.
    - `mcview --sequence <entry> --all` before extending an entry point. The branches a
      step-by-step reading skips are where a second copy of existing logic starts.
    - `mcview --exists <draft>` before writing a new function. Not for Rust until mcview fixes
      its false «does not exist» there.
    - `mcview --diff` against main before delivering. Nobody asks the dev to paste these
      outputs: the delivery reads the session's own calls and warns, and the lenses judge the diff.
    - Before reading an external source (store, GitHub, git, receipts, STATUS,
      `.pm-sessions.json`, notices) or deciding a flow fact, name its owner in
      `proyecto.toml` (`[hechos]`/`[fuentes]`). If it is not there, add it with its owner
      and justify it in the report. Never add a second reader: call the owner.

    Its results are structure, not execution: `DEAD_CANDIDATE` is a hypothesis and a duplicate is
    a shape. Neither one authorizes a change.

## Tests rápidos

**Fast, single-run tests.** The dev runs only the affected modules (`-p`/`-k` or the
   affected-module list); the full suite belongs to the gate, which runs it once per tree.
   A suite is run once to a file, and then that file is filtered. The
   timeout is at least as long as the command. Costly fixtures (a git repo, a service) come from
   one shared primitive, enforced by a uniqueness test whose list of offenders only shrinks; the PO
   tickets the primitive, never each slow test.

### Run once, then filter

```
$ <suite command> > /tmp/suite.txt 2>&1; echo "exit=$?"
$ tail -n 5 /tmp/suite.txt
$ grep -n "FAIL\|ERROR" /tmp/suite.txt
```

- Don't re-run the suite to see a different part of its output.
- Paste the filtering commands as evidence, as `evidence.md` requires.

### Don't repeat, don't poll

- The full suite runs once per tree, in the gate. The dev runs only the affected files
  (`-p`/`-k` or the affected-module list), until the closing verification. The supervisor verifies
  with the gate row and never re-runs the suite. It re-runs every other pasted command anyway.
- Never wait with `sleep N` in a loop. Do not raise the timeout: anything
  past ~2 min (`entregar`, tests, clippy) goes only to the background.
  Continue with what does not depend on its result (the report, the next
  edit) and, if nothing is left, end the turn: the session resumes with
  the result. Wait in the foreground only for `wait <pid>` or a script
  that blocks on its own lock.
- Why: on one project, three days of dev sessions spent 66 minutes in `sleep` polling and 36
  minutes re-running a suite that had already passed, against 235 minutes writing code.
