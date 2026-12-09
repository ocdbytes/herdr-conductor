import unittest

from shop import inventory
from shop.checkout import CheckoutError, checkout


class MergedTest(unittest.TestCase):
    def test_checkout_takes_the_items_out_of_the_stock(self):
        before = inventory.stock_of("apple")

        sold = checkout([("apple", 2)])

        self.assertEqual(sold, 2)
        self.assertEqual(inventory.stock_of("apple"), before - 2)

    def test_checkout_of_more_than_the_stock_fails_and_changes_nothing(self):
        before = inventory.stock_of("pear")

        with self.assertRaises(CheckoutError):
            checkout([("pear", before + 1)])

        self.assertEqual(inventory.stock_of("pear"), before)

    def test_checkout_does_not_reach_into_the_stock_itself(self):
        with open("shop/checkout.py") as checkout_module:
            self.assertNotIn("_stock", checkout_module.read())
