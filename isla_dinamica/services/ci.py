"""CI en vivo: estado de los checks del último commit de la rama actual de cada repo vigilado.

Una sola consulta GraphQL por vuelta con `gh` (como deploys.py): cada 30 s con algo en curso, si no cada 2 min.
"""
import json
import time

from gi.repository import GLib

from ..util.proc import dbg, run
from .github import ci_state
from .poller import Poller

BUSY, CALM = 30, 120
MAX_REPOS = 15
BAD = {"FAILURE", "TIMED_OUT", "STARTUP_FAILURE", "ERROR", "ACTION_REQUIRED"}
_FIELDS = """target { ... on Commit { oid url statusCheckRollup { contexts(first: 30) { nodes {
  ... on CheckRun { name status conclusion detailsUrl steps(first: 60) { nodes { name conclusion } } }
  ... on StatusContext { context state targetUrl } } } } } }"""


def build_query(targets):
    """Consulta para [(«owner/repo», rama)]. La rama va citada como JSON: admite cualquier carácter."""
    parts = []
    for i, (slug, branch) in enumerate(targets):
        owner, name = slug.split("/", 1)
        parts.append(f"r{i}: repository(owner: {json.dumps(owner)}, name: {json.dumps(name)}) "
                     f"{{ ref(qualifiedName: {json.dumps('refs/heads/' + branch)}) {{ {_FIELDS} }} }}")
    return "query { " + " ".join(parts) + " }"


def parse_ref(node):
    """Un repo de la respuesta → {oid, url, state, done, total, failed} o None si el commit no tiene CI."""
    target = ((node or {}).get("ref") or {}).get("target") or {}
    checks = [c for c in ((target.get("statusCheckRollup") or {}).get("contexts") or {}).get("nodes") or [] if c]
    state = ci_state(checks)
    if not state:
        return None
    failed = None
    for c in checks:
        if (c.get("conclusion") or c.get("state")) in BAD:
            step = next((s["name"] for s in (c.get("steps") or {}).get("nodes") or [] if s.get("conclusion") in BAD), None)
            failed = {"check": c.get("name") or c.get("context") or "CI", "step": step,
                      "url": c.get("detailsUrl") or c.get("targetUrl")}
            break
    done = sum(1 for c in checks if c.get("conclusion") or c.get("state") in BAD | {"SUCCESS"})
    return {"oid": target.get("oid"), "url": target.get("url"), "state": state, "done": done, "total": len(checks),
            "failed": failed}


class CI:
    def __init__(self, on_change, on_event, enabled=lambda: True, repos=list, env=dict, run_=run, clock=time.time):
        self.on_change, self.on_event, self.enabled = on_change, on_event, enabled
        self.repos, self.env, self.run, self.clock = repos, env, run_, clock
        self.items = {}           # («owner/repo», rama) → parse_ref
        self._told = {}           # «owner/repo» → cuándo se avisó por última vez
        self._loading = False
        self.poll = Poller(self.refresh).soon(15)

    def targets(self):
        return list(dict.fromkeys((s["slug"], s["branch"]) for s in self.repos()
                                  if s.get("slug") and s.get("branch") and not s.get("error")))[:MAX_REPOS]

    def active(self):
        return [(k, v) for k, v in self.items.items() if v and v["state"] == "PENDING"]

    def told(self, slug):
        """¿Se avisó de este repo en los últimos 10 min? (para que el CI de la PR no repita el aviso)"""
        return self.clock() - self._told.get(slug, 0) < 600

    def refresh(self):
        if self._loading:
            return
        targets = self.targets() if self.enabled() else []
        if not targets or not GLib.find_program_in_path("gh"):
            if self.items:
                self.items = {}
                self.on_change()
            self.poll.soon(CALM)
            return
        self._loading = True
        self.run(["gh", "api", "graphql", "-f", "query=" + build_query(targets)],
                 lambda ok, out, err: self._got(targets, out, err), env=self.env())

    def _got(self, targets, out, err):
        self._loading = False
        try:              # un repo sin acceso da error, pero los demás llegan igual en «data»
            data = json.loads(out)["data"]
        except (ValueError, KeyError, TypeError):
            data = None
        if isinstance(data, dict):
            new = {}
            for i, key in enumerate(targets):
                new[key] = it = parse_ref(data.get(f"r{i}"))
                if key in self.items:
                    self._compare(key, self.items[key], it)
            self.items = new
            self.on_change()
        else:
            dbg("ci:", err.strip()[:200])
        self.poll.soon(BUSY if self.active() else CALM)

    def _compare(self, key, old, it):
        """Avisa al terminar: un commit nuevo o uno que estaba en curso. Lo que ya había al arrancar, no."""
        if not it or it["state"] == "PENDING":
            return
        if old and old["oid"] == it["oid"] and old["state"] == it["state"]:
            return
        self._told[key[0]] = self.clock()
        self.on_event(key[0], key[1], it)
