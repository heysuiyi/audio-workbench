import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import wave

import worker


class WorkerTests(unittest.TestCase):
    def test_languages(self):
        self.assertEqual(worker.language_for(['中文 English 123']), 'zh')
        self.assertEqual(worker.language_for(['English']), 'en')
        with self.assertRaises(worker.Failure):
            worker.language_for(['123?!'])

    def test_character_coverage(self):
        text, owners, uncovered = worker.alignment_input(['Hi, 42!', 'İ? a.'], {'h': 1, 'i': 2, 'a': 3})
        self.assertEqual(text, 'hi a')
        self.assertEqual(owners, [0, 0, None, 1])
        self.assertEqual(uncovered, [True, True])

    def test_real_character_aggregation(self):
        chars = [{'char': 'a', 'start': .1, 'end': .2, 'score': .9}, {'char': ' '}, {'char': 'b', 'start': 1.3, 'end': 1.5, 'score': .8}]
        output = {'segments': [{'chars': chars, 'start': 0, 'end': 99}]}
        result = worker.aggregate(['A!', 'B 2.'], 'a b', [0, None, 1], [False, True], output, 2)
        self.assertEqual([(s['start'], s['end']) for s in result], [(.1, .2), (1.3, 1.5)])
        self.assertEqual([s['partial'] for s in result], [False, True])
        self.assertEqual(result[1]['text'], 'B 2.')

    def test_reject_fallback_and_wrong_characters(self):
        for output in ({'segments': []}, {'segments': [{'chars': []}]}, {'segments': [{'chars': [{'char': 'b'}]}]}, {'segments': [{'chars': [{'char': 'a', 'start': 0, 'end': 1}]}]}):
            with self.assertRaises(worker.Failure):
                worker.aggregate(['a'], 'a', [0], [False], output, 2)

    def test_overlap_is_unaligned_not_trimmed(self):
        chars = [{'char': c, 'start': s, 'end': e, 'score': 1} for c, s, e in [('a', .1, 1), ('b', .5, 1.5), ('c', 2, 3)]]
        result = worker.aggregate(['a', 'b', 'c'], 'abc', [0, 1, 2], [False] * 3, {'segments': [{'chars': chars}]}, 4)
        self.assertEqual([s['start'] for s in result], [None, None, 2])

    def test_nonfinite_and_missing_character_times(self):
        chars = [{'char': 'a', 'start': .1, 'end': .2, 'score': 1}, {'char': 'b', 'start': float('nan'), 'end': 1, 'score': 1}]
        result = worker.aggregate(['ab'], 'ab', [0, 0], [False], {'segments': [{'chars': chars}]}, 2)
        self.assertTrue(result[0]['partial'])
        self.assertEqual(result[0]['end'], .2)

    def test_blank_tail_does_not_extend_sentence(self):
        import torch
        from ctc_alignment import backtrack_emissions
        from whisperx.alignment import get_trellis, merge_repeats
        # Known CTC labels at frames 0 and 4; three real blank-only frames
        # between them must not become the end of sentence A.
        emissions = torch.tensor([[.01, .98, .01], [.98, .01, .01],
                                  [.98, .01, .01], [.98, .01, .01],
                                  [.01, .01, .98]]).log()
        path = backtrack_emissions(get_trellis(emissions, [1, 2]), emissions, [1, 2])
        chars = merge_repeats(path, 'ab')
        self.assertEqual([(c.start, c.end) for c in chars], [(0, 1), (4, 5)])
        self.assertTrue(all(c.score > .97 for c in chars))

    def test_protocol_failure_is_safe_json(self):
        with tempfile.TemporaryDirectory() as home:
            command = [sys.executable, str(Path(worker.__file__)), '--home', home]
            for request, code in [('bad json', 'invalid_input'), (json.dumps({'protocolVersion': 1, 'audioPath': str(Path(home) / 'secret.wav'), 'sentences': ['Hello.']}), 'configuration')]:
                result = subprocess.run(command, input=request, text=True, capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                response = json.loads(result.stdout)
                self.assertEqual(response['error']['code'], code)
                self.assertNotIn(home, result.stdout)

    def test_pcm_widths_stereo_and_resample(self):
        import numpy as np
        with tempfile.TemporaryDirectory() as directory:
            for width in (1, 2, 3, 4):
                path = Path(directory) / f'{width}.wav'
                maximum = (1 << (width * 8 - 1)) - 1
                minimum = -(1 << (width * 8 - 1))
                values = [minimum, maximum] * 80
                raw = bytes(v + 128 for v in values) if width == 1 else b''.join(v.to_bytes(width, 'little', signed=True) for v in values)
                with wave.open(str(path), 'wb') as target:
                    target.setparams((2, width, 8000, 0, 'NONE', 'not compressed'))
                    target.writeframes(raw)
                audio, duration = worker.read_audio(path)
                self.assertEqual(len(audio), 160)
                self.assertEqual(duration, .01)
                self.assertTrue(np.all(np.isfinite(audio)))
                self.assertLess(float(np.max(np.abs(audio))), .01)
            with self.assertRaises(worker.Failure) as caught:
                worker.read_audio(Path(directory) / 'absent.wav')
            self.assertEqual(caught.exception.code, 'invalid_audio')


if __name__ == '__main__':
    unittest.main()
