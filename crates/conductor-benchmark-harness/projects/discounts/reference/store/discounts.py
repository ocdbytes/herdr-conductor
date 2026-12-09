"""Discount codes."""

APPLIED = "discount_code"


class UnknownCode(Exception):
    """There is no such discount code."""


def _percent(order, code):
    items = sum(line.quantity for line in order.lines)
    if code == "WELCOME10":
        return 10
    if code == "BULK5":
        return 5 if items >= 10 else 0
    raise UnknownCode(code)


def apply(order, code):
    """Keeps `code` with the order, or raises UnknownCode."""
    _percent(order, code)
    order.extra[APPLIED] = code


def discount_cents(order, subtotal_cents):
    code = order.extra.get(APPLIED)
    if code is None:
        return 0
    return subtotal_cents - subtotal_cents * (100 - _percent(order, code)) // 100
