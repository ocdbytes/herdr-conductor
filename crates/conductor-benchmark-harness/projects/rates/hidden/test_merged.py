import sys
import unittest

from fx.rates import RateService


class MergedTest(unittest.TestCase):
    def setUp(self):
        self.now = [0.0]
        self.calls = []
        self.rates = {"EUR": [1.5, 1.6], "GBP": [0.8]}

        def fetch(currency):
            self.calls.append(currency)
            return self.rates[currency].pop(0)

        self.service = RateService(fetch, lambda: self.now[0])

    def test_rate_is_fetched_once_in_sixty_seconds(self):
        self.assertEqual(self.service.rate("EUR"), 1.5)
        self.now[0] = 59.0
        self.assertEqual(self.service.rate("EUR"), 1.5)
        self.assertEqual(self.calls, ["EUR"])

        self.now[0] = 61.0
        self.assertEqual(self.service.rate("EUR"), 1.6)
        self.assertEqual(self.calls, ["EUR", "EUR"])

    def test_each_currency_is_fetched_for_itself(self):
        self.assertEqual(self.service.rate("EUR"), 1.5)
        self.assertEqual(self.service.rate("GBP"), 0.8)
        self.assertEqual(self.calls, ["EUR", "GBP"])

    def test_rates_are_kept_in_the_cache_module(self):
        # The service must not have a cache of its own.
        self.assertIn("fx.cache", sys.modules)
        with open("fx/cache.py") as cache:
            self.assertNotIn("time.time", cache.read())
