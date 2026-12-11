"""Add the Assam demo (July 2026 flood, Upper Assam) to the website demo data. Additive: the Bihar
runs, buildings.json and facilities.json in public/demo are left as they are.

    python3 sar-dashboard-v3/scripts/build_demo_assam.py --area area-xxxxxxxx [--gateway http://localhost:3000]

Needs a running gateway with the Watch area (Watch tab) checked at least once. For each finished
radar result of the area, the run is copied like build_demo_data.py does (id
assam-<band>-<before>-<after>) and listed in public/demo/runs.json. Then public/demo/watch.json gets
the area, its results and its early-warning outlook (GET /watch/areas/<id>/outlook) as a read-only
snapshot for the Watch tab. Alert channels are never copied (the gateway does not list them).
Depth estimates and terrain tiles follow through build_demo_depth.add_depth when the gateway has them.
"""
import argparse
import datetime
import json

from build_demo_data import OUT, copy_run, get


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gateway", default="http://localhost:3000")
    ap.add_argument("--area", required=True, action="append", help="Watch area id (repeat for several)")
    ap.add_argument("--no-depth", action="store_true")
    a = ap.parse_args()
    watch = json.loads(get(a.gateway, "/watch"))
    runs = {r["id"]: r for r in json.loads(get(a.gateway, "/jobs"))}
    runs_p = OUT / "runs.json"
    demo_runs = json.loads(runs_p.read_text())
    areas, events, outlooks = [], [], {}
    for aid in a.area:
        area = next((x for x in watch["areas"] if x["id"] == aid), None)
        if not area:
            raise SystemExit(f"no Watch area {aid}")
        area = {k: v for k, v in area.items() if k not in ("has_webhook", "has_telegram", "last_result")}
        areas.append(area)
        outlooks[aid] = json.loads(get(a.gateway, f"/watch/areas/{aid}/outlook"))
        for e in (x for x in watch["events"] if x["area_id"] == aid):
            e = dict(e, notified=[])
            r = runs.get(e.get("run_id") or "")
            if e.get("status") == "done" and r and r.get("status") == "completed":
                s = r["summary"]
                rid = f"assam-{s['band'].lower()}-{s['baseline_date']}-{s['active_date']}"
                demo_runs = [x for x in demo_runs if x["id"] != rid] + [copy_run(a.gateway, r, rid)]
                e["run_id"] = rid
            else:
                e["run_id"] = None
            events.append(e)
    runs_p.write_text(json.dumps(demo_runs, indent=1))
    out = {"made_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
           "areas": areas, "events": events, "outlooks": outlooks}
    (OUT / "watch.json").write_text(json.dumps(out, separators=(",", ":")))
    print(f"watch.json: {len(areas)} areas, {len(events)} results; runs.json now {len(demo_runs)} runs")
    if not a.no_depth:
        from build_demo_depth import add_depth
        add_depth(a.gateway)


if __name__ == "__main__":
    main()
