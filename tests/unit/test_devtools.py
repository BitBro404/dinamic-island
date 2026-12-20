"""Funciones para desarrollo: agente esperando, CI en vivo y comando largo (sin red ni ~/.bashrc real)."""
import json
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from isla_dinamica.platform.focus import choose_window  # noqa: E402
from isla_dinamica.services import longcmd  # noqa: E402
from isla_dinamica.services.agentwait import AgentWait, claude_sessions, codex_sessions  # noqa: E402
from isla_dinamica.services.ci import CI, build_query, parse_ref  # noqa: E402


class AgentWaitTest(unittest.TestCase):
    def setUp(self):
        self.state, self.now, self.said = "busy", 0, []
        self.w = AgentWait(lambda: None, lambda w: self.said.append(w["why"]), clock=lambda: self.now,
                           claude=lambda: {"c": {"agent": "claude", "state": self.state, "pid": 1, "name": "x"}})

    def go(self, state):
        self.state = state
        self.w.step()
        return [w["why"] for w in self.w.waiting.values()]

    def test_done_ask_and_back_to_work(self):
        self.assertEqual(self.go("busy"), [])
        self.assertEqual(self.go("waiting"), ["ask"])
        self.assertEqual(self.go("busy"), [])
        self.assertEqual(self.go("idle"), ["done"])
        self.go("idle")
        self.assertEqual(self.said, ["ask", "done"])
        self.now = 601
        self.assertEqual(self.go("idle"), [])

    def test_idle_at_start_is_silent_and_seen_keeps_questions(self):
        self.assertEqual(self.go("idle"), [])
        self.go("waiting")
        self.w.seen()
        self.assertEqual(len(self.w.waiting), 1)
        self.assertEqual(self.go("idle"), [])

    def test_readers(self):
        with tempfile.TemporaryDirectory() as d:
            os.mkdir(os.path.join(d, "7"))
            for pid in (7, 8):
                with open(os.path.join(d, f"{pid}.json"), "w") as f:
                    json.dump({"pid": pid, "status": "busy", "cwd": "/a/repo"}, f)
            self.assertEqual(claude_sessions(d, proc=d),
                             {"claude-7": {"agent": "claude", "state": "busy", "pid": 7, "name": "repo"}})
            with open(os.path.join(d, "s.jsonl"), "w") as f:
                for kind in ("task_started", "task_complete", "token_count"):
                    f.write(json.dumps({"payload": {"type": kind}}) + "\n")
            self.assertEqual([s["state"] for s in codex_sessions(d).values()], ["idle"])


class FocusTest(unittest.TestCase):
    def test_window_of_the_process(self):
        ws = [("google-chrome", "Claude"), ("xfce4-terminal", "Terminal"), ("com.anthropic.Claude", "Otra"),
              ("com.anthropic.Claude", "Mi sesión")]
        self.assertEqual(choose_window(ws, ["claude", "claude-desktop"], "Mi sesión"), 3)
        self.assertEqual(choose_window(ws, ["bash", "xfce4-terminal"], "x"), 1)
        self.assertIsNone(choose_window(ws, ["sh", "systemd"], ""))


def ref(*checks, oid="a"):
    return {"ref": {"target": {"oid": oid, "url": "u", "statusCheckRollup": {"contexts": {"nodes": list(checks)}}}}}


OK = {"name": "lint", "status": "COMPLETED", "conclusion": "SUCCESS"}
RUN = {"name": "test", "status": "IN_PROGRESS", "conclusion": None}
BAD = {"name": "test", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "d",
       "steps": {"nodes": [{"name": "Instalar", "conclusion": "SUCCESS"}, {"name": "Pytest", "conclusion": "FAILURE"}]}}


class CITest(unittest.TestCase):
    def test_parse(self):
        self.assertIsNone(parse_ref(None))
        self.assertIsNone(parse_ref(ref()))
        it = parse_ref(ref(OK, RUN))
        self.assertEqual((it["state"], it["done"], it["total"]), ("PENDING", 1, 2))
        self.assertEqual(parse_ref(ref(OK, BAD))["failed"], {"check": "test", "step": "Pytest", "url": "d"})

    def test_branch_is_quoted(self):
        self.assertIn(r'"refs/heads/a\"b"', build_query([("o/r", 'a"b')]))

    def test_notifies_only_on_finish(self):
        said, node = [], [None]
        ci = CI(lambda: None, lambda *a: said.append(a[2]["state"]), repos=lambda: [{"slug": "o/r", "branch": "m"}])
        ci.poll.soon = lambda _s: None

        def got(n):
            node[0] = n
            ci._got(ci.targets(), json.dumps({"data": {"r0": n}}), "")
        got(ref(BAD))                     # ya estaba al arrancar
        got(ref(BAD))
        self.assertEqual(said, [])
        got(ref(RUN, oid="b"))
        self.assertEqual(len(ci.active()), 1)
        got(ref(BAD, oid="b"))
        got(ref(OK, oid="c"))
        self.assertEqual(said, ["FAILURE", "SUCCESS"])
        self.assertTrue(ci.told("o/r"))


class LongCommandTest(unittest.TestCase):
    def test_name_hides_arguments(self):
        self.assertEqual(longcmd.command_name("  512  TOKEN=x sudo npm test --key=1"), "npm test")
        self.assertEqual(longcmd.command_name("5 ./build.sh S3creto"), "build.sh")
        self.assertIsNone(longcmd.command_name("5 vim a.py"))

    def test_parse(self):
        self.assertEqual(longcmd.parse("1\n95\n  5  make all"), ("make all", 1, 95))
        for bad in ("130\n95\n 5 make", "0\n3\n 5 make", "basura", "x\ny\nz"):
            self.assertIsNone(longcmd.parse(bad))

    def test_install_keeps_the_rest(self):
        with tempfile.TemporaryDirectory() as d:
            rc, hook = os.path.join(d, "rc"), os.path.join(d, "c", "h.bash")
            with open(rc, "w") as f:
                f.write("alias a=b")
            longcmd.install(True, rc, hook)
            longcmd.install(True, rc, hook)
            with open(rc) as f:
                self.assertEqual(f.read().count(longcmd.MARK), 1)
            longcmd.install(False, rc, hook)
            with open(rc) as f:
                self.assertEqual(f.read(), "alias a=b\n")

    def test_hook_in_real_bash(self):
        with tempfile.TemporaryDirectory() as d:
            os.mkdir(os.path.join(d, "isla-dinamica"))
            hook = os.path.join(d, "h.bash")
            with open(hook, "w") as f:
                f.write(longcmd.HOOK.replace(">= 30", ">= 1"))
            with open(os.path.join(d, "rc"), "w") as f:
                f.write(f"PROMPT_COMMAND='OTRO=$?'\n. {hook}\n. {hook}\n")
            env = dict(os.environ, XDG_RUNTIME_DIR=d, HISTFILE=os.path.join(d, "hist"), TERM="dumb")
            out = subprocess.run(["bash", "--noprofile", "--rcfile", os.path.join(d, "rc"), "-i"], env=env, text=True,
                                 input="true\n(sleep 2; exit 3)\necho rc=$OTRO\n", capture_output=True, timeout=20)
            files = os.listdir(os.path.join(d, "isla-dinamica"))
            self.assertEqual(len(files), 1, out.stderr)
            with open(os.path.join(d, "isla-dinamica", files[0])) as f:
                rc, _secs, line = f.read().split("\n", 2)
            self.assertEqual(rc, "3")
            self.assertIn("sleep 2", line)
            self.assertIn("rc=3", out.stdout)        # los demás PROMPT_COMMAND siguen viendo el resultado


if __name__ == "__main__":
    unittest.main()
