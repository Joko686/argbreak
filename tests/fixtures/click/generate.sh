#!/bin/sh
# Needs click, typer and rich-click. PYTHON picks the interpreter.
export COLUMNS=80 TERMINAL_WIDTH=80 PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1
PYTHON=${PYTHON:-python}
"$PYTHON" app.py --help > root.txt
"$PYTHON" app.py init --help > init.txt
"$PYTHON" app.py run --help > run.txt
"$PYTHON" typed.py --help > typed-root.txt
"$PYTHON" typed.py init --help > typed-init.txt
"$PYTHON" typed.py run --help > typed-run.txt
"$PYTHON" rich_app.py --help > rich-root.txt
"$PYTHON" rich_app.py init --help > rich-init.txt
