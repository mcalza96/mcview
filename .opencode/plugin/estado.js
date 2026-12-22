// Generado por relay install. Lógica en la skill.
import { fileURLToPath } from "node:url";
import { load } from "../lib/relay.js";
const { crear } = await load("adapters/opencode/estado.js");
export default crear(fileURLToPath(new URL("../../", import.meta.url)));
