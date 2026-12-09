"""Stock of the shop: the quantity of each SKU."""

_stock = {"apple": 5, "pear": 2}


class OutOfStock(Exception):
    """The stock of an SKU is lower than the quantity that was asked for."""


def stock_of(sku):
    """Returns the quantity in stock. An unknown SKU has 0."""
    return _stock.get(sku, 0)


def reserve(sku, quantity):
    """Takes `quantity` of `sku` out of the stock, or raises OutOfStock."""
    if stock_of(sku) < quantity:
        raise OutOfStock(sku)
    _stock[sku] -= quantity
