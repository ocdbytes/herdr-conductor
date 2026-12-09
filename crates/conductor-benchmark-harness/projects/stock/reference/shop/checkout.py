"""Checkout of a cart. A cart is a list of (sku, quantity) pairs."""

from shop import inventory


class CheckoutError(Exception):
    """A line of the cart cannot be reserved."""


def checkout(cart):
    sold = 0
    for sku, quantity in cart:
        try:
            inventory.reserve(sku, quantity)
        except inventory.OutOfStock as error:
            raise CheckoutError(sku) from error
        sold += quantity
    return sold
