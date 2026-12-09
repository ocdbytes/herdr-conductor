"""A cache with a time limit."""

_MISSING = object()


class TtlCache:
    """Keeps a value for `ttl_seconds`, by the time of `clock`."""

    def __init__(self, ttl_seconds, clock):
        self._ttl = ttl_seconds
        self._clock = clock
        self._values = {}

    def set(self, key, value):
        self._values[key] = (self._clock() + self._ttl, value)

    def get(self, key, default=None):
        until, value = self._values.get(key, (0.0, _MISSING))
        if value is _MISSING or self._clock() >= until:
            self._values.pop(key, None)
            return default
        return value
