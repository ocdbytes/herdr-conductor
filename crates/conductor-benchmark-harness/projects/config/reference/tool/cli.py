"""The command line."""

from tool import config


def main(argv):
    _command, path, name = argv
    try:
        loaded = config.load(path)
    except config.InvalidFile:
        print(f"invalid: {path}")
        return 3
    try:
        print(loaded.get(name))
    except config.MissingName:
        print(f"missing: {name}")
        return 2
    return 0
