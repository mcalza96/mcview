// Generado por relay install. Lógica en la skill.
import { homedir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
const skill = process.env.AGENT_RELAY_SKILL || join(homedir(), ".agents/skills/agent-relay");
export const load = (file) => import(pathToFileURL(join(skill, file)).href);
