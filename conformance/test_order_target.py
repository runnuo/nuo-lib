"""Exercise the demo order system through its one-request process boundary."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest
from uuid import uuid4


TARGET = Path(__file__).resolve().parents[1] / "examples/business/order_target.py"
ORDER = {"reference": "PO-000017", "sku": "A1", "units": 3}


class OrderTarget(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name).resolve() / "order #17.sqlite"
        self.cmd = [sys.executable, "-I", str(TARGET), str(self.path)]
        self.key = str(uuid4())
        self.submit = {"op": "submit", "id": self.key, "order": ORDER}
        self.lookup = {"op": "lookup", "id": self.key}
        self.applied = {"state": "applied", "id": self.key, "order": ORDER}

    def call(self, data, fault=""):
        line = data if isinstance(data, str) else json.dumps(data)
        return subprocess.run(self.cmd, input=line + "\n", capture_output=True, text=True,
                              env={**os.environ, "NUO_ORDER_DEMO_FAULT": fault}, timeout=10)

    def response(self, data, fault=""):
        proc = self.call(data, fault)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        return json.loads(proc.stdout)

    def denied(self, data, fault=""):
        proc = self.call(data, fault)
        self.assertNotEqual(proc.returncode, 0)
        self.assertEqual(proc.stdout, "")

    def test_lookup_never_initializes_or_updates_the_database(self):
        self.assertEqual(self.response(self.lookup), {"state": "unknown"})
        self.assertFalse(self.path.exists())
        self.denied(self.submit, "offline")
        self.assertFalse(self.path.exists())
        self.denied(self.submit, "lost-ack")
        before = self.path.read_bytes(), self.path.stat().st_mtime_ns
        self.denied(self.lookup, "offline")
        self.assertEqual(self.response(self.lookup), self.applied)
        self.assertEqual(self.response({**self.lookup, "id": str(uuid4())}), {"state": "unknown"})
        self.assertEqual((self.path.read_bytes(), self.path.stat().st_mtime_ns), before)

    def test_rejects_nonregular_or_redirected_order_database(self):
        self.path.mkdir()
        self.denied(self.lookup)
        self.denied(self.submit)
        self.path.rmdir()
        self.assertEqual(self.response(self.submit), self.applied)
        other = self.path.with_name("other.sqlite")
        self.path.rename(other)
        before = other.read_bytes()
        try:
            self.path.symlink_to(other)
        except OSError as error:
            if sys.platform == "win32" and error.winerror == 1314:
                self.skipTest("Windows symlink privilege unavailable")
            raise
        with self.subTest(target="existing"):
            self.denied(self.lookup)
            self.denied({**self.submit, "id": str(uuid4()),
                         "order": {**ORDER, "reference": "PO-000018"}})
            self.assertEqual(other.read_bytes(), before)
        other.unlink()
        with self.subTest(target="dangling"):
            self.denied(self.lookup)
            self.denied(self.submit)
            self.assertFalse(other.exists())

    def test_key_replay_and_business_reference_conflicts(self):
        self.assertEqual(self.response(self.submit), self.applied)
        self.assertEqual(self.response(self.submit), self.applied)
        for change in ({"sku": "B2"}, {"units": 4}, {"reference": "PO-000018"}):
            self.denied({**self.submit, "order": {**ORDER, **change}})
        self.denied({**self.submit, "id": str(uuid4())})
        self.assertEqual(self.response(self.lookup), self.applied)

    def test_concurrent_approvals_for_one_reference_have_one_winner(self):
        keys = [self.key, str(uuid4())]
        with ThreadPoolExecutor(max_workers=2) as pool:
            replies = list(pool.map(self.call, [{**self.submit, "id": key} for key in keys]))
        winners = [key for key, proc in zip(keys, replies) if proc.returncode == 0]
        self.assertEqual(len(winners), 1)
        with closing(sqlite3.connect(self.path.as_uri() + "?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("SELECT id, state FROM orders").fetchall(),
                             [(winners[0], "applied")])

    def test_rejection_is_final_for_this_key_but_allows_a_new_approval(self):
        self.denied(self.submit, "decline")
        rejected = {**self.applied, "state": "not_applied"}
        self.assertEqual(self.response(self.lookup), rejected)
        self.assertEqual(self.response(self.submit), rejected)
        new_key = str(uuid4())
        self.assertEqual(self.response({**self.submit, "id": new_key}), {**self.applied, "id": new_key})
        self.assertEqual(self.response(self.lookup), rejected)

    def test_incorrect_receipt_does_not_change_the_actual_order(self):
        bad = self.response(self.submit, "bad-receipt")
        self.assertEqual(bad["id"], self.key)
        self.assertNotEqual(bad["order"]["units"], ORDER["units"])
        self.assertEqual(self.response(self.lookup), self.applied)

    def test_held_acknowledgement_exposes_a_durable_order_before_eof(self):
        marker = self.path.with_name("accepted")
        with subprocess.Popen(self.cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env={**os.environ, "NUO_ORDER_DEMO_FAULT": "hold-ack"}) as child:
            try:
                child.stdin.write(json.dumps(self.submit).encode() + b"\n")
                child.stdin.flush()
                deadline = time.monotonic() + 5
                while not marker.exists() or marker.read_text(encoding="ascii") != self.key:
                    self.assertIsNone(child.poll())
                    self.assertLess(time.monotonic(), deadline)
                    time.sleep(0.01)
                self.assertEqual(self.response(self.lookup), self.applied)
                self.assertIsNone(child.poll())
                child.stdin.close()
                self.assertNotEqual(child.wait(timeout=5), 0)
                self.assertEqual(child.stdout.read(), b"")
            finally:
                if child.poll() is None:
                    child.kill()

    def test_invalid_envelopes_and_drafts_never_reach_storage(self):
        for invalid in ({"units": True}, {"units": 3.0}, {"units": 0}, {"units": 101},
                        {"sku": "A2"}, {"reference": "PO-00001X"}, {"extra": "unexpected"}):
            with self.subTest(invalid=invalid):
                self.denied({**self.submit, "order": {**ORDER, **invalid}})
        self.denied({**self.submit, "id": "00000000-0000-0000-0000-000000000000"})
        self.denied({**self.submit, "id": self.key.replace("-", "")})
        self.denied({**self.lookup, "order": ORDER})
        self.denied(json.dumps(self.submit).replace('"units": 3', '"units": 8, "units": 3'))
        self.assertFalse(self.path.exists())
