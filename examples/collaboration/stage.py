"""Build the offline dispatch tool and stage the three coordinating roles."""
from pathlib import Path
import sys

SOURCE = Path(__file__).resolve().parent
sys.path.insert(0, str(SOURCE.parent))
from sdk_build import stage_agent


if __name__ == "__main__":
    stage_agent(
        SOURCE,
        "coordinator",
        tool=("dispatch-notes", "dispatch_notes"),
        assets=("agents/planner/agent.toml", "agents/reviewer/agent.toml"),
    )
