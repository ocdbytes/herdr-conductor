"""Events inside the application."""

_handlers = {}


def subscribe(event, handler):
    """Calls `handler(payload)` for every later `event`."""
    _handlers.setdefault(event, []).append(handler)


def publish(event, payload):
    """Tells every handler of `event` about `payload`."""
    for handler in _handlers.get(event, []):
        handler(payload)
