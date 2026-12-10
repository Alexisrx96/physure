# physure/cli.py
import argparse
import sys

from physure.scripts.generate_types import generate


def main():
    """Entry point of the ``physure`` console command.

    Subcommands: ``sync-types`` (regenerate the type stubs of the unit
    catalog), ``repl`` (calculator, or evaluate expressions and exit) and
    ``run`` (a ``.phs`` file or expression). With no subcommand and a first
    argument that does not start with ``-``, the arguments are evaluated as
    PHS. ``python -m physure`` does not go through here and has no options.

    ``sync-types`` rewrites three tracked files (``_generated_types.py``,
    ``core/registry.pyi`` and ``units/__init__.pyi``), although its success
    message names only the first two.
    """
    parser = argparse.ArgumentParser(description="Physure CLI Tool")
    subparsers = parser.add_subparsers(dest="command")

    # sync-types command
    _ = subparsers.add_parser(
        "sync-types", help="Generate type hints for available units."
    )

    # repl command
    repl_parser = subparsers.add_parser(
        "repl", help="Interactive unit-aware calculator (PHS syntax)."
    )
    repl_parser.add_argument(
        "expression",
        nargs="*",
        help="Evaluate this expression or file and exit instead of starting a REPL.",
    )

    # run command
    run_parser = subparsers.add_parser(
        "run", help="Run a .phs script file or PHS expression."
    )
    run_parser.add_argument(
        "expression",
        nargs="+",
        help="Path to .phs file or expression to execute.",
    )

    args = parser.parse_args()

    if args.command in ("repl", "run"):
        from physure.repl import main as repl_main

        sys.exit(repl_main(args.expression))

    if args.command == "sync-types":
        print("Synchronizing types for Physure units...")
        try:
            generate()
            print(
                "Successfully generated _generated_types.py and registry.pyi"
            )
        except Exception as e:
            print(f"Error generating types: {e}", file=sys.stderr)
            sys.exit(1)
    else:
        if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
            from physure.repl import main as repl_main

            sys.exit(repl_main(sys.argv[1:]))

        parser.print_help()


if __name__ == "__main__":
    main()
