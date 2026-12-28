"""Alivio de memoria: cuándo actúa, a qué apps toca y sus frenos (sin tocar cgroups reales)."""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from isla_dinamica.services.memrelief import MemRelief, app_name, plan, read_apps  # noqa: E402

GB = 1 << 30


class PlanTest(unittest.TestCase):
    def test_only_idle_big_apps_quietest_first(self):
        before = {"app-a.scope": (4 * GB, 0), "app-b.scope": (2 * GB, 0), "app-uso.scope": (4 * GB, 0),
                  "app-chica.scope": (GB // 10, 0)}
        after = {"app-a.scope": (4 * GB, 300_000), "app-b.scope": (2 * GB, 0), "app-uso.scope": (4 * GB, 3_000_000),
                 "app-chica.scope": (GB // 10, 0), "app-nueva.scope": (4 * GB, 0)}
        self.assertEqual(plan(before, after, 15, 2 * GB),
                         [("app-b.scope", int(1.2 * GB)), ("app-a.scope", 2 * GB - int(1.2 * GB))])
        self.assertEqual(plan(before, after, 15, 0), [])

    def test_names(self):
        self.assertEqual(app_name("app-com.google.Chrome-93411.scope"), "Chrome")
        self.assertEqual(app_name("app-firefox@abc.service"), "firefox")
        self.assertEqual(app_name(r"app-mi\x2dapp-12.scope"), "mi-app")

    def test_reads_only_graphical_apps(self):
        with tempfile.TemporaryDirectory() as d:
            for name in ("app-x-1.scope", "pipewire.service", "app-rota-2.scope"):
                os.mkdir(os.path.join(d, name))
                if "rota" not in name:
                    with open(os.path.join(d, name, "memory.stat"), "w") as f:
                        f.write("anon 500\nfile 900\n")
                    with open(os.path.join(d, name, "cpu.stat"), "w") as f:
                        f.write("usage_usec 7\n")
            self.assertEqual(read_apps(d), {"app-x-1.scope": (500, 7)})
        self.assertEqual(read_apps("/no/existe"), {})


class StepTest(unittest.TestCase):
    def setUp(self):
        self.mem = {"MemTotal": 16 * GB, "MemAvailable": GB, "SwapTotal": 4 * GB, "SwapFree": 4 * GB}
        self.taken, self.said = [], []
        self.m = MemRelief(lambda *a: self.said.append(a), root="/x", read_mem=lambda: dict(self.mem),
                           read=lambda r: {"app-a-1.scope": (3 * GB, 0)}, take=self.take, top=lambda: [],
                           post=lambda f: f())

    def take(self, _root, group, size):
        self.taken.append(group)
        self.mem["MemAvailable"] += size

    def run_at(self, *times):
        for t in times:
            self.m.step(t)

    def test_waits_fifteen_seconds_in_a_row(self):
        self.run_at(0, 14)
        self.mem["MemAvailable"] = 4 * GB
        self.run_at(15)
        self.mem["MemAvailable"] = GB
        self.run_at(16, 30)
        self.assertEqual(self.taken, [])
        self.run_at(31)
        self.assertEqual(self.taken, ["app-a-1.scope"])
        freed, apps, swap_full, _used, _top = self.said[0]
        self.assertEqual((freed, apps, swap_full), (int(1.8 * GB), ["a"], False))

    def test_at_most_once_every_ten_minutes(self):
        self.run_at(0, 15)
        self.mem["MemAvailable"] = GB
        self.run_at(20, 40, 600)
        self.assertEqual(len(self.taken), 1)
        self.run_at(616, 632)
        self.assertEqual(len(self.taken), 2)

    def test_full_or_missing_swap_only_warns(self):
        for total, free in ((4 * GB, GB // 2), (0, 0)):
            self.setUp()
            self.mem.update(SwapTotal=total, SwapFree=free)
            self.run_at(0, 15)
            self.assertEqual(self.taken, [])
            self.assertTrue(self.said[0][2])


if __name__ == "__main__":
    unittest.main()
