import unittest
from io import BytesIO
from zipfile import ZipFile

from idr_replay import replay


def sample(decoded=4):
    data = BytesIO()
    with ZipFile(data, 'w') as archive:
        archive.writestr('windows.csv', 'run,window,from_s,to_s,decoded,gaps_over100\n'
                         'a1,cap,0,4,6,3\n'
                         f'a1,late,1,4,{decoded},4\n'
                         'b1,late,0,1,2,1\n')
        archive.writestr('traces/a1.csv', 'FRAME,0,5,10,100,J\n'
                         'FRAME,1000000,1100000,1200000,123,P\n'
                         'REPORT,1300000\n'
                         'FRAME,1200000,1299000,1300000,123,P\n'
                         'FRAME,1300000,1798000,1800000,123,P\n'
                         'FRAME,1810000,2800000,2800001,456,I\n'
                         'FRAME,3000000,3900000,4000000,100,P\n')
        archive.writestr('traces/b1.csv', 'FRAME,0,0,0,60,I\n'
                         'FRAME,10000,80000,90000,60,P\n')
    return data


class TestReplay(unittest.TestCase):
    def test_boundaries_are_separate_and_runs_are_not_joined(self):
        result = replay(sample())
        self.assertEqual((2, 4), (result['runs'], result['intervals']))
        self.assertEqual(3, result['boundary_over100'])
        self.assertEqual(5, result['over100_with_boundaries'])
        self.assertEqual({'a1': 1000.001, 'b1': 90.0}, result['worst_gap_ms_by_run'])
        self.assertEqual(2, result['over_ms'][100]['count'])
        self.assertEqual(1, result['over_ms'][500]['runs'])
        self.assertIsNone(replay(sample(), 'b1')['over_ms'][500]['median_gap_ms'])

    def test_strict_threshold_and_later_frame_timing(self):
        over = replay(sample(), 'A1')['over_ms']
        self.assertEqual(1, over[200]['P'])
        self.assertEqual(1, over[500]['count'])
        self.assertEqual(1, over[1000]['I'])
        self.assertEqual(990, over[1000]['median_sent_to_received_ms'])
        self.assertEqual(0.001, over[1000]['median_received_to_decoded_ms'])

    def test_missing_or_incomplete_window(self):
        with self.assertRaises(ValueError):
            replay(sample(), 'x12')
        with self.assertRaises(ValueError):
            replay(sample(decoded=5))


if __name__ == '__main__':
    unittest.main()
