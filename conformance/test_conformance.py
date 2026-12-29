"""Regression tests for the evidence gates. No build or live provider required."""
import copy
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from xml.etree import ElementTree as ET

from conformance.__main__ import main, requirements
from conformance.catalog import load, unique, validate
from conformance.report import assess, markdown, report
from conformance.runner import execute, lock_state, native_target, nextest, reconcile, workspace_path


class Catalog(unittest.TestCase):
    def test_disallow_ambiguous_input(self):
        with self.assertRaisesRegex(ValueError, "duplicate key"):
            json.loads('{"suite":1,"suite":2}', object_pairs_hook=unique)
        data = load()
        with self.assertRaisesRegex(ValueError, "expected fields"):
            validate({**data, "suites": {"contracts": None}})
        for section, key, field, invalid in [
            ("scenarios", "conversation", "requires", []),
            ("scenarios", "conversation", "requires", ["chat", "chat"]),
            ("scenarios", "review", "reference", ["cli-review"]),
            ("probes", "mount", "suite", "unknown"),
            ("probes", "mount", "binary", "../server"),
            ("probes", "mount", "test", "x) | all("),
            ("suites", "contracts", "workspace", "../../elsewhere"),
            ("suites", "server", "fixtures", ["../outside"]),
            ("suites", "installed", "clients", ["cli", "cli"]),
            ("suites", "installed", "clients", ["installed"]),
            ("suites", "installed", "clients", ["desktop"]),
            ("probes", "installed-cli-answer", "client", "server"),
            ("probes", "installed-draft", "client", "desktop"),
            ("capabilities", "chat", "runtime", ["unknown"]),
            ("capabilities", "chat", "contract", []),
            ("capabilities", "chat", "gap", "unresolved"),
            ("capabilities", "sandbox", "runtime", []),
        ]:
            with self.subTest(field=field, invalid=invalid), self.assertRaises(ValueError):
                bad = copy.deepcopy(data)
                bad[section][key][field] = invalid
                validate(bad)

    def test_disallow_duplicate_or_unused_checks(self):
        data = load()
        data["probes"]["dup"] = dict(data["probes"]["turn"])
        with self.assertRaisesRegex(ValueError, "same test"):
            validate(data)
        data["probes"]["dup"]["test"] = "unused"
        with self.assertRaisesRegex(ValueError, "unused probe"):
            validate(data)

    def test_client_test_cannot_also_count_as_an_installed_check(self):
        data = load()
        probe = data["probes"]["installed-cli-setup"]
        probe["test"] = data["probes"]["cli-review"]["test"]
        with self.assertRaisesRegex(ValueError, "same test"):
            validate(data)

    def test_binary_and_test_filters_are_exact_even_for_ignored_cases(self):
        command = nextest({"cli-review": load()["probes"]["cli-review"]}, "test.toml", "bins.json")
        self.assertIn("binary_id(=nuo-cli::bin/nuo)", command[-1])
        self.assertIn("test(=commands::action::conformance::workflow_review_compatibility)", command[-1])
        self.assertEqual(command[command.index("--run-ignored") + 1], "all")
        self.assertEqual(command[command.index("--retries") + 1], "0")


class Evidence(unittest.TestCase):
    def test_workspace_uses_local_hosts_without_redirecting_shared_libraries(self):
        with tempfile.TemporaryDirectory() as tmp:
            workspace = Path(tmp) / "workspace"
            workspace.mkdir()
            with patch("conformance.runner.ROOT", workspace / "nuo-lib"):
                for host in ("nuo-cli", "nuo-server", "nuo-desktop"):
                    (Path(tmp) / "main" / host).mkdir(parents=True)
                    self.assertEqual(workspace_path(host), workspace / host)
                    (workspace / host).mkdir()
                    self.assertEqual(workspace_path(host), workspace / host)
                    local = workspace / f"{host}-local"
                    local.mkdir()
                    self.assertEqual(workspace_path(host), local)
                (workspace / "nuo-agent-local").mkdir()
                self.assertEqual(workspace_path("nuo-agent"), workspace / "nuo-agent")

    def test_dependency_evidence_keeps_revisions_but_excludes_urls(self):
        sha = "a" * 40
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            self.assertIsNone(lock_state(path))
            (path / "Cargo.lock").write_text(
                '[[package]]\nname = "nuo-protocol"\nversion = "1.0.0"\n'
                '[[package]]\nname = "nuo-agent"\nversion = "1.0.0"\n'
                f'source = "git+https://private.invalid/fork#{sha}"\n', encoding="utf-8")
            state = lock_state(path)
        self.assertNotIn("private", json.dumps(state))
        self.assertEqual(state["packages"]["nuo-protocol"][0]["origin"], "path")
        self.assertEqual(state["packages"]["nuo-agent"][0]["origin"], sha)

    def parse(self, cases, exit_code=0, errors=0, status="run", setup=None):
        counts = {"tests": str(len(cases)),
                  "errors": str(sum(tag == "error" for _, tag in cases)),
                  "failures": str(sum(tag == "failure" for _, tag in cases)),
                  "skipped": str(sum(tag == "skipped" for _, tag in cases))}
        root = ET.Element("testsuites", counts)
        if setup:
            root.set("tests", str(len(cases) + 1))
            config = ET.SubElement(root, "testsuite", name="@setup-script:build",
                                   tests="1", errors="0", failures="0", skipped="0")
            ET.SubElement(config, "testcase", name="build", classname="@setup-script:build", status=setup)
        if errors:
            root.set("errors", str(errors))
        suite = ET.SubElement(root, "testsuite", name="provider", **counts)
        for name, child in cases:
            case = ET.SubElement(suite, "testcase", name=name, classname="provider", status=status)
            if child:
                ET.SubElement(case, child)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "run.xml"
            ET.ElementTree(root).write(path)
            probes = {"read": {"binary": "provider", "test": "read"}}
            return reconcile(probes, path, exit_code)["read"]

    def test_skips_retries_and_empty_runs_never_pass(self):
        self.assertEqual(self.parse([]), "missing")
        self.assertEqual(self.parse([("read", None)]), "passed")
        self.assertEqual(self.parse([("read", "skipped")]), "skipped")
        self.assertEqual(self.parse([("read", None)], status="notrun"), "skipped")
        for tag in ("error", "failure", "flakyFailure", "rerunError"):
            self.assertEqual(self.parse([("read", tag)]), "failed")

    def test_duplicate_unexpected_or_torn_results_are_rejected(self):
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.parse([("read", None)] * 2)
        with self.assertRaisesRegex(ValueError, "unexpected"):
            self.parse([("read_extra", None)])
        for code, errors in [(101, 0), (0, 1)]:
            with self.assertRaises(ValueError):
                self.parse([("read", None)], exit_code=code, errors=errors)

    def test_setup_can_block_but_cannot_replace_a_case(self):
        self.assertEqual(self.parse([], setup="run"), "missing")
        self.assertEqual(self.parse([("read", None)], setup="run"), "passed")
        with self.assertRaisesRegex(ValueError, "unsuccessful setup"):
            self.parse([("read", None)], setup="notrun")

    def test_native_runs_use_the_selected_checkout_and_target(self):
        with patch("conformance.runner.ROOT", Path("fork")):
            self.assertEqual(workspace_path("nuo-lib"), Path("fork"))
        platforms = {"host": {"platform": {"triple": "local"}}, "targets": []}
        metadata = {"rust-build-meta": {"platforms": platforms}}
        self.assertEqual(native_target(metadata), "local")
        platforms["targets"].append({"platform": {"triple": "other"}})
        with self.assertRaisesRegex(ValueError, "cross-target"):
            native_target(metadata)

    def test_bad_suite_does_not_prevent_independent_runs(self):
        with redirect_stderr(StringIO()), patch("conformance.runner.git_state", return_value={}), patch(
            "conformance.runner.run_suite", side_effect=[OSError("fixture missing"), {"cli-review": "passed"}]
        ):
            results, _ = execute(load(), ["desktop", "cli"])
        self.assertEqual(results["desktop-review"], "error")
        self.assertEqual(results["cli-review"], "passed")
        self.assertEqual(results["turn"], "not_run")


class InstalledClients(unittest.TestCase):
    def run_clients(self, adapter):
        with redirect_stderr(StringIO()), patch("conformance.runner.git_state", return_value={}), patch(
            "conformance.runner.run_suite", side_effect=adapter
        ):
            return execute(load(), ["installed"])

    def test_same_installation_independent_copies_and_no_saved_receipts(self):
        seen = []
        def adapter(spec, probes, directory):
            seen.append(directory)
            for key in ("setup", "answer", "view"):
                path = directory / (key + ".json")
                if spec["workspace"] == "nuo-server":
                    self.assertFalse(path.exists())
                    path.write_bytes(b'{"case": "fresh"}')
                else:
                    self.assertEqual(path.read_bytes(), b'{"case": "fresh"}')
                    path.unlink()
            return dict.fromkeys(probes, "passed")

        outcomes, workspaces = self.run_clients(adapter)
        self.assertEqual(set(workspaces), {"nuo-lib", "nuo-server", "nuo-cli", "nuo-desktop"})
        self.assertEqual(len(set(seen)), 3)
        self.assertFalse(any(path.exists() for path in seen))
        self.assertEqual(sum(value == "passed" for value in outcomes.values()), 7)
        self.assertEqual(outcomes["desktop-review"], "not_run")

    def test_broken_client_does_not_erase_host_or_peer_evidence(self):
        def adapter(spec, probes, directory):
            if spec["workspace"] == "nuo-server":
                for key in ("setup", "answer", "view"):
                    (directory / (key + ".json")).write_bytes(b'{"case": "fresh"}')
            elif spec["workspace"] == "nuo-cli":
                raise OSError("cannot start client")
            return dict.fromkeys(probes, "passed")

        outcomes, _ = self.run_clients(adapter)
        self.assertEqual(outcomes["installed-draft"], "passed")
        self.assertEqual(outcomes["installed-cli-answer"], "error")
        self.assertEqual(outcomes["installed-desktop-setup"], "passed")
        self.assertLess(assess(load(), outcomes)["review"]["level"], 3)

    def test_failed_or_incomplete_capture_never_starts_a_client(self):
        for payload, status in [(None, "failed"), (None, "passed"), (b'{}', "passed"),
                                (b'{"x":1,"x":2}', "passed"), (b'[]', "passed")]:
            def adapter(spec, probes, directory):
                self.assertEqual(spec["workspace"], "nuo-server")
                if payload is not None:
                    for key in ("setup", "answer", "view"):
                        (directory / (key + ".json")).write_bytes(payload)
                return dict.fromkeys(probes, status)

            with self.subTest(payload=payload, status=status):
                outcomes, _ = self.run_clients(adapter)
                self.assertNotEqual(outcomes["installed-draft"], "passed")
                self.assertNotEqual(outcomes["installed-cli-answer"], "passed")
                self.assertNotEqual(outcomes["installed-desktop-setup"], "passed")


class Levels(unittest.TestCase):
    plugin_scenarios = ("rag", "long-memory", "analysis", "coding", "mcp", "application-ui",
                        "multi-model", "media", "voice", "computer-use", "marketplace", "conversation",
                        "monitoring", "research", "collaboration", "workflow", "business", "autonomy",
                        "events", "local-search")
    nonpassing = ("missing", "skipped", "failed", "not_run", "error")

    def setUp(self):
        self.catalog = load()
        self.ok = dict.fromkeys(self.catalog["probes"], "passed")

    def test_higher_tiers_never_make_up_for_a_missing_prerequisite(self):
        self.assertEqual(assess(self.catalog, self.ok)["stock-audit"]["level"], 3)
        for key, level in [("stock-plugin", 2), ("revoke", 1), ("grant", 0)]:
            for value in self.nonpassing:
                with self.subTest(probe=key, status=value):
                    row = assess(self.catalog, {**self.ok, key: value})["stock-audit"]
                    self.assertEqual(row["level"], level)

    def test_success_does_not_imply_complete_coverage(self):
        rows = assess(self.catalog, self.ok)
        self.assertTrue(all(row["level"] == 3 for row in rows.values()))
        without_reference = copy.deepcopy(self.catalog)
        without_reference["scenarios"]["review"]["reference"] = []
        row = assess(without_reference, self.ok)["review"]
        self.assertEqual(row["level"], 2)
        self.assertEqual(row["evidence"]["reference"]["gaps"], ["reference"])
        incomplete = copy.deepcopy(self.catalog)
        incomplete["capabilities"]["sandbox"].update(contract=[], gap="missing isolation checks")
        missing = assess(incomplete, self.ok)["marketplace"]
        self.assertEqual(missing["state"], "gap")
        self.assertIn("sandbox", missing["evidence"]["contract"]["gaps"])
        self.assertLess(max(s["level"] for s in rows.values()), 4)
        data = report(self.catalog, self.ok, {}, self.catalog["suites"], {"stock-audit": 4})
        self.assertFalse(data["ok"])
        self.assertEqual(data["unmet_requirements"], ["stock-audit=L4"])

    def test_plugin_scenarios_require_every_contract_and_runtime_probe(self):
        for name in self.plugin_scenarios:
            self.assertEqual(assess(self.catalog, self.ok)[name]["level"], 3)
            for dependency in self.catalog["scenarios"][name]["requires"]:
                capability = self.catalog["capabilities"][dependency]
                for tier, level in (("contract", 0), ("runtime", 1)):
                    self.assertTrue(capability[tier])
                    for probe in capability[tier]:
                        for status in self.nonpassing:
                            with self.subTest(scenario=name, probe=probe, status=status):
                                row = assess(self.catalog, {**self.ok, probe: status})[name]
                                self.assertEqual(row["level"], level)
                                self.assertEqual(row["evidence"][tier]["unmet"], [probe])

    def test_l3_requires_the_scenarios_own_installed_plugin(self):
        for name in self.plugin_scenarios:
            self.assertIn(name, self.catalog["suites"]["server"]["fixtures"])
            probe = f"{name}-plugin"
            for status in self.nonpassing:
                with self.subTest(scenario=name, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})[name]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_shared_suites_prove_the_coding_contract_only(self):
        suites = ["contracts", "protocol"]
        data = report(self.catalog, self.ok, {}, suites, {"coding": 1})
        self.assertTrue(data["ok"])
        row = data["scenarios"]["coding"]
        self.assertEqual(row["level"], 1)
        self.assertIn(data["vectors"]["code_change"]["probe"], row["evidence"]["contract"]["required"])
        self.assertIn("edit-journal", row["evidence"]["runtime"]["unmet"])
        self.assertEqual(row["evidence"]["reference"]["unmet"], ["coding-plugin"])
        self.assertFalse(report(self.catalog, self.ok, {}, suites, {"coding": 2})["ok"])

    def test_server_suites_meet_plugin_gates_without_replacing_client_evidence(self):
        suites = ["contracts", "protocol", "agent", "server"]
        gates = {"rag": 1, "long-memory": 3, "analysis": 1, "coding": 3, "mcp": 3,
                 "application-ui": 1, "multi-model": 3, "media": 3, "workflow": 3,
                 "business": 3, "autonomy": 3, "events": 3, "local-search": 3}
        data = report(self.catalog, self.ok, {}, suites, gates)
        self.assertTrue(data["ok"])
        for name, level in gates.items():
            self.assertEqual(data["scenarios"][name]["level"], level)
            self.assertEqual(data["probes"][f"{name}-plugin"], "passed")

    def test_conversation_requires_every_installed_chat_check(self):
        for suites, level in [(["protocol"], 1), (["server"], 0), (["protocol", "server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"conversation": 3})
            self.assertEqual(data["scenarios"]["conversation"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for suffix in ("plugin", "history", "interrupt", "revoke", "attached"):
            probe = f"conversation-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["conversation"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_research_needs_both_suites_and_each_installed_source_check(self):
        for suites in (["protocol"], ["server"], ["protocol", "server"]):
            data = report(self.catalog, self.ok, {}, suites, {"research": 3})
            self.assertEqual(data["scenarios"]["research"]["level"], 3 if len(suites) == 2 else 0)
            self.assertEqual(data["ok"], len(suites) == 2)
        for probe in ("research-history", "research-archive"):
            self.assertIn(probe, self.catalog["capabilities"]["evidence"]["runtime"])
        for suffix in ("plugin", "receipts", "question", "stale", "conflict", "reject"):
            probe = f"research-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["research"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_collaboration_needs_live_admission_and_each_installed_role_check(self):
        for suites, level in [(["contracts", "server"], 1), (["agent", "server"], 0),
                              (["contracts", "agent"], 0), (["contracts", "agent", "server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"collaboration": 3})
            self.assertEqual(data["scenarios"]["collaboration"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for suffix in ("template", "dispatch", "cancel", "pin"):
            self.assertIn(f"collaboration-{suffix}", self.catalog["capabilities"]["delegation"]["runtime"])
        for suffix in ("plugin", "grant", "tool", "revoke", "replace"):
            probe = f"collaboration-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["collaboration"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_local_search_requires_reader_authorization_and_each_failure_case(self):
        for suites, level in [(["agent", "server"], 0), (["protocol", "server"], 1),
                              (["protocol", "agent"], 1), (["protocol", "agent", "server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"local-search": 3})
            self.assertEqual(data["scenarios"]["local-search"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for suffix in ("bilingual", "rank", "query", "plugin", "revoke", "interrupted",
                       "malformed", "failed", "timeout"):
            probe = f"local-search-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["local-search"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_recovery_routing_and_approval_boundaries_are_prerequisites(self):
        checks = [
            ("review", "approval-window", 0),
            ("multi-model", "route-reload", 1),
            *(("events", "events-" + key, 1) for key in ("resume", "deleted", "legacy", "identity")),
        ]
        for scenario, probe, floor in checks:
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})[scenario]
                    self.assertEqual(row["level"], floor)

    def test_events_requires_the_source_and_follower_decisions_and_delivery(self):
        for suites, level in [(["protocol"], 0), (["server"], 2), (["protocol", "server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"events": 3})
            self.assertEqual(data["scenarios"]["events"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for suffix in ("signal", "cursor", "queued", "settlement", "chain", "hint"):
            self.assertIn(f"events-{suffix}", self.catalog["capabilities"]["change"]["runtime"])
        for suffix in ("publication", "objective", "skip", "provenance", "receipts", "budget",
                       "plugin", "scope", "unrelated", "latest", "independent", "crash", "late",
                       "plain", "quiet"):
            probe = f"events-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["events"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_autonomy_requires_both_reviews_and_recovery_checks(self):
        for suites, level in [(["server"], 0), (["protocol"], 0), (["protocol", "server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"autonomy": 3})
            self.assertEqual(data["scenarios"]["autonomy"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for suffix in ("binding", "capacity", "validity"):
            self.assertIn(f"autonomy-{suffix}", self.catalog["capabilities"]["wait"]["runtime"])
        for suffix in ("steps", "stop", "decision", "status", "tasks", "plugin", "interrupted",
                       "decline", "race", "expiry", "revoked", "cost", "plan"):
            probe = f"autonomy-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["autonomy"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_business_requires_the_order_guest_and_separate_owner_adapter(self):
        suites = ["contracts", "protocol", "server"]
        for omitted in [None, *suites]:
            selected = [s for s in suites if s != omitted]
            data = report(self.catalog, self.ok, {}, selected, {"business": 3})
            self.assertEqual(data["scenarios"]["business"]["level"], 3 if omitted is None else 0)
            self.assertEqual(data["ok"], omitted is None)
        self.assertIn("business-preview", self.catalog["capabilities"]["effects"]["contract"])
        for suffix in ("form", "fields", "receipt", "plugin", "concurrent", "revoked", "revision",
                       "crash", "mismatch", "unknown", "decline", "retired", "snapshot"):
            probe = f"business-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["business"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_workflow_requires_both_executors_and_the_guest_decisions(self):
        for suites, level in [(["agent", "protocol", "server"], 0), (["contracts"], 1),
                              (["contracts", "server", "protocol"], 1),
                              (["contracts", "agent", "server"], 2),
                              (["contracts", "protocol", "agent", "server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"workflow": 3})
            self.assertEqual(data["scenarios"]["workflow"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for suffix in ("limits", "resolve", "abi"):
            self.assertIn(f"workflow-{suffix}", self.catalog["capabilities"]["workflow"]["runtime"])
        for suffix in ("receipt", "proposal", "decision", "plugin", "lookup", "tasks", "reviewer",
                       "withdraw", "commit", "revision", "schedule", "cost", "state"):
            probe = f"workflow-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["workflow"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_monitoring_requires_every_installed_patrol_check(self):
        for suites, level in [(["contracts", "protocol"], 0), (["server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"monitoring": 3})
            self.assertEqual(data["scenarios"]["monitoring"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        self.assertIn("monitoring-policy", self.catalog["capabilities"]["patrol"]["runtime"])
        for suffix in ("plugin", "recovery", "cancel", "revoke"):
            probe = f"monitoring-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["monitoring"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_marketplace_needs_actual_isolation_and_upgrade_evidence(self):
        for suites, level in [(["protocol"], 1), (["server"], 0), (["protocol", "server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"marketplace": 3})
            self.assertEqual(data["scenarios"]["marketplace"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for suffix in ("plugin", "revoke", "dependency", "downgrade"):
            probe = f"marketplace-{suffix}"
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["marketplace"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_computer_use_needs_both_runtime_peers_and_each_process_test(self):
        for suites, level in [(["protocol"], 1), (["server", "cli"], 0),
                              (["protocol", "server"], 1), (["protocol", "cli"], 1),
                              (["protocol", "server", "cli"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"computer-use": 3})
            self.assertEqual(data["scenarios"]["computer-use"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for suffix in ("plugin", "owner", "invalid", "takeover", "disconnect"):
            probe = f"computer-use-{suffix}"
            self.assertIn(probe, self.catalog["scenarios"]["computer-use"]["reference"])
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["computer-use"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_voice_needs_the_client_and_every_installed_provider_check(self):
        for suites, level in [(["protocol"], 1), (["server", "cli"], 0),
                              (["protocol", "server"], 1), (["protocol", "cli"], 1),
                              (["protocol", "server", "cli"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"voice": 3})
            self.assertEqual(data["scenarios"]["voice"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for probe in ("voice-plugin", "voice-owner", "voice-invalid", "voice-interrupt", "voice-reconnect"):
            self.assertIn(probe, self.catalog["scenarios"]["voice"]["reference"])
            for status in self.nonpassing:
                with self.subTest(probe=probe, status=status):
                    row = assess(self.catalog, {**self.ok, probe: status})["voice"]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_media_needs_both_suites_and_all_process_checks(self):
        for suites, level in [(["protocol"], 1), (["server"], 0), (["protocol", "server"], 3)]:
            data = report(self.catalog, self.ok, {}, suites, {"media": 3})
            self.assertEqual(data["scenarios"]["media"]["level"], level)
            self.assertEqual(data["ok"], level == 3)
        for probe in ("media-plugin", "media-cancel", "media-invalid"):
            with self.subTest(probe=probe):
                self.assertEqual(assess(self.catalog, {**self.ok, probe: "skipped"})["media"]["level"], 2)

    def test_multi_model_requires_agent_and_all_three_process_checks(self):
        data = report(self.catalog, self.ok, {}, ["server"], {"multi-model": 3})
        self.assertFalse(data["ok"])
        self.assertEqual(data["scenarios"]["multi-model"]["level"], 1)
        for probe in ("multi-model-plugin", "multi-model-fallback", "multi-model-live"):
            with self.subTest(probe=probe):
                missing = {**self.ok, probe: "skipped"}
                self.assertEqual(assess(self.catalog, missing)["multi-model"]["level"], 2)

    def test_forms_need_the_runtime_and_both_clients_in_one_run(self):
        base = ["contracts", "protocol"]
        for selected in ([], ["cli", "desktop"], ["cli", "server"], ["desktop", "server"]):
            data = report(self.catalog, self.ok, {}, base + selected, {"application-ui": 1})
            self.assertTrue(data["ok"])
            self.assertEqual(data["scenarios"]["application-ui"]["level"], 1)
        missing = {**self.ok, "application-ui-expiry": "skipped"}
        self.assertEqual(assess(self.catalog, missing)["application-ui"]["level"], 2)

    def test_unselected_suites_never_gain_evidence(self):
        outcomes = dict.fromkeys(self.ok, "not_run")
        for name, probe in self.catalog["probes"].items():
            if probe["suite"] == "cli":
                outcomes[name] = "passed"
        data = report(self.catalog, outcomes, {}, ["cli"], {})
        self.assertTrue(data["ok"])
        review = data["vectors"]["review_compatibility"]
        self.assertIn("legacy-no-execution", review["case_ids"])
        self.assertEqual(data["probes"][review["probe"]], "not_run")
        self.assertEqual(data["scenarios"]["review"]["state"], "partial")
        self.assertEqual(data["scenarios"]["conversation"]["state"], "not_run")
        self.assertIn("desktop-review", markdown(data))
        self.assertFalse(report(self.catalog, outcomes, {}, ["desktop"], {})["ok"])
        data = report(self.catalog, self.ok, {}, ["cli"], {"stock-audit": 3})
        self.assertFalse(data["ok"])
        self.assertEqual(data["scenarios"]["stock-audit"]["level"], 0)

    def test_both_clients_need_the_same_installed_workflow(self):
        gates = {"answer-review": "answer", "review": "setup", "declarative-view": "view"}
        base = ["contracts", "protocol", "cli", "desktop"]
        for scenario, operation in gates.items():
            for suites, level in [(base, 2), (base + ["installed"], 3),
                                  (["protocol", "contracts", "installed", "cli"], 1),
                                  (["protocol", "contracts", "installed", "desktop"], 1)]:
                row = report(self.catalog, self.ok, {}, suites, {scenario: 3})
                self.assertEqual(row["ok"], level == 3)
                self.assertEqual(row["scenarios"][scenario]["level"], level)
            for probe in ("installed-draft", f"installed-cli-{operation}", f"installed-desktop-{operation}"):
                for state in self.nonpassing:
                    row = assess(self.catalog, {**self.ok, probe: state})[scenario]
                    self.assertEqual(row["level"], 2)
                    self.assertEqual(row["evidence"]["reference"]["unmet"], [probe])

    def test_uniform_floor_includes_every_scenario_and_preserves_diagnostics(self):
        for missing in (None, "installed-cli-view"):
            outcomes = self.ok if not missing else {**self.ok, missing: "skipped"}
            with tempfile.TemporaryDirectory() as parent, redirect_stderr(StringIO()), redirect_stdout(StringIO()):
                path = Path(parent) / "report"
                with patch("sys.argv", ["conformance", "--all", "--require-all", "L3",
                                        "--output", str(path)]), patch(
                    "conformance.__main__.execute", return_value=(outcomes, {})
                ):
                    self.assertEqual(main(), int(bool(missing)))
                data = json.loads((path / "report.json").read_text(encoding="utf-8"))
                self.assertEqual(data["required"], dict.fromkeys(self.catalog["scenarios"], 3))
                self.assertEqual(data["unmet_requirements"], ["declarative-view=L3"] if missing else [])

    def test_wait_and_effect_evidence_is_not_interchangeable(self):
        for key, scenario, level in [
            ("draft-expiry", "human-review", 2),
            ("draft-revocation", "human-review", 2),
            ("wait-race", "autonomy", 1),
            ("wait-review", "answer-review", 0),
            ("desktop-stale", "answer-review", 1),
            ("setup-write", "business", 1),
            ("effect-remote", "business", 1),
            ("effect-approval", "business", 0),
        ]:
            rows = assess(self.catalog, {**self.ok, key: "missing"})
            self.assertEqual(rows[scenario]["level"], level, key)
            self.assertEqual(rows["stock-audit"]["level"], 3)

    def test_invalid_gate_is_an_error(self):
        for spec in [["unknown=L2"], ["conversation=L5"], ["review=2"], ["review=L2"] * 2]:
            with self.assertRaises(ValueError):
                requirements(spec, self.catalog)

    def test_unmet_gate_writes_diagnostics_and_fails(self):
        with tempfile.TemporaryDirectory() as parent, redirect_stderr(StringIO()), redirect_stdout(StringIO()):
            path = Path(parent) / "report"
            with patch("sys.argv", ["conformance", "--all", "--require", "marketplace=L3",
                                    "--output", str(path)]), patch(
                "conformance.__main__.execute", return_value=({**self.ok, "marketplace-plugin": "missing"}, {})
            ):
                self.assertEqual(main(), 1)
                data = json.loads((path / "report.json").read_text(encoding="utf-8"))
                self.assertEqual(data["unmet_requirements"], ["marketplace=L3"])
                self.assertTrue((path / "report.md").is_file())
                with self.assertRaises(FileExistsError):
                    main()
