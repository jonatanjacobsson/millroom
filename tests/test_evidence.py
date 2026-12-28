import unittest

from tests.core import Server, server


class Evidence(unittest.TestCase):
    def setUp(self):
        self.server = Server()
        self.addCleanup(self.server.stop)

    def evidence(self, data=None):
        return self.server.api("/api/evidence", data)

    def test_empty_store_invents_nothing(self):
        data = self.evidence()
        self.assertEqual(data["f7"], {})
        self.assertEqual(data["f8"], {})
        self.assertFalse(data["authorizes_machining"])
        self.assertFalse(data["authorizes_cycle_start"])
        self.assertFalse(data["authorizes_usb_load"])
        self.assertIn("Empty fields stay Missing", data["disclaimer"])

    def test_recorded_values_round_trip_and_blank_stays_blank(self):
        saved = self.evidence(
            {
                "page": "f7",
                "values": {
                    "First article and daily preflight · Open F7 on the phone": "phone tunnel",
                    "First article and daily preflight · Match drawing, stock and program": "  ",
                },
            }
        )
        self.assertEqual(
            saved["f7"]["First article and daily preflight · Open F7 on the phone"],
            "phone tunnel",
        )
        self.assertNotIn(
            "First article and daily preflight · Match drawing, stock and program",
            saved["f7"],
        )
        self.evidence(
            {
                "page": "f8",
                "key": "abc · field · 0 · Match drawing, stock and program",
                "value": "plywood 18 mm",
            }
        )
        loaded = self.evidence()
        self.assertEqual(
            loaded["f8"]["abc · field · 0 · Match drawing, stock and program"],
            "plywood 18 mm",
        )
        self.evidence(
            {
                "page": "f8",
                "key": "abc · field · 0 · Match drawing, stock and program",
                "value": "",
            }
        )
        self.assertEqual(self.evidence()["f8"], {})
        self.assertFalse(self.evidence()["authorizes_machining"])

    def test_unknown_page_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "f7 or f8"):
            self.evidence({"page": "f1", "values": {"x": "y"}})

    def test_workshop_serves_evidence_route(self):
        self.assertEqual(server().ask("/api/evidence")[0], 200)
        self.assertEqual(server().ask("/evidence.mjs")[0], 200)
