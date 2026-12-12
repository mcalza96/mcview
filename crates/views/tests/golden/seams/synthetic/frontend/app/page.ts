export async function load() {
  const path = `${API_URL}/api/v1/ingestion/internal/{id}/reingest`;
  const tool = "retrieval__query";
  db.table("platform_access_grants");
  client.rpc("resolve_turn");
  const other = "/api/v1/unknown/thing";
  return { path, tool, other };
}
