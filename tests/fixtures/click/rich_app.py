"""Fixture program for rich-click, which draws its help in boxes. See README.md."""

import sys

import rich_click as click


@click.group()
def cli():
    """Manage gizmos."""


@cli.command()
@click.argument("name")
@click.option("--template", type=click.Choice(["bin", "lib"]), default="bin", show_default=True, help="What to create.")
@click.option("--shout / --no-shout", default=False, help="Print in capitals.")
@click.option("-j", "--jobs", type=int, default=4, show_default=True, required=True, help="Parallel jobs. This text is long enough to be wrapped onto a second line inside its box.")
def init(**options):
    """Create a project."""


if __name__ == "__main__":
    cli(args=sys.argv[1:], prog_name="gizmo")
