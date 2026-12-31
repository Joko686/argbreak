"""Draws terminal output as an SVG: `argbreak ... --color always | python terminal.py 'title' dark > demo.svg`.

Used for the pictures in the README, so that they show what the program printed.
"""

import html
import re
import sys
import unicodedata

THEMES = {
    "dark": dict(back="#0d1117", bar="#161b22", line="#30363d", text="#e6edf3", dim="#8b949e", red="#ff7b72",
                 yellow="#e3b341", green="#7ee787", cyan="#79c0ff"),
    "light": dict(back="#ffffff", bar="#f6f8fa", line="#d1d9e0", text="#1f2328", dim="#59636e", red="#cf222e",
                  yellow="#9a6700", green="#1a7f37", cyan="#0550ae"),
}
COLORS = {31: "red", 32: "green", 33: "yellow", 34: "cyan", 36: "cyan", 90: "dim", 91: "red", 92: "green",
          93: "yellow", 94: "cyan", 96: "cyan"}
CELL, ROW, SIZE, PAD, BAR = 8.4, 20, 14, 20, 38
FONT = "ui-monospace, SFMono-Regular, 'SF Mono', Menlo, Consolas, 'Liberation Mono', monospace"


def width(text):
    return sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in text)


def spans(line, state):
    """Yields (text, classes) and keeps the style across lines."""
    for part in re.split(r"(\x1b\[[0-9;]*m)", line):
        code = re.fullmatch(r"\x1b\[([0-9;]*)m", part)
        if not code:
            if part:
                yield part, " ".join(sorted(state))
            continue
        for number in map(int, filter(None, (code[1] or "0").split(";"))):
            if number == 0:
                state.clear()
            elif number == 1:
                state.add("bold")
            elif number == 2:
                state.add("dim")
            elif number in COLORS:
                state -= set(COLORS.values())
                state.add(COLORS[number])


def joined(parts):
    """Puts words of one style back together, as argbreak colours word by word."""
    runs = []
    for text, classes in parts:
        if len(runs) > 1 and not runs[-1][0].strip() and len(runs[-1][0]) == 1 and runs[-2][1] == classes:
            text = runs[-2][0] + runs.pop()[0] + text
            runs[-1] = (text, classes)
        elif runs and runs[-1][1] == classes:
            runs[-1] = (runs[-1][0] + text, classes)
        else:
            runs.append((text, classes))
    return runs


def main():
    title, theme = sys.argv[1], THEMES[sys.argv[2]]
    lines = sys.stdin.buffer.read().decode("utf-8").rstrip().splitlines()
    plain = [re.sub(r"\x1b\[[0-9;]*m", "", line) for line in lines]
    wide = round(max(map(width, plain + [title])) * CELL + 2 * PAD)
    high = BAR + PAD + len(lines) * ROW + PAD - 6
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{wide}" height="{high}" viewBox="0 0 {wide} {high}" role="img">',
        f"<title>{html.escape(title)}</title>",
        f"<style>text{{font:{SIZE}px {FONT};fill:{theme['text']};white-space:pre}}.bold{{font-weight:600}}",
        "".join(f".{name}{{fill:{theme[name]}}}" for name in ("red", "yellow", "green", "cyan", "dim")) + "</style>",
        f'<rect x=".5" y=".5" width="{wide - 1}" height="{high - 1}" rx="8" fill="{theme["back"]}" stroke="{theme["line"]}"/>',
        f'<path d="M1 {BAR}V8.5a7.5 7.5 0 0 1 7.5-7.5h{wide - 17}a7.5 7.5 0 0 1 7.5 7.5V{BAR}z" fill="{theme["bar"]}"/>',
        f'<path d="M1 {BAR}.5h{wide - 2}" stroke="{theme["line"]}"/>',
        f'<text x="{PAD}" y="24" xml:space="preserve"><tspan class="dim">$ </tspan>{html.escape(title)}</text>',
    ]
    state = set()
    for number, line in enumerate(lines):
        y, column = BAR + PAD + number * ROW + 11, 0
        for text, classes in joined(spans(line, state)):
            blank = len(text) - len(text.lstrip(" "))
            if text.strip():
                # A fixed length keeps the columns aligned in every font.
                shown = text.strip(" ")
                x, long = PAD + (column + blank) * CELL, width(shown) * CELL
                style = f' class="{classes}"' if classes else ""
                out.append(f'<text x="{x:.1f}" y="{y}" textLength="{long:.1f}" xml:space="preserve"{style}>{html.escape(shown)}</text>')
            column += width(text)
    out.append("</svg>")
    sys.stdout.buffer.write("\n".join(out).encode("utf-8") + b"\n")


main()
