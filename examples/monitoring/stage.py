"""Stage the two release patrol roles without installing a schedule or grants."""
from pathlib import Path
import sys

SOURCE = Path(__file__).resolve().parent
sys.path.insert(0, str(SOURCE.parent))
from sdk_build import stage_agent


if __name__ == "__main__":
    stage_agent(SOURCE, "observer", assets=("agents/reviewer/agent.toml",))
