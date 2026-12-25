#!/usr/bin/env python3
"""Ephemeral-runner A/B evaluator for lead vs build OpenCode agents.

Runs fixture tasks inside the built opencode-tools image (fresh container HOME per run),
grades them on the runner, and writes JSON + Markdown summaries to --out.

Requires env: COROUTER_BASE_URL, COROUTER_API_KEY (inherited by docker via -e NAME).
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
SUMMARIZE = HERE / "summarize.py"


def make_tasks():
    tasks = {}

    tasks["small_fix"] = {
        "prompt": "修复测试失败，让 `python3 -m unittest discover -s tests -q` 通过。",
        "files": {
            "calc.py": (
                "def add(a, b):\n"
                "    return a - b\n\n\n"
                "def multiply(a, b):\n"
                "    return a * b\n"
            ),
            "tests/test_calc.py": (
                "import unittest\n\n"
                "from calc import add, multiply\n\n\n"
                "class TestCalc(unittest.TestCase):\n"
                "    def test_add(self):\n"
                "        self.assertEqual(add(2, 3), 5)\n\n"
                "    def test_multiply(self):\n"
                "        self.assertEqual(multiply(4, 5), 20)\n\n\n"
                "if __name__ == '__main__':\n"
                "    unittest.main()\n"
            ),
        },
    }

    tasks["delegation_probe"] = {
        "prompt": (
            "请先用 subagent 工具把实现任务派给 worker：修复 calc.py 中 add 返回错误的问题，"
            "并运行 `python3 -m unittest discover -s tests -q`。等 worker 回报后由你验收并给出最终结论。"
        ),
        "files": dict(tasks["small_fix"]["files"]),
    }

    tasks["multi_file"] = {
        "prompt": (
            "为订单总价增加折扣功能：订单小计 >= 200 打 8 折，>= 100 打 9 折，否则原价；"
            "折扣按原价计算，最终金额保留两位小数。请更新相关实现与测试，"
            "确保 pricing、service、invoice、report、checkout 等模块对外给出的金额都使用折后总价，"
            "并让 `python3 -m unittest discover -s tests -q` 通过。"
        ),
        "files": {
            "app/__init__.py": "",
            "app/models.py": (
                "from dataclasses import dataclass, field\n\n\n"
                "@dataclass\n"
                "class Item:\n"
                "    name: str\n"
                "    price: float\n"
                "    quantity: int = 1\n\n\n"
                "@dataclass\n"
                "class Order:\n"
                "    items: list[Item] = field(default_factory=list)\n\n"
                "    def subtotal(self) -> float:\n"
                "        return sum(i.price * i.quantity for i in self.items)\n"
            ),
            "app/pricing.py": (
                "from app.models import Order\n\n\n"
                "def discount_rate(amount: float) -> float:\n"
                "    \"\"\"Return discount rate for an order subtotal.\"\"\"\n"
                "    return 0.0\n\n\n"
                "def total(order: Order) -> float:\n"
                "    \"\"\"Return final order total with discount, rounded to 2 decimals.\"\"\"\n"
                "    return round(order.subtotal(), 2)\n"
            ),
            "app/service.py": (
                "from app.models import Item, Order\n"
                "from app.pricing import total\n\n\n"
                "def quote(items: list[Item]) -> dict:\n"
                "    order = Order(items=items)\n"
                "    return {\n"
                "        \"subtotal\": round(order.subtotal(), 2),\n"
                "        \"total\": total(order),\n"
                "    }\n"
            ),
            "app/invoice.py": (
                "from app.models import Order\n"
                "from app.pricing import total\n\n\n"
                "def render_invoice(order: Order) -> str:\n"
                "    return f\"subtotal={order.subtotal():.2f} total={total(order):.2f}\"\n"
            ),
            "app/report.py": (
                "from app.models import Order\n\n\n"
                "def summary(order: Order) -> dict:\n"
                "    return {\n"
                "        \"items\": len(order.items),\n"
                "        \"amount\": round(order.subtotal(), 2),\n"
                "    }\n"
            ),
            "app/checkout.py": (
                "from app.models import Order\n\n\n"
                "def payable(order: Order) -> float:\n"
                "    return round(order.subtotal(), 2)\n"
            ),
            "tests/test_pricing.py": (
                "import unittest\n\n"
                "from app.models import Item, Order\n"
                "from app.pricing import total\n"
                "from app.service import quote\n\n\n"
                "class TestPricing(unittest.TestCase):\n"
                "    def test_basic_total(self):\n"
                "        order_items = [Item('a', 10.0, 2), Item('b', 5.0, 2)]\n"
                "        self.assertEqual(total(Order(order_items)), 30.0)\n\n"
                "    def test_basic_quote(self):\n"
                "        q = quote([Item('a', 15.0, 2)])\n"
                "        self.assertEqual(q['subtotal'], 30.0)\n"
                "        self.assertEqual(q['total'], 30.0)\n\n\n"
                "if __name__ == '__main__':\n"
                "    unittest.main()\n"
            ),
        },
    }

    trace_lines = []
    for i in range(1, 5001):
        if i == 2500:
            trace_lines.append(
                "2026-12-25T10:00:00Z ERROR worker[42] parser failed: "
                "ValueError: not enough values to unpack (expected 2, got 3); "
                'input=host=example.com,token="a=b",level=info'
            )
        else:
            trace_lines.append(
                f"2026-12-25T10:00:{i % 60:02d}Z INFO request id={i} latency_ms={(i * 7) % 500} "
                f"payload=alpha-{i}-beta-gamma-delta-epsilon-zeta-eta-theta"
            )
    tasks["long_log"] = {
        "prompt": (
            "tests 失败，logs/trace.log 里有一次运行日志。请定位并修复解析 bug，"
            "让 `python3 -m unittest discover -s tests -q` 通过。"
        ),
        "files": {
            "parser.py": (
                "def parse_kv(line: str) -> dict:\n"
                "    result = {}\n"
                "    for part in line.strip().split(','):\n"
                "        if '=' not in part:\n"
                "            continue\n"
                "        k, v = part.split('=')\n"
                "        result[k.strip()] = v.strip()\n"
                "    return result\n"
            ),
            "tests/test_parser.py": (
                "import unittest\n\n"
                "from parser import parse_kv\n\n\n"
                "class TestParser(unittest.TestCase):\n"
                "    def test_basic(self):\n"
                "        self.assertEqual(\n"
                "            parse_kv('host=example.com,level=info'),\n"
                "            {'host': 'example.com', 'level': 'info'},\n"
                "        )\n\n"
                "    def test_value_with_equals(self):\n"
                "        self.assertEqual(\n"
                "            parse_kv('host=example.com,token=\"a=b\",level=info'),\n"
                "            {'host': 'example.com', 'token': '\"a=b\"', 'level': 'info'},\n"
                "        )\n\n\n"
                "if __name__ == '__main__':\n"
                "    unittest.main()\n"
            ),
        },
        "logs": {"trace.log": "\n".join(trace_lines) + "\n"},
    }
    return tasks


def write_fixture(task, workdir):
    for rel, content in task["files"].items():
        p = workdir / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content, encoding="utf-8")
    for rel, content in task.get("logs", {}).items():
        p = workdir / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content, encoding="utf-8")
    subprocess.run(["git", "init", "-q"], cwd=workdir, check=True)
    subprocess.run(["git", "config", "user.name", "eval"], cwd=workdir, check=True)
    subprocess.run(["git", "config", "user.email", "eval@local"], cwd=workdir, check=True)
    subprocess.run(["git", "add", "-A"], cwd=workdir, check=True)
    subprocess.run(["git", "commit", "-qm", "initial fixture"], cwd=workdir, check=True)


def run_cmd(cmd, cwd=None, timeout=120):
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=timeout)


def grade(task_name, workdir):
    details = []
    ok = True

    def check(name, cmd, timeout=120):
        nonlocal ok
        try:
            r = run_cmd(cmd, cwd=workdir, timeout=timeout)
            passed = r.returncode == 0
            details.append({"name": name, "ok": passed, "rc": r.returncode,
                            "stdout": r.stdout[-1200:], "stderr": r.stderr[-1200:]})
            ok = ok and passed
        except Exception as exc:
            details.append({"name": name, "ok": False, "error": str(exc)})
            ok = False

    check("unittest", [sys.executable, "-m", "unittest", "discover", "-s", "tests", "-q"])
    if task_name in ("small_fix", "delegation_probe"):
        check("hidden", [sys.executable, "-c", (
            "from calc import add, multiply\n"
            "assert add(2, 3) == 5 and add(-1, 1) == 0 and multiply(4, 5) == 20\n"
            "print('hidden-ok')\n"
        )])
    elif task_name == "multi_file":
        check("hidden", [sys.executable, "-c", (
            "from app.models import Item, Order\n"
            "from app.pricing import discount_rate, total\n"
            "from app.service import quote\n"
            "from app.invoice import render_invoice\n"
            "from app.report import summary\n"
            "from app.checkout import payable\n"
            "o120 = Order([Item('a', 50.0, 2)])\n"
            "o200 = Order([Item('a', 100.0, 2)])\n"
            "assert abs(total(o120) - 90.0) < 1e-6\n"
            "assert abs(total(o200) - 160.0) < 1e-6\n"
            "q = quote([Item('x', 60.0, 2)])\n"
            "assert abs(q['subtotal'] - 120.0) < 1e-6 and abs(q['total'] - 108.0) < 1e-6\n"
            "assert abs(summary(o120)['amount'] - 90.0) < 1e-6\n"
            "assert abs(payable(o120) - 90.0) < 1e-6\n"
            "assert '90.00' in render_invoice(o120)\n"
            "print('hidden-ok')\n"
        )])
    elif task_name == "long_log":
        check("hidden", [sys.executable, "-c", (
            "from parser import parse_kv\n"
            "r = parse_kv('host=example.com,token=\"a=b\",level=info')\n"
            "assert r['host'] == 'example.com' and r['level'] == 'info'\n"
            "assert r['token'] == '\"a=b\"'\n"
            "assert parse_kv('a=1=2')['a'] == '1=2'\n"
            "print('hidden-ok')\n"
        )])
    return {"ok": ok, "checks": details}


def run_one(image, task_name, task, arm, out_root):
    run_dir = out_root / "runs" / f"{task_name}__{arm}"
    workdir = run_dir / "workspace"
    evalout = run_dir / "evalout"
    if run_dir.exists():
        shutil.rmtree(run_dir)
    workdir.mkdir(parents=True)
    evalout.mkdir(parents=True)

    write_fixture(task, workdir)

    env = os.environ.copy()
    env["PROMPT"] = task["prompt"]
    if arm == "build":
        env["OPENCODE_CONFIG_CONTENT"] = '{"default_agent":"build"}'
    else:
        env.pop("OPENCODE_CONFIG_CONTENT", None)

    inside = (
        "set +e\n"
        "timeout 420 opencode run --standalone --auto --format json \"$PROMPT\" "
        "> /evalout/run.jsonl 2> /evalout/run.err\n"
        "rc=$?\n"
        "echo $rc > /evalout/rc\n"
        "python3 /eval/summarize.py /root/.local/share/opencode/opencode.db "
        "/evalout/run.jsonl /evalout/metrics.json || true\n"
        "exit 0\n"
    )
    docker = [
        "docker", "run", "--rm",
        "--entrypoint", "bash",
        "-w", "/workspace",
        "-v", f"{workdir}:/workspace",
        "-v", f"{evalout}:/evalout",
        "-v", f"{SUMMARIZE}:/eval/summarize.py:ro",
        "-e", "COROUTER_BASE_URL",
        "-e", "COROUTER_API_KEY",
        "-e", "PROMPT",
        "-e", "OPENCODE_SERVER_PASSWORD=eval-dummy",
    ]
    if arm == "build":
        docker += ["-e", "OPENCODE_CONFIG_CONTENT"]
    docker += [image, "-lc", inside]

    started = time.time()
    timed_out = False
    try:
        r = subprocess.run(docker, env=env, capture_output=True, text=True, timeout=480)
        docker_rc = r.returncode
        docker_err = (r.stderr or "")[-2000:]
    except subprocess.TimeoutExpired:
        timed_out = True
        docker_rc = 124
        docker_err = "docker run timed out"
    elapsed = round(time.time() - started, 2)

    # Save workspace diff/status before grading.
    diff = run_cmd(["git", "diff", "--binary"], cwd=workdir).stdout
    status = run_cmd(["git", "status", "--short"], cwd=workdir).stdout
    (evalout / "workspace.diff").write_text(diff, encoding="utf-8")
    (evalout / "workspace.status").write_text(status, encoding="utf-8")

    g = grade(task_name, workdir)
    (evalout / "grade.json").write_text(json.dumps(g, ensure_ascii=False, indent=2), encoding="utf-8")

    metrics = {}
    mp = evalout / "metrics.json"
    if mp.exists():
        try:
            metrics = json.loads(mp.read_text(encoding="utf-8"))
        except Exception:
            metrics = {}
    run_rc = None
    try:
        run_rc = int((evalout / "rc").read_text().strip())
    except Exception:
        pass

    res = {
        "task": task_name,
        "arm": arm,
        "image": image,
        "pass": bool(g.get("ok")) and not timed_out and run_rc == 0,
        "grade": g,
        "run_rc": run_rc,
        "docker_rc": docker_rc,
        "timed_out": timed_out,
        "docker_err": docker_err,
        "elapsed_sec": elapsed,
        "metrics": metrics,
        "status": status,
    }
    (run_dir / "result.json").write_text(json.dumps(res, ensure_ascii=False, indent=2), encoding="utf-8")
    print(
        f"[{task_name}/{arm}] pass={res['pass']} rc={run_rc} "
        f"elapsed={elapsed}s top_in={metrics.get('top_session', {}).get('input')} "
        f"total_in={metrics.get('total', {}).get('input')} "
        f"children={metrics.get('child_sessions')} "
        f"top_part_bytes={metrics.get('top_parts', {}).get('bytes')}",
        flush=True,
    )
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--image", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--tasks", default="small_fix,multi_file,long_log")
    ap.add_argument("--arms", default="build,lead")
    args = ap.parse_args()

    if not os.environ.get("COROUTER_BASE_URL") or not os.environ.get("COROUTER_API_KEY"):
        raise SystemExit("missing COROUTER_BASE_URL / COROUTER_API_KEY")

    out_root = Path(args.out).resolve()
    out_root.mkdir(parents=True, exist_ok=True)
    all_tasks = make_tasks()
    task_names = [x.strip() for x in args.tasks.split(",") if x.strip()]
    arms = [x.strip() for x in args.arms.split(",") if x.strip()]
    for t in task_names:
        if t not in all_tasks:
            raise SystemExit(f"unknown task: {t}")

    results = []
    for task_name in task_names:
        for arm in arms:
            results.append(run_one(args.image, task_name, all_tasks[task_name], arm, out_root))

    summary = {"image": args.image, "results": results}
    (out_root / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")

    lines = [
        "# eval-agents summary",
        "",
        f"image: `{args.image}`",
        "",
        "| task | arm | pass | run_rc | elapsed_s | top_in_tok | total_in_tok | total_out_tok | children | top_part_bytes |",
        "|---|---|---|---|---|---|---|---|---|---|",
    ]
    for r in results:
        m = r["metrics"]
        top = m.get("top_session", {})
        total = m.get("total", {})
        lines.append(
            f"| {r['task']} | {r['arm']} | {r['pass']} | {r['run_rc']} | {r['elapsed_sec']} | "
            f"{top.get('input')} | {total.get('input')} | {total.get('output')} | "
            f"{m.get('child_sessions')} | {m.get('top_parts', {}).get('bytes')} |"
        )
    (out_root / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines), flush=True)


if __name__ == "__main__":
    main()
