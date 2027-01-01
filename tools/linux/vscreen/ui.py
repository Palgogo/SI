#!/usr/bin/python3
"""Activate or focus SImulator host buttons through AT-SPI.
ui.py <pid> list | <label> [n] [--focus] (n = which match, default 0; 'Path' 1 = Next)
"""
import sys, gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi
args = sys.argv[1:]
focus = "--focus" in args
if focus: args.remove("--focus")
pid, want = int(args[0]), args[1]; n = int(args[2]) if len(args) > 2 else 0
def walk(o, d=0):
    if o is None or d > 40: return
    yield o
    try: c = o.get_child_count()
    except Exception: return
    for i in range(c):
        try: yield from walk(o.get_child_at_index(i), d + 1)
        except Exception: pass
desk = Atspi.get_desktop(0); hits = []
for i in range(desk.get_child_count()):
    a = desk.get_child_at_index(i)
    try:
        if a is None or a.get_process_id() != pid: continue
    except Exception: continue
    for o in walk(a):
        try: r, name = o.get_role_name(), o.get_name() or ""
        except Exception: continue
        if "button" in r or "menu item" in r:
            if want == "list": print(r, "|", name)
            elif name == want or name.endswith("." + want): hits.append(o)
if want == "list": sys.exit()
if len(hits) <= n: print(f"not found: {want} (matches {len(hits)})"); sys.exit(1)
ok = hits[n].get_component_iface().grab_focus() if focus else hits[n].get_action_iface().do_action(0)
print("ok" if ok else "failed")
sys.exit(0 if ok else 1)
