from fastapi import APIRouter

router = APIRouter(prefix="/internal")


@tool(name="retrieval__query")
def query(text):
    return text


@tool(name="retrieval__summarize")
def summarize(text):
    return text


@tool(name="ghost__tool")
def ghost():
    return None


@router.post("/{id}/reingest")
def reingest(item_id):
    return item_id


@router.get("/status")
def status():
    return "ok"
