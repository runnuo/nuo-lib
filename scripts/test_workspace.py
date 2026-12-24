"""Exercise the development entry point with disposable Git worktrees."""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile
import unittest


SCRIPTS = Path(__file__).resolve().parent
HOSTS = ("nuo-server", "nuo-cli", "nuo-desktop")


class Workspace(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="workspace test ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1",
                        GIT_AUTHOR_NAME="Test", GIT_AUTHOR_EMAIL="test@example.org",
                        GIT_COMMITTER_NAME="Test", GIT_COMMITTER_EMAIL="test@example.org")
        source = self.root / "nuo-lib/scripts/workspace"
        shutil.copytree(SCRIPTS / "workspace", source)
        self.launcher = source / "dev"
        self.command(self.launcher, "install")

    def command(self, *args, ok=True):
        result = subprocess.run(args, cwd=self.root, env=self.env, text=True,
                                capture_output=True)
        self.assertEqual(result.returncode == 0, ok, result.stderr)
        return result

    def pair(self, host):
        self.command("git", "init", "-b", "main", host)
        self.command("git", "-C", host, "commit", "--allow-empty", "-m", "base")
        self.command("git", "-C", host, "worktree", "add", "-b", "local", "../" + host + "-local")

    def test_preserve_existing_instructions(self):
        self.command(self.launcher, "install")
        doc = self.root / "README.md"
        doc.unlink()
        doc.write_text("owner notes")
        self.command(self.launcher, "install", ok=False)
        self.assertEqual(doc.read_text(), "owner notes")

    def test_refuse_wrong_branch_and_unrelated_repository(self):
        self.pair("nuo-server")
        local = "nuo-server-local"
        self.command("git", "-C", local, "switch", "-c", "other")
        result = self.command("./dev", "server", "true", ok=False)
        self.assertIn("expected branch local", result.stderr)
        self.command("git", "-C", "nuo-server", "worktree", "remove", "../" + local)
        self.command("git", "init", "-b", "local", local)
        result = self.command("./dev", "server", "true", ok=False)
        self.assertIn("linked worktree", result.stderr)

    @unittest.skipUnless(shutil.which("bwrap"), "requires Bubblewrap")
    def test_read_only_sources_and_local_commit(self):
        for host in HOSTS:
            self.pair(host)
        self.command("./dev", "check")
        for host in HOSTS:
            result = self.command("./dev", "workspace", "touch", host + "/mistake", ok=False)
            self.assertFalse((self.root / host / "mistake").exists(), result.stderr)
            self.command("./dev", host[4:], "sh", "-ec",
                         "touch progress && git add progress && git commit -m progress")
            self.assertTrue((self.root / (host + "-local") / "progress").exists())

    def test_main_guard_and_deliberate_promotion(self):
        for host in HOSTS:
            hook = SCRIPTS.parents[1] / (host + "-local") / ".githooks/pre-commit"
            if not hook.exists():
                self.skipTest("requires sibling host checkouts")
            self.pair(host)
            shutil.copy2(hook, self.root / host / ".git/hooks/pre-commit")
            git = ["git", "-C", host]
            commit = ["commit", "--allow-empty", "-m", "test"]
            self.command("git", "-C", host + "-local", *commit)
            result = self.command(*git, *commit, ok=False)
            self.assertIn("local worktree", result.stderr)
            self.command(*git, "-c", "nuo.promote=true", *commit)
            self.command(*git, "worktree", "remove", "../" + host + "-local")
            self.command(*git, *commit)


if __name__ == "__main__":
    unittest.main()
