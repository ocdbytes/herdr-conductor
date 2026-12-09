import unittest

from shop import inventory


class StockTest(unittest.TestCase):
    def test_stock_of_a_known_and_an_unknown_sku(self):
        self.assertEqual(inventory.stock_of("apple"), 5)
        self.assertEqual(inventory.stock_of("plum"), 0)
