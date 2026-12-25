#!/usr/bin/env python3
"""Summarize OpenCode session metrics from the container's SQLite store.

Usage: summarize.py <opencode.db> <run.jsonl> <out.json>

Writes compact JSON used by eval-agents; tolerates missing DB/session (e.g. run failed).
"""
import json
import os
import sqlite3
import sys
from pathlib import Path


def load_top_session_id(jsonl_path):
    try:
        with open(jsonl_path, "r", encoding="utf-8", errors="replace") as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                try:
                    ev = json.loads(line)
                except Exception:
                    continue
                sid = ev.get("sessionID")
                if sid:
                    return sid
    except OSError:
        pass
    return None


def main():
    if len(sys.argv) != 4:
        raise SystemExit("usage: summarize.py <db> <run.jsonl> <out.json>")
    db_path, jsonl_path, out_path = sys.argv[1:4]
    metrics = {
        "session_count": 0,
        "root_sessions": 0,
        "child_sessions": 0,
        "top_session_id": None,
        "top_session": {},
        "total": {"input": 0, "output": 0, "reasoning": 0, "cache_read": 0, "cache_write": 0, "cost": 0.0},
        "top_parts": {"count": 0, "bytes": 0, "by_type": {}},
        "top_message_agents": {},
    }
    top_from_jsonl = load_top_session_id(jsonl_path)
    metrics["jsonl_session_id"] = top_from_jsonl

    if not os.path.exists(db_path):
        metrics["error"] = f"db not found: {db_path}"
        Path(out_path).write_text(json.dumps(metrics, ensure_ascii=False, indent=2))
        return

    con = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    con.row_factory = sqlite3.Row
    try:
        rows = con.execute(
            """select id, parent_id, agent, model, tokens_input, tokens_output,
                      tokens_reasoning, tokens_cache_read, tokens_cache_write, cost,
                      time_created, time_updated, idle_outcome
               from session_v2 order by time_created asc"""
        ).fetchall()
    except sqlite3.Error as exc:
        metrics["error"] = f"session query failed: {exc}"
        Path(out_path).write_text(json.dumps(metrics, ensure_ascii=False, indent=2))
        return

    ids = {r["id"] for r in rows}
    roots = [r for r in rows if not r["parent_id"] or r["parent_id"] not in ids]
    top = None
    if top_from_jsonl and top_from_jsonl in ids:
        top = next(r for r in rows if r["id"] == top_from_jsonl)
    elif roots:
        top = roots[-1]

    metrics["session_count"] = len(rows)
    metrics["root_sessions"] = len(roots)
    metrics["child_sessions"] = sum(1 for r in rows if r["parent_id"])

    def num(v):
        return int(v or 0)

    for r in rows:
        metrics["total"]["input"] += num(r["tokens_input"])
        metrics["total"]["output"] += num(r["tokens_output"])
        metrics["total"]["reasoning"] += num(r["tokens_reasoning"])
        metrics["total"]["cache_read"] += num(r["tokens_cache_read"])
        metrics["total"]["cache_write"] += num(r["tokens_cache_write"])
        metrics["total"]["cost"] += float(r["cost"] or 0)

    if top is not None:
        metrics["top_session_id"] = top["id"]
        metrics["top_session"] = {
            "id": top["id"],
            "agent": top["agent"],
            "model": top["model"],
            "input": num(top["tokens_input"]),
            "output": num(top["tokens_output"]),
            "reasoning": num(top["tokens_reasoning"]),
            "cache_read": num(top["tokens_cache_read"]),
            "cache_write": num(top["tokens_cache_write"]),
            "cost": float(top["cost"] or 0),
            "elapsed_ms": max(0, num(top["time_updated"]) - num(top["time_created"])),
            "idle_outcome": top["idle_outcome"],
        }
        try:
            parts = con.execute(
                "select type, data from session_part where session_id = ?", (top["id"],)
            ).fetchall()
            counts = {}
            sizes = {}
            total_bytes = 0
            for p in parts:
                t = p["type"] or "unknown"
                data = p["data"] or ""
                counts[t] = counts.get(t, 0) + 1
                sizes[t] = sizes.get(t, 0) + len(data)
                total_bytes += len(data)
            metrics["top_parts"] = {
                "count": len(parts),
                "bytes": total_bytes,
                "by_type": {k: {"count": counts[k], "bytes": sizes[k]} for k in sorted(counts)},
            }
        except sqlite3.Error as exc:
            metrics["top_parts"]["error"] = str(exc)
        try:
            msgs = con.execute(
                "select type, data from session_message where session_id = ?", (top["id"],)
            ).fetchall()
            agents = {}
            for m in msgs:
                try:
                    d = json.loads(m["data"] or "{}")
                except Exception:
                    continue
                a = d.get("agent")
                if a:
                    agents[a] = agents.get(a, 0) + 1
            metrics["top_message_agents"] = agents
        except sqlite3.Error as exc:
            metrics["top_message_agents_error"] = str(exc)

    Path(out_path).write_text(json.dumps(metrics, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
