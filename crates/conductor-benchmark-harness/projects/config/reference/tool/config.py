"""Configuration files."""

import json


class InvalidFile(Exception):
    """The file is not valid JSON, or has a version that is not known."""


class MissingName(KeyError):
    """The configuration has no value with this dotted name."""


class Config:
    def __init__(self, values):
        self._values = values

    def get(self, name):
        value = self._values
        for part in name.split("."):
            if not isinstance(value, dict) or part not in value:
                raise MissingName(name)
            value = value[part]
        return value


def load(path):
    """Returns the Config of the file at `path`, or raises InvalidFile."""
    try:
        with open(path) as file:
            data = json.load(file)
    except (OSError, ValueError) as error:
        raise InvalidFile(path) from error
    if not isinstance(data, dict):
        raise InvalidFile(path)
    if data.get("version") == 1:
        data = {
            "version": 2,
            "server": {"port": data.get("port"), "host": data.get("host")},
            "debug": False,
        }
    if data.get("version") != 2:
        raise InvalidFile(path)
    return Config(data)
