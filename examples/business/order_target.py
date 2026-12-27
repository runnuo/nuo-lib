"""Local order system for the approval demo. One JSON request per process."""
from contextlib import closing
import json
import os
from pathlib import Path
import re
import sqlite3
import stat
import sys
from uuid import UUID


def unique_object(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("duplicate field")
    return fields


def request():
    line = sys.stdin.buffer.readline(4097)
    if len(line) > 4096:
        raise ValueError("oversize request")
    data = json.loads(line.decode("utf-8"), object_pairs_hook=unique_object)
    if not isinstance(data, dict) or not isinstance(data.get("id"), str):
        raise ValueError("missing operation ID")
    key = UUID(data["id"])
    if not key.int or str(key) != data["id"]:
        raise ValueError("invalid operation ID")
    if data.get("op") == "lookup" and data.keys() == {"op", "id"}:
        return data["id"], None
    if data.get("op") != "submit" or data.keys() != {"op", "id", "order"}:
        raise ValueError("invalid operation")
    order = data["order"]
    if (not isinstance(order, dict) or order.keys() != {"reference", "sku", "units"}
            or not isinstance(order["reference"], str)
            or not re.fullmatch(r"PO-[0-9]{6}", order["reference"])
            or order["sku"] not in ("A1", "B2")
            or type(order["units"]) is not int or not 1 <= order["units"] <= 100):
        raise ValueError("invalid order")
    return data["id"], order


def receipt(db, key):
    row = db.execute("SELECT state, reference, sku, units FROM orders WHERE id = ?", (key,)).fetchone()
    if row is None:
        return {"state": "unknown"}
    state, reference, sku, units = row
    return {"state": state, "id": key, "order": {"reference": reference, "sku": sku, "units": units}}


def check_database(path):
    # The host supplies a canonical private parent. Reject a redirected leaf
    # even when the link target does not exist yet.
    try:
        mode = path.lstat().st_mode
    except FileNotFoundError:
        return False
    if not stat.S_ISREG(mode):
        raise ValueError("expected a regular order database")
    return True


def lookup(path, key):
    if not check_database(path):
        return {"state": "unknown"}
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        return receipt(db, key)


def submit(path, key, order, decline):
    # The UUID identifies one decision. The reference also protects against
    # a second approval for the same purchase under a different UUID.
    check_database(path)
    with closing(sqlite3.connect(path)) as db, db:
        db.execute("BEGIN IMMEDIATE")
        db.execute("""CREATE TABLE IF NOT EXISTS orders (
            id TEXT PRIMARY KEY NOT NULL,
            reference TEXT NOT NULL,
            sku TEXT NOT NULL,
            units INTEGER NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('applied', 'not_applied'))
        )""")
        db.execute("""CREATE UNIQUE INDEX IF NOT EXISTS applied_reference
                      ON orders(reference) WHERE state = 'applied'""")
        previous = receipt(db, key)
        if previous["state"] != "unknown":
            if previous["order"] != order:
                raise ValueError("operation ID already bound to a different order")
            return previous
        state = "not_applied" if decline else "applied"
        db.execute("INSERT INTO orders(id, reference, sku, units, state) VALUES (?, ?, ?, ?, ?)",
                   (key, order["reference"], order["sku"], order["units"], state))
        return receipt(db, key)


def main():
    if len(sys.argv) != 2 or not (path := Path(sys.argv[1])).is_absolute():
        raise ValueError("expected an absolute database path")
    fault = os.environ.get("NUO_ORDER_DEMO_FAULT", "")
    if fault not in ("", "lost-ack", "hold-ack", "decline", "bad-receipt"):
        raise ValueError("order target unavailable")
    key, order = request()
    if order is None:
        result = lookup(path, key)
    else:
        result = submit(path, key, order, fault == "decline")
        # The transaction is durable and the database closed before simulating
        # a lost reply. The parent keeps stdin open until it exits or is killed.
        if fault == "hold-ack":
            with path.with_name("accepted").open("x", encoding="ascii") as marker:
                marker.write(key)
            sys.stdin.buffer.read()
            return 1
        if fault in ("lost-ack", "decline"):
            return 1
        if fault == "bad-receipt":
            result["order"]["units"] = 1 if order["units"] == 100 else order["units"] + 1
    print(json.dumps(result, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, RecursionError, sqlite3.Error):
        sys.exit("order target unavailable or request rejected")
