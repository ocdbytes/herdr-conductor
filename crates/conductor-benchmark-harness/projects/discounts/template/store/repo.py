"""Orders in memory."""

_orders = {}


def save(order):
    _orders[order.id] = order


def get(order_id):
    """Returns the order, or raises KeyError."""
    return _orders[order_id]
