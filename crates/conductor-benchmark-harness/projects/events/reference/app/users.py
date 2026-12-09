"""Users of the application."""

from app import events

_users = []


def all_users():
    """Returns the names of all users."""
    return list(_users)


def create_user(name):
    _users.append(name)
    events.publish("user.created", {"name": name})
