import unittest

from store import api, repo
from store.models import Line, Order


def order(order_id, quantity, unit_price_cents=100):
    repo.save(Order(order_id, [Line("pen", unit_price_cents, quantity)]))


class MergedTest(unittest.TestCase):
    def test_code_is_applied_and_the_order_keeps_it(self):
        order("o1", 4, 250)

        self.assertEqual(
            api.apply_code("o1", "WELCOME10"), (200, {"id": "o1", "total_cents": 900})
        )
        self.assertEqual(api.get_order("o1"), (200, {"id": "o1", "total_cents": 900}))

    def test_code_that_does_not_exist_is_refused_and_changes_nothing(self):
        order("o2", 4, 250)

        status, body = api.apply_code("o2", "NOPE")

        self.assertEqual(status, 422)
        self.assertEqual(body["error"]["code"], "invalid_code")
        self.assertEqual(api.get_order("o2"), (200, {"id": "o2", "total_cents": 1000}))

    def test_order_that_does_not_exist(self):
        status, body = api.apply_code("missing", "WELCOME10")

        self.assertEqual(status, 404)
        self.assertEqual(body["error"]["code"], "not_found")

    def test_bulk_code_counts_only_from_ten_items(self):
        order("o3", 10)
        order("o4", 9)

        self.assertEqual(api.apply_code("o3", "BULK5")[1]["total_cents"], 950)
        self.assertEqual(api.apply_code("o4", "BULK5")[1]["total_cents"], 900)
