#!/usr/bin/env python3
"""Summarize measured UI benchmark runs, retaining raw data & limitations."""
import argparse
import json
from pathlib import Path
import statistics as stats


def mb(bytes_):
    return round(bytes_ / 1024**2, 1)


def seconds_ms(value):
    return round(1000 * value, 1)


def phase_metrics(samples, phase, hz):
    group = [s for s in samples if s["phase"] == phase and s["processes"]]
    if len(group) < 2:
        raise ValueError(f"{phase}: insufficient process samples")
    interval = group[-1]["t"] - group[0]["t"]
    if interval < 3.0:
        raise ValueError(f"{phase}: incomplete {interval:.3f}s sample interval")
    rss = []
    pss = []
    by_id = {}
    for snapshot in group:
        processes = snapshot["processes"]
        rss.append(sum(p["rss_bytes"] for p in processes))
        if all(p["pss_bytes"] is not None for p in processes):
            pss.append(sum(p["pss_bytes"] for p in processes))
        for p in processes:
            key = p["pid"], p["starttime"]
            start, end = by_id.get(key,(p["cpu_ticks"],p["cpu_ticks"]))
            by_id[key] = start, max(end,p["cpu_ticks"])
    cpu_seconds=sum(end-start for start,end in by_id.values()) / hz
    return {
        "sample_count": len(group),
        "sampled_span_seconds": round(interval,3),
        "maximum_process_count": max(len(s["processes"]) for s in group),
        "median_rss_mib": mb(stats.median(rss)),
        "maximum_rss_mib": mb(max(rss)),
        "complete_pss_samples": len(pss),
        # Incomplete process-tree PSS measurements are omitted rather than
        # silently summing a subset of processes.
        "median_pss_mib": mb(stats.median(pss)) if len(pss)==len(group) else None,
        "maximum_pss_mib": mb(max(pss)) if len(pss)==len(group) else None,
        "sampled_cpu_pct_one_core": round(100*cpu_seconds/interval,2),
    }


def run_metrics(path):
    data=json.loads(path.read_text())
    events=data["phase_events_s"]
    if not data["success"] or data["sampling_error"]:
        raise ValueError(f"incomplete UI or sampler: {data['sampling_error']}")
    required=("launch","host_window_visible","board_window_visible",
              "table_verified","photo_action_start","photo_action_end",
              "photo_observed","photo_verified")
    for e in required:
        if e not in events:
            raise ValueError(f"missing marker {e}")
    if any(events[a]>events[b] for a,b in zip(required,required[1:])):
        raise ValueError(f"markers out of order: {events}")
    start=events["photo_action_start"]
    probes=data["photo_capture_probes"]
    observed=next(p for p in probes if p.get("full_verification",True) and p["match_score"]>=.8)
    # A coarse rejection may miss a real photo. It never tightens the
    # lower bound; only a fully tested negative capture can do that.
    failed=[p["capture_started"] for p in probes if p.get("full_verification",True)
            and p["capture_started"]<observed["capture_started"]]
    return {
        "mode":data["mode"],
        "launch_to_host_window_ms": seconds_ms(events["host_window_visible"]-events["launch"]),
        "launch_to_board_window_ms": seconds_ms(events["board_window_visible"]-events["launch"]),
        "launch_to_verified_table_ms": seconds_ms(events["table_verified"]-events["launch"]),
        "photo_action_driver_ms": seconds_ms(events["photo_action_end"]-start),
        "photo_visible_upper_bound_ms": seconds_ms(observed["capture_ended"]-start),
        "photo_visible_lower_bound_ms": seconds_ms(max(start,max(failed,default=start))-start),
        "photo_capture_probe_count": len(probes),
        "table_idle":phase_metrics(data["samples"],"table_idle",data["clock_ticks_per_second"]),
        "question_idle":phase_metrics(data["samples"],"question_idle",data["clock_ticks_per_second"]),
    }


def median(values):
    return round(stats.median(values),2) if all(v is not None for v in values) else None


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out",type=Path)
    args=parser.parse_args()
    root=args.out
    rows=[]
    errors=[]
    for d in sorted(root.glob("run-*")):
        try:
            row=run_metrics(d/"measurements.json")
            row["run"]=d.name
            row["resolution"]=d.name.split("-")[-1]
            rows.append(row)
        except (ValueError, StopIteration, KeyError, OSError) as exc:
            errors.append(f"{d.name}: {exc}")
    groups=[]
    for res,mode in sorted({(r["resolution"],r["mode"]) for r in rows}):
        rr=[r for r in rows if r["resolution"]==res and r["mode"]==mode]
        groups.append({
            "resolution":res,"mode":mode,"n":len(rr),
            "host_ms": median([r["launch_to_host_window_ms"] for r in rr]),
            "verified_table_ms": median([r["launch_to_verified_table_ms"] for r in rr]),
            "photo_lower_ms": median([r["photo_visible_lower_bound_ms"] for r in rr]),
            "photo_upper_ms": median([r["photo_visible_upper_bound_ms"] for r in rr]),
            "table_pss_mib": median([r["table_idle"]["median_pss_mib"] for r in rr]),
            "photo_pss_mib": median([r["question_idle"]["median_pss_mib"] for r in rr]),
            "table_rss_mib": median([r["table_idle"]["median_rss_mib"] for r in rr]),
            "photo_rss_mib": median([r["question_idle"]["median_rss_mib"] for r in rr]),
            "table_cpu_pct": median([r["table_idle"]["sampled_cpu_pct_one_core"] for r in rr]),
            "photo_cpu_pct": median([r["question_idle"]["sampled_cpu_pct_one_core"] for r in rr]),
        })
    output={"runs":rows,"group_medians":groups,"errors":errors}
    (root/"summary.json").write_text(json.dumps(output,indent=2))
    names=("resolution","mode","n","host_ms","verified_table_ms","photo_lower_ms",
           "photo_upper_ms","table_pss_mib","photo_pss_mib","table_rss_mib","photo_rss_mib",
           "table_cpu_pct","photo_cpu_pct")
    lines=["# Headless native photo-quiz benchmark", "",
           "Same runner, same release-build source tree and SIQ; synthetic X11 display, not a physical laptop.",
           "Raw per-run values and capture/sample timing are in `summary.json` and `run-*/measurements.json`.",
           "Values are medians, not pass/fail performance thresholds. Photo interval includes driver and screenshot overhead.",
           "PSS is apportioned memory; summed RSS double-counts shared pages. CPU % is sampled process-tree CPU as a fraction of one logical core.",
           "", "| "+" | ".join(names)+" |", "|"+"---|"*len(names)]
    for g in groups:
        lines.append("| "+" | ".join(str(g[n]) if g[n] is not None else "unavailable" for n in names)+" |")
    lines += ["","Payload sizes (logical bytes, not installed distributions):",""]
    size=root/"sizes.json"
    if size.exists():
        lines.append("```json")
        lines.extend(size.read_text().splitlines())
        lines.append("```")
    if errors:
        lines += ["","## Incomplete measurements",*["- "+err for err in errors]]
    result="\n".join(lines)+"\n"
    (root/"summary.md").write_text(result)
    print(result)
    expected={(res,mode):n for res,n in (("1920x1080",3),("3840x2160",1)) for mode in ("original","rust")}
    count={(g["resolution"],g["mode"]):g["n"] for g in groups}
    if errors or count!=expected:
        raise SystemExit(f"incomplete benchmark: expected {expected}, observed {count}")


if __name__=="__main__":
    main()
