"""Agentes: detección por procesos, tokens por periodo, cuota y aviso único al 80 % de la sesión."""
import json
import os
import sqlite3
import sys
import tempfile
import unittest
from datetime import datetime, timedelta

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from isla_dinamica.services import quota_live  # noqa: E402
from isla_dinamica.services.agentproc import agent_of  # noqa: E402
from isla_dinamica.services.agents import (Agents, ClaudeReader, CodexReader, due_warnings, opencode_today,  # noqa: E402
                                           session_limit)

NOW = datetime(2026, 12, 20, 12, 0).astimezone()


def lim(used, reset=5000, minutes=300):
    return {"used_percent": used, "window_minutes": minutes, "resets_at": reset}


class ProcessTest(unittest.TestCase):
    def test_known_commands(self):
        for argv, key in ((["/opt/x/claude", "--args-from-env"], "claude"), (["node", "/usr/bin/codex"], "codex"),
                          (["node", "--no-warnings", "/x/bin/gemini.js"], "gemini"), (["opencode"], "opencode"),
                          (["/usr/share/code/code"], "vscode"), (["/usr/share/code/code --no-sandbox"], "vscode"),
                          (["/opt/Cursor/cursor"], "cursor")):
            self.assertEqual(agent_of(argv), key, argv)

    def test_helpers_and_others_are_ignored(self):
        for argv in ([""], [], ["/usr/share/code/code", "--type=renderer"], ["/usr/share/code/code --type=zygote"],
                     ["claude", "-p", "/usage"], ["/usr/lib/claude-desktop/claude-desktop"], ["vim", "claude"],
                     ["bash"], ["disclaimer", "--", "/x/claude"]):
            self.assertIsNone(agent_of(argv), argv)


class PeriodsTest(unittest.TestCase):
    AGES = ((0, 1), (6, 10), (7, 100), (29, 1000), (30, 10000))      # (días atrás, tokens)

    def write(self, root, lines):
        with open(os.path.join(root, "a.jsonl"), "w") as f:
            f.writelines(json.dumps(d) + "\n" for d in lines)
        os.utime(f.name, (NOW.timestamp(),) * 2)

    def check(self, got):
        self.assertEqual((got["tokens"], got["week"], got["month"]), (1, 11, 1111))

    def test_claude_counts_each_message_once(self):
        with tempfile.TemporaryDirectory() as d:
            self.write(d, [{"type": "assistant", "timestamp": (NOW - timedelta(days=a)).isoformat(),
                            "message": {"id": f"m{a}", "usage": {"input_tokens": n}}} for a, n in self.AGES] * 2)
            r = ClaudeReader(d, lambda: NOW)
            self.check(r.today())
            self.check(r.today())

    def test_codex(self):
        with tempfile.TemporaryDirectory() as d:
            self.write(d, [{"timestamp": (NOW - timedelta(days=a)).isoformat(), "payload": {
                "type": "token_count", "info": {"last_token_usage": {"output_tokens": n}}}} for a, n in self.AGES])
            self.check(CodexReader(d, lambda: NOW).today())

    def test_opencode(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "o.db")
            db = sqlite3.connect(path)
            db.execute("create table session_message (type, time_created, data)")
            for a, n in self.AGES:
                db.execute("insert into session_message values ('assistant', ?, ?)",
                           ((NOW - timedelta(days=a)).timestamp() * 1000, json.dumps({"tokens": {"input": n}})))
            db.commit()
            db.close()
            self.check(opencode_today(path, lambda: NOW))


class WarningTest(unittest.TestCase):
    def test_once_per_window_and_rearmed_by_the_reset(self):
        warned, seen = {}, []
        for used, reset, now in ((79, 5000, 1), (80, 5000, 2), (91, 5003, 3), (79.9, 5000, 4), (85, 5000, 5),
                                 (5, 23000, 6000), (82, 23000, 7000)):
            seen.append(len(due_warnings({"claude_limits": {"five_hour": lim(used, reset), "as_of": 1}}, warned, now)))
        self.assertEqual(seen, [0, 1, 0, 0, 0, 0, 1])

    def test_only_the_current_session_window_counts(self):
        self.assertIsNone(session_limit({"seven_day": lim(99, minutes=10080)}, 1))
        self.assertIsNone(session_limit({"five_hour": lim(99, reset=10)}, 20))       # ya se reinició
        self.assertIsNone(session_limit(None, 1))
        both = {"primary": lim(10), "secondary": lim(99, minutes=10080)}
        self.assertEqual(session_limit(both, 1)["used_percent"], 10)


class QuotaTest(unittest.TestCase):
    def test_claude_reports_every_window_it_gets(self):
        w = {"utilization": 40, "resets_at": "2026-12-20T15:00:00Z"}
        got = quota_live.parse_claude({"five_hour": w, "seven_day": w, "seven_day_opus": w, "seven_day_sonnet": None}, 1)
        self.assertEqual(set(got), {"five_hour", "seven_day", "seven_day_opus", "as_of"})
        self.assertEqual(got["seven_day_opus"]["name"], "semanal Opus")

    def test_without_a_session_nothing_is_run(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "c.json")
            with open(path, "w") as f:
                json.dump({"mcpOAuth": {}}, f)
            self.assertIsNone(quota_live.claude(path, renew=lambda: self.fail("no debe lanzar claude")))

    def test_polls_more_often_with_an_agent_and_keeps_the_last_answer(self):
        clock, answers, calls, warns = [0], [{"codex_limits": {"primary": lim(85, 99999)}}, {"codex_limits": None}], [], []

        def live():
            calls.append(clock[0])
            return answers[min(len(calls), 2) - 1]
        a = Agents(lambda: None, "/no", "/no", "/no", lambda: NOW, post=lambda f: f(), claude_json="/no", live=live,
                   clock=lambda: clock[0], on_warn=lambda k, x: warns.append(k), scan=lambda: ["codex"])
        for t in (0, 300, 600):
            clock[0] = t
            a.refresh_now()
        self.assertEqual(calls, [0])       # nadie en marcha: cada 30 min
        a.check_running()
        clock[0] = 900
        a.refresh_now()
        self.assertEqual(calls, [0, 900])
        self.assertEqual(a.data["codex_limits"]["primary"]["used_percent"], 85)
        self.assertEqual(warns, ["codex"])


if __name__ == "__main__":
    unittest.main()
