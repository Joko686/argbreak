"""Fixture program. Its help pages are committed next to it, see README.md."""

import sys

import click

SETTINGS = {"help_option_names": ["-h", "--help"]}


@click.group(context_settings=SETTINGS)
@click.version_option("1.9.0")
@click.option("-v", "--verbose", count=True, help="Say more.")
@click.option("--config", type=click.Path(), envvar="GIZMO_CONFIG", show_envvar=True, help="Settings file.")
def cli(verbose, config):
    """Manage gizmos."""


@cli.command()
@click.argument("name")
@click.option("--template", type=click.Choice(["bin", "lib"]), default="bin", show_default=True, help="What to create.")
@click.option("--shout / --no-shout", default=False, help="Print in capitals.")
@click.option("-f", "--force", is_flag=True, help="Overwrite files.")
def init(name, template, shout, force):
    """Create a project."""


@cli.command()
@click.argument("script")
@click.argument("args", nargs=-1)
@click.option("--name", required=True, help="Which project.")
@click.option("--jobs", type=int, default=4, show_default=True, required=True, help="Parallel jobs.")
@click.option("--level", type=click.IntRange(0, 9), default=1, show_default=True, help="How hard to try.")
@click.option("--tag", multiple=True, help="Add a tag.")
@click.option("--header", nargs=2, type=str, help="Send a header.")
@click.option("--a-very-long-option-name-that-needs-room", metavar="VALUE", help="A flag too long for the column.")
@click.option("--mode", type=click.Choice(["fast", "safe", "paranoid"]), default="safe", show_default=True, help="Which checks to run.")
@click.option("--old", is_flag=True, help="(DEPRECATED) Use --mode.")
def run(**options):
    """Run a project."""


if __name__ == "__main__":
    cli(args=sys.argv[1:], prog_name="gizmo")
