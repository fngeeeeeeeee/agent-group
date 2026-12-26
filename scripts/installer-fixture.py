"""Offline CLI doubles and read-only checks for the installed Windows app."""
import json
import os
from pathlib import Path
import sqlite3
import sys
import time

root = Path(os.environ["AG_TEST_DIR"])
data = Path(os.environ["APPDATA"]) / "agent-group"
work = root / "工作 目录"
tools = root / "测试 工具"
scenario = os.environ["AG_TEST_SCENARIO"]
crash = scenario == "crash"
parallel = scenario in ("parallel", "crash")
workers = ["Right"] + (["Left"] if parallel else []) + (["Third"] if crash else [])
goal = "AG-recovery-014"


def seed():
    work.mkdir()
    tools.mkdir()
    (work / "keep.txt").write_text("original", encoding="utf8")
    members = []
    for name in ["Leader", *workers]:
        cli = {"Leader": "codex", "Right": "dsh"}.get(name, name.lower())
        path = tools / (cli + ".cmd")
        path.write_text(f'@echo off\n"%AG_PYTHON%" -I "%AG_FIXTURE%" {name} %*\n', encoding="ascii")
        members.append(dict(instance_id=name, name=name, is_leader=name == "Leader",
                            cli="codex" if name == "Leader" else "dsh",
                            duty="role-" + name, cli_path=str(path)))
    if scenario != "clean":
        data.mkdir()
        group = dict(id="smoke", name="升级保留", workspace=str(work), members=members)
        (data / "config.json").write_text(json.dumps(dict(groups=[group], active_group_id="smoke")))


def cli(name, args):
    if args == ["--version"]:
        print("fixture 1.0.0")
        (root / f"{name}.version").touch()
        return
    if name == "Leader" and args == ["login", "status"]:
        (root / "codex.ok").touch()
        print("Not logged in", file=sys.stderr)
        sys.exit(1)
    if name != "Leader" and args[:3] == ["--profile", "headless", "--patch"] and len(args) == 4:
        assert "agent-group-account-status" in Path(args[3]).read_text(encoding="utf8")
        print((root / "state.txt").read_text().strip())
        (root / "status.ok").touch()
        return
    if "--json" not in args or args[-1] != "-" or scenario == "clean":
        (root / "unexpected").touch()
        sys.exit(3)
    prompt = sys.stdin.buffer.read().decode("utf8")
    with (root / name).open("a") as calls:
        calls.write("run\n")
    count = len((root / name).read_text().splitlines())
    if name == "Leader":
        if count == 1:
            assert goal in prompt
            plan = [dict(member=m, task="work-" + m) for m in workers]
            text = "@并行\n" + json.dumps(plan) if parallel else "@Right do work"
        else:
            assert count == 2
            assert all(m.lower() + "-result" in prompt for m in workers)
            text = "@done AG-summary-ok"
        print(json.dumps(dict(type="item.completed", item=dict(type="agent_message", text=text))))
        return
    if parallel and count == 1:
        # Require all workers to start before any returns.
        for _ in range(150):
            if all((root / m).exists() for m in workers):
                break
            time.sleep(.1)
        else:
            (root / "unexpected").touch()
            sys.exit(4)
    if name == "Right" and count == 1:
        if crash:
            (root / "in-flight").touch()
            time.sleep(90)
            (root / "unexpected").touch()
        print("fixture-worker-failure", file=sys.stderr)
        sys.exit(7)
    text = name.lower() + "-result"
    print(json.dumps(dict(type="final", text=text if parallel else "@Leader " + text)))


def wait_for_checkpoint():
    db = data / "sessions" / "agent-group.sqlite3"
    with sqlite3.connect(db.as_uri() + "?mode=ro", uri=True) as conn:
        for _ in range(200):
            if (root / "in-flight").exists():
                replies = conn.execute("select body from messages where group_id='smoke'").fetchall()
                if ("left-result",) in replies and ("third-result",) in replies:
                    print("Two committed replies, third worker still in flight")
                    return
            time.sleep(.2)
    raise RuntimeError("Timed out before both successful replies were committed")


def check(stage):
    assert not (root / "unexpected").exists()
    assert (work / "keep.txt").read_text() == "original"
    db = data / "sessions" / "agent-group.sqlite3"
    with sqlite3.connect(db.as_uri() + "?mode=ro", uri=True) as conn:
        assert conn.execute("pragma integrity_check").fetchall() == [("ok",)]
        assert not conn.execute("pragma foreign_key_check").fetchall()
        if scenario == "clean":
            assert not any((root / n).exists() for n in ("Leader", "Left", "Right"))
            return
        group = json.loads(conn.execute("select data from groups where id='smoke'").fetchone()[0])
        assert group["name"] == "升级保留" and Path(group["workspace"]) == work
        members = group["members"]
        assert [m["instance_id"] for m in members] == ["Leader", *workers]
        assert all(m["duty"] == "role-" + m["name"] for m in members)
        meta = json.loads(conn.execute("select metadata from sessions where group_id='smoke'").fetchone()[0])
        rows = conn.execute("select seq,ts,sender,body from messages where group_id='smoke' order by seq").fetchall()
        saved = root / "baseline.json"
        if stage == "before":
            saved.write_text(json.dumps(rows))
        original = json.loads(saved.read_text())
        assert original and json.loads(json.dumps(rows[:len(original)])) == original, "History changed"
        done = stage in ("resume", "reopened", "removed")
        assert [r[3] for r in rows].count(goal) == 1
        expected = {"Leader": 1 + done, "Right": 1 + done, "Left": int(parallel), "Third": int(crash)}
        for name, count in expected.items():
            file = root / name
            actual = len(file.read_text().splitlines()) if file.exists() else 0
            assert count == actual, (stage, name, count, actual)
        assert meta["usage"]["calls"] == sum(expected.values()), meta["usage"]
        assert conn.execute("select count(*) from checkpoints where group_id='smoke'").fetchone()[0] == int(not done)
        assert (meta["state"] == "done") == done, meta["state"]
        for token, count in [("third-result", int(crash)), ("left-result", int(parallel)), ("right-result", int(done)), ("AG-summary-ok", int(done))]:
            assert sum(token in r[3] for r in rows) == count, token
        if crash:
            states = dict(conn.execute(
                "select a.number, a.state from attempts a join tasks t "
                "on (a.group_id,a.task_id)=(t.group_id,t.id) "
                "where t.group_id='smoke' and json_extract(t.data,'$.member')='Right'"))
            expected_states = {1: "running" if stage == "before" else "unconfirmed"}
            if done:
                expected_states[2] = "succeeded"
            assert states == expected_states, (stage, states)
        print(stage, scenario, meta["state"], expected, "archive OK")


if __name__ == "__main__":
    action = sys.argv[1]
    if action == "seed":
        seed()
    elif action == "wait":
        wait_for_checkpoint()
    elif action == "check":
        check(sys.argv[2])
    else:
        cli(action, sys.argv[2:])
