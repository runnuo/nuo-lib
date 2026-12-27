"""Build the public handbook and reuse the RAG example's glossary package."""
from pathlib import Path
import sys

SOURCE = Path(__file__).resolve().parent
sys.path.insert(0, str(SOURCE.parent))
from sdk_build import stage_agent


if __name__ == "__main__":
    stage_agent(
        SOURCE,
        "researcher",
        tool=("handbook", "handbook_search"),
        shared_tools=((SOURCE.parent / "rag", "policy-glossary", "policy_glossary"),),
    )
