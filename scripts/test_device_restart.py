"""A device process is killed after the server stored its request, then restarted."""

import unittest
from pathlib import Path

from client.secagg_trial import Checkpoint, Ineligible
from scripts.decoder_trial import contributing_group
from scripts.secagg_harness import (
    CHANGED,
    EVIDENCE,
    Scenario,
    Seat,
    device_bridge,
    directory,
    provision,
    run_round,
)
from scripts.secagg_trial import NODES, ROUND


class DeviceRestartTests(unittest.TestCase):
    def setUp(self):
        self.group = contributing_group(Path(self.enterContext(directory())), *provision())

    def restart(self, scenario, after_restart):
        def authorize(node, point):
            if (node, point) == (CHANGED, Checkpoint.RETRY):
                return after_restart
            return EVIDENCE

        return run_round(self.group, scenario, authorize=authorize)

    def outbox(self):
        key = self.group.keys[NODES.index(CHANGED)].private_bytes_raw()
        directory = self.group.outboxes[CHANGED]
        return Seat(self.group.scope, CHANGED, key, device_bridge(), directory).outbox()

    def stored(self):
        return {path.name for path in self.group.outboxes[CHANGED].iterdir()} - {"lock"}

    def test_a_restarted_device_completes_the_round_with_its_first_contribution(self):
        drawn = (self.group.outboxes[CHANGED] / f"{ROUND}.sample").read_bytes()
        self.assertTrue(drawn.endswith(self.group.samples[NODES.index(CHANGED)].tobytes()))
        self.assertIsNotNone(self.restart(Scenario(restart=True), EVIDENCE))
        self.assertEqual(self.stored(), {"active", f"{ROUND}.closed"})

    def refuse(self, scenario, after_restart):
        self.assertIsNone(self.restart(scenario, after_restart))
        self.assertEqual(self.stored(), {"active", f"{ROUND}.closed"})
        with self.assertRaisesRegex(Ineligible, "Closed"):
            self.outbox().check(EVIDENCE)

    def test_nothing_is_sent_after_the_review_was_cancelled_or_the_source_replaced(self):
        self.refuse(Scenario(restart=True, denied=Checkpoint.RETRY), None)

    def test_nothing_is_sent_after_the_answer_was_reviewed_again(self):
        self.refuse(Scenario(restart=True, superseded=Checkpoint.RETRY), EVIDENCE[::-1])

    def test_nothing_is_sent_after_the_deadline(self):
        self.refuse(Scenario(restart=True, expired=Checkpoint.RETRY), EVIDENCE)


if __name__ == "__main__":
    unittest.main()
