#!/bin/sh
# Run from this directory with Python 3.12. PYTHON picks the interpreter.
export COLUMNS=80 PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1
PYTHON=${PYTHON:-python}
"$PYTHON" app.py --help > root.txt
"$PYTHON" app.py init --help > init.txt
"$PYTHON" app.py run --help > run.txt
"$PYTHON" app.py bare --help > bare.txt
