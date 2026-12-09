"""Invoices. A line is (description, unit price in cents, quantity)."""

from billing.money import Money


def invoice_total(lines, currency):
    total = Money(0, currency)
    for _description, unit_price_cents, quantity in lines:
        total = total + Money(unit_price_cents * quantity, currency)
    return total
