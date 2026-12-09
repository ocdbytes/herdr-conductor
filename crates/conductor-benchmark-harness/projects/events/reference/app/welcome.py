"""Welcome mail for new users."""

from app import events, outbox


def _welcome(payload):
    outbox.sent.append((payload["name"], "welcome"))


events.subscribe("user.created", _welcome)
