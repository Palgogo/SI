import json
from pathlib import Path
import tempfile
import unittest

from bench_metrics import parse_stat, read_tree, CLOCK_TICKS, PAGE_SIZE
from benchmark_report import phase_metrics


def stat_line(pid,ppid,start=10,cpu=20,rss=40,comm="test process (x)"):
    # /proc/PID/stat fields 3 to 24.
    fields=["S",str(ppid)]+["0"]*20
    fields[11]=str(cpu)
    fields[19]=str(start)
    fields[21]=str(rss)
    return f"{pid} ({comm}) "+" ".join(fields)


class SamplerTests(unittest.TestCase):
    def test_comm_parentheses(self):
        item=parse_stat(stat_line(3,2))
        self.assertEqual(item,dict(pid=3,ppid=2,starttime=10,cpu_ticks=20,rss_bytes=40*PAGE_SIZE))

    def test_tree_reparent_and_reused_pid(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            def process(pid,ppid,start=10):
                p=root/str(pid)
                p.mkdir(exist_ok=True)
                p.joinpath("stat").write_text(stat_line(pid,ppid,start))
                p.joinpath("smaps_rollup").write_text("Pss: 13 kB\n")
            process(10,1)
            process(8,10)
            process(7,8)
            process(11,1)
            known=set()
            samples=read_tree(10,known,root)
            self.assertEqual([x["pid"] for x in samples],[7,8,10])
            self.assertEqual(samples[0]["pss_bytes"],13*1024)
            process(8,1) # child reparented
            self.assertEqual([x["pid"] for x in read_tree(10,known,root)],[7,8,10])
            process(8,1,99) # same PID, different identity
            self.assertEqual([x["pid"] for x in read_tree(10,known,root)],[7,10])

    def test_cpu_uses_identity_and_pss_is_not_partial(self):
        def proc(pid,start,cpu,pss):
            return dict(pid=pid,starttime=start,cpu_ticks=cpu,rss_bytes=1024**2,pss_bytes=pss)
        snapshots=[
            dict(t=0,phase="idle",processes=[proc(1,1,10,1024**2),proc(2,1,4,1024**2)]),
            dict(t=4,phase="idle",processes=[proc(1,1,10+CLOCK_TICKS,1024**2),proc(2,2,100,None)]),
        ]
        metrics=phase_metrics(snapshots,"idle",CLOCK_TICKS)
        self.assertEqual(metrics["sampled_cpu_pct_one_core"],25)
        self.assertEqual(metrics["median_rss_mib"],2)
        self.assertIsNone(metrics["median_pss_mib"])
        self.assertEqual(metrics["complete_pss_samples"],1)

    def test_incomplete_measurement_fails(self):
        with self.assertRaises(ValueError):
            phase_metrics([dict(t=0,phase="idle",processes=[{}])],"idle",CLOCK_TICKS)

if __name__=="__main__":
    unittest.main()
