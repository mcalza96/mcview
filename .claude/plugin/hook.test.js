// Generado por relay install. Lógica en la skill.
import { fileURLToPath } from "node:url";
import { load } from "../lib/scrum.js";
const { crear } = await load("adapters/claude/hook.test.js");
export default crear(fileURLToPath(new URL("../../", import.meta.url)));
