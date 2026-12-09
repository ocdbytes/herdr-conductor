import unittest

from billing.invoice import invoice_total


class MergedTest(unittest.TestCase):
    def test_total_of_two_lines(self):
        total = invoice_total([("paper", 1050, 2), ("pen", 199, 1)], "EUR")

        self.assertEqual(str(total), "22.99 EUR")

    def test_total_of_no_lines_is_zero(self):
        self.assertEqual(str(invoice_total([], "EUR")), "0.00 EUR")

    def test_total_is_of_the_type_of_the_money_module(self):
        total = invoice_total([("paper", 1050, 2)], "EUR")

        self.assertEqual(type(total).__module__, "billing.money")
