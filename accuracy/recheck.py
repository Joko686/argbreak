"""Checks the findings of argbreak without using its judgement.

recheck.py NEW PREFIX OLD    asks the NEW program about every option that the old
                            version lists, whether argbreak reported it or not
recheck.py --pages PROGRAM SNAPSHOT DIR    saves every help page as it is printed
recheck.py --table DIR      one row per program in DIR, as Markdown

Most programs are asked with the help flag beside the option. If that gives no
answer, the command runs with nothing but the option in an empty directory, which
is why this belongs into a container. Lines that start with MISSED or FALSE are for
a person to look at.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

UNKNOWN = "--recheck-made-this-up"
# Some parsers say it in other words when they know an option of a similar name.
REFUSALS = re.compile("unknown|unrecogni[sz]ed|unexpected|not expected|no such|not valid in this context", re.I)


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
    """The order of words in which an unknown option fails, and how that reads."""
    for words in (["--help", "{}"], ["{}", "--help", "--help"], ["{}"]):
        code, text = start(program, path + [UNKNOWN if w == "{}" else w for w in words])
        refusal = next((line.strip() for line in text.splitlines() if UNKNOWN in line), None)
        if code not in (0, None) and refusal:
            return words, refusal, code
    return None


def ask(flag, order, program, path):
    """The refusal, if the program no longer knows one of the spellings, and else
    what it says about the option."""
    words, refusal, failure = order
    said = ""
    for name in flag["names"]:
        given = name
        if flag.get("takes") == "value":
            value = (flag.get("choices") or ["1"])[0]
            given = f"{name}={value}" if name.startswith("--") else name + value
        code, text = start(program, path + [given if w == "{}" else w for w in words])
        joined = " ".join(text.split())
        # Parsers quote the option with or without its value and its dashes.
        for shown in (name, given, name.lstrip("-")):
            if " ".join(refusal.replace(UNKNOWN, shown).split()) in joined:
                return f"{name}: {refusal.replace(UNKNOWN, shown)[:150]}", ""
        if name[1] != "-" and "unknown shorthand flag" in joined and start(program, [*path, name])[0] != 0:
            return f"{name}: unknown shorthand flag", ""
        whole = re.compile(rf"(?<![\w-]){re.escape(name)}(?![\w-])")
        line = next((" ".join(l.split()) for l in text.splitlines() if whole.search(l)), "")
        if code == failure and REFUSALS.search(line):
            return f"{name}: {line[:150]}", ""
        said = said or f"{name} [exit {code}] {(line or joined)[:150]}"
    return None, said


def check(program, prefix, before):
    old, new = (json.loads(Path(f"{prefix}.{side}.json").read_text()) for side in ("old", "new"))
    report = json.loads(Path(f"{prefix}.probe.json").read_text())
    reported = {}
    for finding in report["findings"]:
        if finding["severity"] != "compatible":
            reported.setdefault((finding["command"], finding["subject"]), finding)
    gone = {f["command"] for f in report["findings"] if f["kind"] in ("command-removed", "command-renamed")}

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
            message, said = ask(flag, order, program, words)
            names = [(c, n) for n in flag["names"] for c in (path, "")]
            found = next((reported[key] for key in names if key in reported), None)
            what = f"{path} {'/'.join(flag['names'])}"
            if message and not (found and found["severity"] == "breaking"):
                lines.append(f"MISSED    {what}: {message}")
            elif not message and found and found["severity"] == "breaking":
                lines.append(f"FALSE     {what}: {said}, but: {found['message']}")
            elif found:
                lines.append(f"agreed    {what}: {found['severity']}, {message or 'still known'}")
            else:
                lines.append("")
        return lines

    with ThreadPoolExecutor(8) as pool:
        lines = [line for part in pool.map(command, sorted(old["commands"].items())) for line in part]
    for finding in report["findings"]:
        if finding["kind"] == "arg-required":
            for side, asked in (("old", before), ("new", program)):
                code, text = start(asked, finding["command"].split())
                text = " ".join(text.split())[:150]
                lines.append(f"argument  {finding['command']} without one, {side} [exit {code}] {text}")
    print(f"{sum(line == '' for line in lines)} options without a finding are accepted")
    print("\n".join(line for line in lines if line))


def pages(program, snapshot, directory):
    Path(directory).mkdir(parents=True, exist_ok=True)
    for path in [*json.loads(Path(snapshot).read_text())["commands"], "argbreak-made-this-up"]:
        code, text = start(program, [*path.split(), "--help"])
        (Path(directory) / f"{path.replace(' ', '-') or 'top'}.txt").write_text(f"{text}\n[exit {code}]\n")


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
                 count(probe, "risky"), f"{len(old.get('doubts', []))} → {len(new.get('doubts', []))}",
                 f"{recheck.count('MISSED ')} missed, {recheck.count('FALSE ')} false"]
        print("| " + " | ".join(map(str, cells)) + " |")


if sys.argv[1] == "--table":
    table(sys.argv[2])
elif sys.argv[1] == "--pages":
    pages(*sys.argv[2:])
else:
    check(*sys.argv[1:])
