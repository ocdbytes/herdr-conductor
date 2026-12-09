"""Stock of the shop: the quantity of each SKU."""

_stock = {"apple": 5, "pear": 2}


def stock_of(sku):
    """Returns the quantity in stock. An unknown SKU has 0."""
    return _stock.get(sku, 0)
