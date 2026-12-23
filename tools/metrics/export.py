#!/usr/bin/env python3
"""T3-0 opt-in metrics export over archived PolyOrch run ledgers.

Reads explicit run directories (events.ndjson + provenance.json) chosen by a user
or CI and prints formula-version-1 metrics as JSON. Performs no collection,
network access, or telemetry.
"""
import argparse
import json
import pathlib
import sys

FORMULA_VERSION = 2


def _load_run(run_dir):
    run_dir = pathlib.Path(run_dir)
    events_path = run_dir / "events.ndjson"
    provenance_path = run_dir / "provenance.json"
    if not events_path.is_file():
        raise ValueError("missing events.ndjson in %s" % run_dir)
    if not provenance_path.is_file():
        raise ValueError("missing provenance.json in %s" % run_dir)
    events = []
    for line_no, line in enumerate(
        events_path.read_text(encoding="utf-8").splitlines(), 1
    ):
        if not line.strip():
            continue
        try:
            event = json.loads(line)
        except ValueError as exc:
            raise ValueError(
                "%s:%d invalid event JSON: %s" % (events_path, line_no, exc)
            )
        if not isinstance(event, dict):
            raise ValueError(
                "%s:%d event must be a JSON object" % (events_path, line_no)
            )
        events.append(event)
    provenance = json.loads(provenance_path.read_text(encoding="utf-8"))
    if not isinstance(provenance, dict):
        raise ValueError("%s provenance must be a JSON object" % provenance_path)
    return events, provenance


def compute_metrics(run_dirs):
    """Compute formulaVersion 1 metrics from explicit run ledger directories."""
    action_keys = {}
    plugin_names = set()
    plugin_runs = set()
    plugin_executions = 0
    run_ids = set()
    task_executions = 0
    non_success_task_executions = 0
    total_duration_ms = 0

    for run_dir in run_dirs:
        events, provenance = _load_run(run_dir)
        run_section = provenance.get("run") or {}
        if not isinstance(run_section, dict):
            raise ValueError("%s provenance run must be an object" % run_dir)
        command = run_section.get("command")
        if not isinstance(command, str) or not command:
            raise ValueError("%s provenance run.command is invalid" % run_dir)
        run_id = run_section.get("runId")
        if run_id is not None and (not isinstance(run_id, str) or not run_id):
            raise ValueError("%s provenance run.runId is invalid" % run_dir)
        if not run_id:
            started = next(
                (e for e in events if e.get("type") == "runStarted"), None
            )
            run_id = started.get("runId") if started else None
        if not isinstance(run_id, str) or not run_id:
            raise ValueError("missing runId in %s" % run_dir)
        if run_id in run_ids:
            raise ValueError("duplicate runId %r in %s" % (run_id, run_dir))
        run_ids.add(run_id)

        inputs_by_task = {}
        tasks = provenance.get("tasks") or []
        if not isinstance(tasks, list):
            raise ValueError("%s provenance tasks must be a list" % run_dir)
        for task in tasks:
            if not isinstance(task, dict):
                raise ValueError("%s provenance task must be an object" % run_dir)
            task_id = task.get("taskId")
            if task_id is not None and not isinstance(task_id, str):
                raise ValueError("%s provenance taskId is invalid" % run_dir)
            if task_id:
                inputs_digest = task.get("inputsDigest")
                if inputs_digest is not None and not isinstance(
                    inputs_digest, str
                ):
                    raise ValueError(
                        "%s provenance inputsDigest is invalid" % run_dir
                    )
                inputs_by_task[task_id] = inputs_digest
            plugin = task.get("plugin")
            if plugin is not None and not isinstance(plugin, str):
                raise ValueError("%s provenance plugin is invalid" % run_dir)
            if isinstance(plugin, str) and plugin:
                plugin_executions += 1
                plugin_names.add(plugin)
                plugin_runs.add(run_id)

        for event in events:
            if event.get("type") != "taskFinished":
                continue
            task_id = event.get("taskId")
            if not isinstance(task_id, str) or not task_id:
                raise ValueError(
                    "taskFinished missing taskId in %s" % run_dir
                )
            duration_ms = event.get("durationMs")
            if isinstance(duration_ms, bool) or not isinstance(
                duration_ms, int
            ):
                raise ValueError(
                    "taskFinished durationMs must be an integer in %s"
                    % run_dir
                )
            if duration_ms < 0:
                raise ValueError(
                    "negative durationMs for task %s in %s" % (task_id, run_dir)
                )
            if event.get("status") != "success":
                non_success_task_executions += 1
                continue
            inputs_digest = inputs_by_task.get(task_id)
            key = (command, task_id, inputs_digest)
            entry = action_keys.get(key)
            if entry is None:
                entry = {
                    "command": command,
                    "taskId": task_id,
                    "inputsDigest": inputs_digest,
                    "executions": 0,
                    "distinctRuns": set(),
                    "totalDurationMs": 0,
                }
                action_keys[key] = entry
            entry["executions"] += 1
            entry["distinctRuns"].add(run_id)
            entry["totalDurationMs"] += duration_ms
            task_executions += 1
            total_duration_ms += duration_ms

    keys = []
    repeat_executions = 0
    repeated_key_duration_ms = 0
    same_inputs_repeat_keys = 0
    for entry in sorted(
        action_keys.values(),
        key=lambda e: (e["command"], e["taskId"], e["inputsDigest"] or ""),
    ):
        executions = entry["executions"]
        distinct_runs = len(entry["distinctRuns"])
        if entry["inputsDigest"] is not None:
            if executions >= 2:
                repeat_executions += executions - 1
                repeated_key_duration_ms += entry["totalDurationMs"]
            if distinct_runs >= 2:
                same_inputs_repeat_keys += 1
        keys.append(
            {
                "command": entry["command"],
                "taskId": entry["taskId"],
                "inputsDigest": entry["inputsDigest"],
                "executions": executions,
                "distinctRuns": distinct_runs,
                "totalDurationMs": entry["totalDurationMs"],
            }
        )

    share = (
        round(repeated_key_duration_ms / total_duration_ms, 6)
        if total_duration_ms > 0
        else 0.0
    )
    return {
        "formulaVersion": FORMULA_VERSION,
        "runs": len(run_ids),
        "taskExecutions": task_executions,
        "nonSuccessTaskExecutions": non_success_task_executions,
        "totalTaskDurationMs": total_duration_ms,
        "repeatExecutions": repeat_executions,
        "repeatedKeyDurationMs": repeated_key_duration_ms,
        "repeatedKeyWallTimeShare": share,
        "sameInputsRepeatKeys": same_inputs_repeat_keys,
        "pluginExecutions": plugin_executions,
        "pluginNames": sorted(plugin_names),
        "pluginRuns": len(plugin_runs),
        "actionKeys": keys,
    }


def main(argv):
    parser = argparse.ArgumentParser(
        description="Opt-in PolyOrch metrics export over explicit run directories."
    )
    parser.add_argument(
        "runs",
        nargs="+",
        help="archived run directory containing events.ndjson and provenance.json",
    )
    args = parser.parse_args(argv)
    try:
        result = compute_metrics(args.runs)
    except (OSError, ValueError) as exc:
        print("metrics-export: error: %s" % exc, file=sys.stderr)
        return 1
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
