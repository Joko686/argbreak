#!/usr/bin/env bash
# usage: accuracy/measure.sh ARGBREAK OUT
# Downloads the versions in updates.tsv and compares each pair. For a container
# or a CI job: it starts every one of these programs. Needs Linux on x86-64.
set -euo pipefail
argbreak=$(realpath "$1"); mkdir -p "$2"; out=$(realpath "$2"); cd "$(dirname "$0")"

fetch() { # program version sha256 source
  local dir="$out/programs/$1-$2" file
  mkdir -p "$dir"
  if [ "$4" = pypi ]; then
    python3 -m venv "$dir/venv"
    "$dir/venv/bin/pip" install -q --disable-pip-version-check "$1==$2" "setuptools<80"
    ln -s "venv/bin/$1" "$dir/$1"
    return
  fi
  file="$dir/$(basename "$4")"
  curl -sSfL --retry 3 -o "$file" "$4"
  echo "$3  $file" | sha256sum -c --quiet
  case "$file" in
    *.tar.gz) tar -xzf "$file" -C "$dir" ;;
    *.zip) unzip -q "$file" -d "$dir" ;;
    *) mv "$file" "$dir/$1" ;;
  esac
  rm -f "$file"
  [ -f "$dir/$1" ] || mv "$(find "$dir" -type f -name "$1" | head -1)" "$dir/$1"
  chmod +x "$dir/$1"
}

compare() { # program old new
  local old="$out/programs/$1-$2/$1" new="$out/programs/$1-$3/$1" to="$out/$1"
  "$argbreak" snapshot "$old" --release "$2" -o "$to.old.json"
  "$argbreak" snapshot "$new" --release "$3" -o "$to.new.json"
  "$argbreak" "$to.old.json" "$to.new.json" --fail-on never --json >"$to.help.json"
  "$argbreak" "$to.old.json" "$new" --new-version "$3" --probe --fail-on never --json >"$to.probe.json"
  "$argbreak" "$to.old.json" "$new" --new-version "$3" --probe --fail-on never --all >"$to.txt"
  python3 recheck.py "$new" "$to" "$old" >"$to.recheck.txt"
  python3 recheck.py --pages "$old" "$to.old.json" "$to.old.pages"
  python3 recheck.py --pages "$new" "$to.new.json" "$to.new.pages"
}

export -f fetch compare; export out argbreak
list=$(grep -v '^#' updates.tsv)
cut -f1-4 <<<"$list" | tr '\t' '\n' | xargs -d '\n' -n4 -P4 bash -euo pipefail -c 'fetch "$@"' _
awk -F'\t' '!($1 in old) {old[$1]=$2; next} {print $1; print old[$1]; print $2}' <<<"$list" |
  xargs -d '\n' -n3 -P3 bash -euo pipefail -c 'compare "$@"' _
python3 recheck.py --table "$out"
