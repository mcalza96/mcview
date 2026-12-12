def run():
    db.table("platform_access_grants")
    db.table("only_backend_table")
    client.rpc("resolve_turn")
    call = "/api/v1/ingestion/internal/{id}/reingest"
    return call
