"""Checks the findings of argbreak without using its judgement.

recheck.py PROGRAM PREFIX   asks the new PROGRAM about every option that the old
                            version lists, whether argbreak reported it or not
recheck.py --table DIR      one row per program in DIR, as Markdown

Only options are asked about, never a command on its own, and every start has the
help flag. Lines that start with MISSED or FALSE are for a person to look at.
"""

import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

UNKNOWN = "--recheck-made-this-up"


def start(program, words):
    with tempfile.TemporaryDirectory() as home:
        env = {"PATH": os.environ["PATH"], "HOME": home, "https_proxy": "http://127.0.0.1:9", "NO_COLOR": "1"}
        try:
            run = subprocess.run([program, *words], cwd=home, env=env, stdin=subprocess.DEVNULL,
                                 capture_output=True, text=True, errors="replace", timeout=20)
        except subprocess.TimeoutExpired:
            return None, ""
    return run.returncode, run.stderr + run.stdout


def form(program, path):
    """The order of words in which an unknown option fails and plain help does not."""
    for words in (["--help", "{}"], ["{}", "--help", "--help"]):
        if start(program, path + [w for w in words if w != "{}"])[0] != 0:
            continue
        if start(program, path + [UNKNOWN if w == "{}" else w for w in words])[0] not in (0, None):
            return words
    return None


def asks(flag, words):
    name = max(flag["names"], key=len)
    if flag.get("takes") == "value":
        choices = flag.get("choices") or ["1"]
        name = f"{name}={choices[0]}" if name.startswith("--") else name + choices[0]
    return [name if w == "{}" else w for w in words]


def check(program, prefix):
    old, new = (json.loads(Path(f"{prefix}.{side}.json").read_text()) for side in ("old", "new"))
    report = json.loads(Path(f"{prefix}.probe.json").read_text())
    reported = {}
    for finding in report["findings"]:
        if finding["severity"] != "compatible":
            reported.setdefault((finding["command"], finding["subject"]), finding)
    gone = {f["command"] for f in report["findings"] if f["kind"].startswith("command-")}

    def command(item):
        path, page = item
        words = path.split()
        if any(path == g or path.startswith(g + " ") for g in gone if g) or path not in new["commands"]:
            return [f"command   {path}: not in the new help"]
        order = form(program, words)
        if order is None:
            return [f"no answer {path or '(top)'}: {len(page.get('flags', []))} options"]
        lines = []
        for flag in page.get("flags", []):
            code, text = start(program, words + asks(flag, order))
            first = next((line for line in text.splitlines() if "rror" in line or "nknown" in line), "")[:160]
            names = [(c, n) for n in flag["names"] for c in (path, "")]
            found = next((reported[key] for key in names if key in reported), None)
            what = f"{path} {'/'.join(flag['names'])}"
            if code != 0 and not (found and found["severity"] == "breaking"):
                lines.append(f"MISSED    {what}: exit {code}, {first}")
            elif code == 0 and found and found["severity"] == "breaking":
                lines.append(f"FALSE     {what}: accepted, but: {found['message']}")
            elif found:
                lines.append(f"agreed    {what}: {found['severity']}, exit {code}")
            else:
                lines.append("")
        return lines

    with ThreadPoolExecutor(8) as pool:
        lines = [line for part in pool.map(command, sorted(old["commands"].items())) for line in part]
    print(f"{sum(line == '' for line in lines)} options without a finding are accepted")
    print("\n".join(line for line in lines if line))


def table(directory):
    print("| Program | Versions | Commands | Flags | Breaking by help | Breaking | Risky | Not read | Recheck |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- | --- |")
    for path in sorted(Path(directory).glob("*.probe.json")):
        name = path.name.removesuffix(".probe.json")
        probe, plain = json.loads(path.read_text()), json.loads((path.parent / f"{name}.help.json").read_text())
        count = lambda report, severity: sum(f["severity"] == severity for f in report["findings"])
        old, new = probe["old"], probe["new"]
        recheck = (path.parent / f"{name}.recheck.txt").read_text()
        cells = [name, f"{old['version']} → {new['version']}", f"{old['commands']} → {new['commands']}",
                 f"{old['flags']} → {new['flags']}", count(plain, "breaking"), count(probe, "breaking"),
                 count(probe, "risky"), f"{len(old['doubts'])} → {len(new['doubts'])}",
                 f"{recheck.count('MISSED ')} missed, {recheck.count('FALSE ')} false"]
        print("| " + " | ".join(map(str, cells)) + " |")


if sys.argv[1] == "--table":
    table(sys.argv[2])
else:
    check(sys.argv[1], sys.argv[2])
