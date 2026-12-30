"""Started as a folder: `python tool/bgd build`."""
import os
import sys

if not __package__:
    sys.path[0] = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True

from bgd.cli import main  # noqa: E402

main()
