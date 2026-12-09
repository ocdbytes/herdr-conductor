"""Prices of orders, in cents."""


def subtotal_cents(order):
    return sum(line.unit_price_cents * line.quantity for line in order.lines)


def total_cents(order):
    return subtotal_cents(order)
