import unittest

import app.welcome  # noqa: F401  (the import makes it react)
from app import outbox, users


class MergedTest(unittest.TestCase):
    def test_new_user_gets_a_welcome_mail(self):
        del outbox.sent[:]

        users.create_user("ann")

        self.assertEqual(outbox.sent, [("ann", "welcome")])
        self.assertIn("ann", users.all_users())
