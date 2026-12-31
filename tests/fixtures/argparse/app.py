"""Fixture program. Its help pages are committed next to it, see README.md."""

import argparse


def build():
    parser = argparse.ArgumentParser(prog="gizmo", description="Manage gizmos.")
    parser.add_argument("-V", "--version", action="version", version="gizmo 1.9.0")
    parser.add_argument("-v", "--verbose", action="count", help="say more, can be repeated")
    parser.add_argument("--config", metavar="FILE", default="gizmo.toml", help="settings file (default: %(default)s)")
    sub = parser.add_subparsers(dest="command", required=True)

    init = sub.add_parser("init", help="create a project", description="Create a project.")
    init.add_argument("name", help="project name")
    init.add_argument("--template", choices=["bin", "lib"], default="bin", help="what to create (default: %(default)s)")
    init.add_argument("-f", "--force", action="store_true", help="overwrite files")

    run = sub.add_parser("run", help="run a project", description="Run a project.")
    run.add_argument("--name", required=True, help="which project")
    run.add_argument("-o", "--output", "--out-file", help="write the result here")
    run.add_argument("--a-very-long-option-name", metavar="VALUE", help="a flag too long for the column")
    run.add_argument("--color", action=argparse.BooleanOptionalAction, default=True, help="use colours")
    run.add_argument("--jobs", type=int, default=4, help="parallel jobs (default: %(default)s)")
    run.add_argument("--tag", action="append", help="add a tag")
    speed = run.add_mutually_exclusive_group(required=True)
    speed.add_argument("--fast", action="store_true", help="skip checks")
    speed.add_argument("--safe", action="store_true", help="run every check")
    out = run.add_mutually_exclusive_group()
    out.add_argument("-q", "--quiet", action="store_true", help="print nothing")
    out.add_argument("--debug", nargs="?", const="all", metavar="AREA", help="print details")
    net = run.add_argument_group("network options", "How to reach the server.")
    net.add_argument("--retries", type=int, help="retry this often")
    net.add_argument("--header", nargs=2, metavar=("KEY", "VALUE"), help="send a header")
    net.add_argument("--host", nargs="+", help="hosts to try")
    net.add_argument("--exclude", nargs="*", help="hosts to skip")
    run.add_argument("script", help="script to run")
    run.add_argument("args", nargs=argparse.REMAINDER, help="passed to the script")
    return parser


def bare():
    """Subcommands without help texts only appear in the brace list."""
    parser = argparse.ArgumentParser(prog="gizmo")
    sub = parser.add_subparsers()
    sub.add_parser("init")
    sub.add_parser("run")
    parser.add_argument("files", nargs="*", help="files to use")
    return parser


if __name__ == "__main__":
    import sys

    build = bare if sys.argv[1:2] == ["bare"] else build
    args = sys.argv[2:] if sys.argv[1:2] == ["bare"] else sys.argv[1:]
    build().parse_args(args)
