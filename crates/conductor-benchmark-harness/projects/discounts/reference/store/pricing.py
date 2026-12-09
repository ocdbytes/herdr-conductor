"""Prices of orders, in cents."""

from store import discounts


def subtotal_cents(order):
    return sum(line.unit_price_cents * line.quantity for line in order.lines)


def total_cents(order):
    subtotal = subtotal_cents(order)
    return subtotal - discounts.discount_cents(order, subtotal)
