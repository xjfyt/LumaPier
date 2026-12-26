import unittest
from io import BytesIO
from unittest.mock import patch

from office_stats import read, summarize, worst_second


def frame(t, *, phase=2, value=1, route=1, width=1920, scene=1):
    return [(t - 2, 0, 50_000, route), (t - 1, 1),
            (t, 2, width, 1080, scene, phase, value)]


class TestOffice(unittest.TestCase):
    def test_common_window_and_strict_gap_threshold(self):
        rows = (frame(1_999_000) + frame(2_100_000) + frame(2_150_000, value=0)
                + frame(2_200_000) + frame(21_966_000)
                + frame(22_000_000, phase=3, value=632))
        result, = summarize(rows)
        self.assertEqual(('ok', 'Lan'), (result['status'], result['path']))
        self.assertEqual(0.2, result['prepaint_fps'])
        self.assertEqual(0.15, result['advancing_fps'])
        self.assertEqual(31.6, result['source_raf_hz'])
        self.assertEqual(1, result['over100'])
        self.assertEqual(1, result['nonadvancing'])
        self.assertEqual(-1, result['first_offset_ms'])
        self.assertEqual(0.1, result['payload_mbps'])

    def test_worst_second_can_cross_fixed_bins(self):
        times = [110_000, 201_000, 390_000, 1_500_000, 1_760_000]
        self.assertEqual((0, 390.001), worst_second(times, 0, 2_000_000))
        self.assertEqual((1, 0.0), worst_second([0, 1_000_000], 0, 2_000_000))

    def test_interference(self):
        rows = (frame(2_000_000) + frame(3_000_000, scene=0, phase=0, value=0)
                + frame(8_000_000, value=-1, route=0)
                + frame(21_920_000, width=960) + frame(22_000_000, phase=3, value=631))
        result, = summarize(rows)
        self.assertEqual({'route-change', 'resized', 'unreadable', 'backwards'},
                         set(result['status'].split('+')))
        self.assertEqual(1, result['backwards'])
        self.assertEqual(1, result['unreadable'])

    def test_restart_needs_a_new_phase(self):
        rows = (frame(1_000_000) + frame(3_000_000, phase=1, value=0)
                + frame(6_000_000) + frame(25_900_000)
                + frame(26_000_000, phase=3, value=605))
        interrupted, second = summarize(rows)
        self.assertEqual('incomplete', interrupted['status'])
        self.assertEqual('ok', second['status'])
        self.assertEqual(0.1, second['advancing_fps'])

    def test_writer_rows_and_interleaving(self):
        data = (b'1,0,3600,2\n4,2,1920,1080,2,2,1\n3,1\n'
                b'59900005,2,1920,1080,2,2,1\n60000000,2,1920,1080,2,3,1914\n')
        with patch('pathlib.Path.open', return_value=BytesIO(data)):
            rows = read('test.csv')
        self.assertEqual(rows[1], (3, 1))
        run, = summarize(rows)
        self.assertEqual((run['path'], run['seconds']), ('Tailnet', 60))
        self.assertEqual(run['source_raf_hz'], 31.9)

    def test_invalid_or_overflowing_trace_is_rejected(self):
        for data in (b'0,3', b'0,1,42', b'0,2,960,540,1,2,64', b'0,0,100,4', b'other'):
            with patch('pathlib.Path.open', return_value=BytesIO(data)):
                with self.assertRaises(ValueError):
                    read('test.csv')


if __name__ == '__main__':
    unittest.main()
