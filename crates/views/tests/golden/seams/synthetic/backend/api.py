from fastapi import APIRouter, FastAPI

from routes import ops

v1_router = APIRouter(prefix="/api/v1")
v1_router.include_router(ops.router, prefix="/ingestion")
app = FastAPI()
app.include_router(v1_router)

GRANTS_PATH = "/api/grants"
