"""Fixture program for Typer, which draws its help in boxes. See README.md."""

from enum import Enum
from typing import Annotated, Optional

import typer

app = typer.Typer(rich_markup_mode="rich", add_completion=True)


class Template(str, Enum):
    bin = "bin"
    lib = "lib"


@app.callback()
def main(
    verbose: Annotated[bool, typer.Option("--verbose", "-v", help="Say more.")] = False,
):
    """Manage gizmos."""


@app.command()
def init(
    name: Annotated[str, typer.Argument(help="Project name.")],
    template: Annotated[Template, typer.Option(help="What to create.")] = Template.bin,
    shout: Annotated[bool, typer.Option("--shout/--no-shout", help="Print in capitals.")] = False,
):
    """Create a project."""


@app.command()
def run(
    name: Annotated[str, typer.Option(help="Which project, by the name it was created with, which may be long.")],
    jobs: Annotated[int, typer.Option("--jobs", "-j", help="Parallel jobs.", envvar="GIZMO_JOBS")] = 4,
    a_very_long_option_name_that_needs_room: Annotated[Optional[str], typer.Option(help="A flag too long for the column.")] = None,
    force: Annotated[bool, typer.Option("--force", help="Overwrite files.", rich_help_panel="Danger zone")] = False,
):
    """Run a project."""


if __name__ == "__main__":
    app(prog_name="gizmo")
