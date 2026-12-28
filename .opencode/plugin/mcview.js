// mcview for opencode: at the start of each session, the guide `mcview hook`
// answers to SessionStart rides on every request of the session (the context
// hook runs per request, so the guide is asked once and the same text is
// added each time); before the first read, single-file search or edit
// of each file in a session, the tool's result carries mcview's
// orientation of that file (who uses it, what it depends on, same-name
// copies) - one orientation per file, shared between reading, searching
// and editing; before a shell command that names a file it will write,
// the same orientation runs ahead of the command; after a shell command,
// its result carries the orientation of a file the command changed;
// after a compaction, each file is oriented again. It asks
// `mcview hook`, the same entry the Claude Code and Grok hooks use. Fail-open:
// any error, a missing index or a slow view adds nothing and never blocks the
// tool.
import { spawnSync } from "node:child_process";
import { statSync } from "node:fs";
import { isAbsolute, resolve } from "node:path";

const EDIT = new Set(["edit", "write", "multiedit"]);
// Reading is when the agent decides what to touch: the first read orients too.
const READ = new Set(["read"]);
// Searching inside one file is reading it: it orients like a first read.
// Folder searches, a missing `path` and missing files stay quiet and do
// not even ask the binary (checked with statSync below).
const SEARCH = new Set(["grep"]);
// A shell command can change files without the edit tools: parse writes on
// execute.before and find post-hoc changes with git on execute.after.
const SHELL = new Set(["bash", "shell"]);
// The service that runs plugins may not see your shell's PATH: MCVIEW_BIN
// names the binary when `mcview` alone does not find it.
const BIN = process.env.MCVIEW_BIN || "mcview";

function ask(payload) {
  try {
    const r = spawnSync(BIN, ["hook"], {
      input: JSON.stringify(payload),
      encoding: "utf8",
      timeout: 5000,
    });
    if (r.status !== 0 || !r.stdout) return "";
    const out = JSON.parse(r.stdout);
    return (out && out.hookSpecificOutput && out.hookSpecificOutput.additionalContext) || "";
  } catch {
    return "";
  }
}

function append(result, note) {
  if (typeof result === "string") return result ? `${result}\n\n${note}` : note;
  if (!result || typeof result !== "object") return result;
  if (Array.isArray(result.content)) {
    result.content.push({ type: "text", text: note });
    return result;
  }
  if (typeof result.output === "string") {
    result.output = result.output ? `${result.output}\n\n${note}` : note;
    return result;
  }
  if (typeof result.content === "string") {
    result.content = result.content ? `${result.content}\n\n${note}` : note;
    return result;
  }
  return result;
}

// The guide is asked once per session and the same text rides on every
// request: asking again could change it and break the model cache. The
// cache is capped: the oldest session drops out.
const GUIDE_MAX_SESSIONS = 32;

export default {
  id: "mcview.hook",
  setup: async (ctx) => {
    // The note waits here between the hooks before and after the same call
    // (opencode gives both the same `id`, not the same event object).
    const notes = new Map();
    const guides = new Map();
    const cwd = () => (ctx.location && ctx.location.directory) || process.cwd();
    const guideFor = (sessionID) => {
      const key = sessionID || "opencode";
      if (guides.has(key)) return guides.get(key);
      const text = ask({ hook_event_name: "SessionStart", session_id: key, cwd: cwd() });
      guides.set(key, text);
      while (guides.size > GUIDE_MAX_SESSIONS) guides.delete(guides.keys().next().value);
      return text;
    };
    // An opencode without `session.hook` (older plugin API) gets no guide;
    // the tool hooks below still register, and a failed registration must
    // not take them down with it.
    try {
      if (ctx.session && typeof ctx.session.hook === "function") {
        await ctx.session.hook("context", async (event) => {
          try {
            if (!event || !Array.isArray(event.system)) return;
            const text = guideFor(event.sessionID);
            if (!text) return;
            // One copy per request, even if this handler runs twice on the
            // same event (a retry, a rebuild after a compaction).
            const present = event.system.some(
              (part) => part && typeof part === "object" && part.text === text
            );
            if (!present) event.system.push({ type: "text", text });
          } catch {}
        });
      }
    } catch {}
    await ctx.tool.hook("execute.before", async (event) => {
      try {
        const tool = String(event.tool || "").toLowerCase();
        const input = event.input || {};
        let note = "";
        if (EDIT.has(tool)) {
          note = ask({
            hook_event_name: "PreToolUse",
            tool_name: "Edit",
            session_id: event.sessionID || "opencode",
            cwd: cwd(),
            tool_input: { file_path: input.filePath || input.path || "", content: input.content || "" },
          });
        } else if (READ.has(tool)) {
          note = ask({
            hook_event_name: "PreToolUse",
            tool_name: "Read",
            session_id: event.sessionID || "opencode",
            cwd: cwd(),
            tool_input: { file_path: input.filePath || input.path || "" },
          });
        } else if (SEARCH.has(tool)) {
          // Only a single existing file orients; the binary itself decides
          // the rest (once per file and session, MCVIEW_HOOK_READS=0).
          const target = input.path ? String(input.path) : "";
          if (target) {
            try {
              const abs = isAbsolute(target) ? target : resolve(cwd(), target);
              if (statSync(abs).isFile()) {
                note = ask({
                  hook_event_name: "PreToolUse",
                  tool_name: "Read",
                  session_id: event.sessionID || "opencode",
                  cwd: cwd(),
                  tool_input: { file_path: target },
                });
              }
            } catch {}
          }
        } else if (SHELL.has(tool)) {
          const command = input.command || input.cmd || "";
          note = ask({
            hook_event_name: "PreToolUse",
            tool_name: "Bash",
            session_id: event.sessionID || "opencode",
            cwd: cwd(),
            tool_input: { command },
          });
        }
        if (note && event.id) notes.set(event.id, note);
      } catch {}
    });
    await ctx.tool.hook("execute.after", async (event) => {
      try {
        const found = [notes.get(event.id)];
        notes.delete(event.id);
        if (SHELL.has(String(event.tool || "").toLowerCase())) {
          const input = event.input || {};
          // Asked even with a note from before: the command may have changed
          // a second file that its text does not name.
          found.push(ask({
            hook_event_name: "PostToolUse",
            tool_name: "Bash",
            session_id: event.sessionID || "opencode",
            cwd: cwd(),
            tool_input: { command: input.command || input.cmd || "" },
          }));
        }
        const note = found.filter(Boolean).join("\n\n");
        if (!note) return;
        if (event.result !== undefined) event.result = append(event.result, note);
      } catch {}
    });
    // A compaction erases the orientations from the model's context: forget
    // what was shown, so each file is oriented again. Not awaited: the stream
    // lives as long as the plugin.
    (async () => {
      for await (const event of ctx.event.subscribe({ types: ["session.compaction.ended"] })) {
        ask({ hook_event_name: "PostCompact", session_id: event.data.sessionID, cwd: cwd() });
      }
    })().catch(() => {});
  },
};
