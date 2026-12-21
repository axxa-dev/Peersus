#!/usr/bin/env python3
import contextlib
import hashlib
import importlib.util
import io
import os
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location('play_upload', Path(__file__).with_name('play-upload.py'))
PLAY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PLAY)
TRACKS = ['internal', 'alpha']
THIS, OTHER = b'aab', b'another build'


class GooglePlay:
    """The edits API as far as the upload uses it: changes count only once their edit is committed."""

    def __init__(self, tracks, bundles, uploads=75):
        self.tracks, self.bundles, self.uploads = dict(tracks), dict(bundles), uploads
        self.pending, self.sent, self.commits = {}, 0, 0

    def call(self, token, method, url, body=None, data=None, **_):
        path = url.split('/edits', 1)[1].split('?')[0]
        if method == 'POST' and path == '':
            self.pending = {}
            return {'id': 'e'}
        if path.endswith(':commit'):
            self.tracks.update(self.pending)
            self.commits += 1
            return {}
        if path.endswith('/bundles'):
            if method == 'GET':
                return {'bundles': [{'versionCode': code, 'sha256': hashlib.sha256(content).hexdigest()}
                                    for code, content in self.bundles.items()]}
            self.sent += 1
            self.bundles[self.uploads] = data.read()
            return {'versionCode': self.uploads}
        if '/tracks/' in path:
            track = path.rsplit('/', 1)[1]
            if method == 'PUT':
                self.pending[track] = [int(code) for code in body['releases'][0]['versionCodes']]
                return {}
            codes = self.tracks.get(track, [])
            return {'releases': [{'versionCodes': [str(code) for code in codes]}]} if codes else {}
        if method == 'DELETE':
            return {}
        raise AssertionError((method, url))


class Upload(unittest.TestCase):
    def deploy(self, play, build=75):
        original, PLAY.call = PLAY.call, play.call
        self.addCleanup(setattr, PLAY, 'call', original)
        with tempfile.NamedTemporaryFile(delete=False) as bundle:
            bundle.write(THIS)
        self.addCleanup(os.unlink, bundle.name)
        with contextlib.redirect_stdout(io.StringIO()):
            return PLAY.deploy('token', bundle.name, f'0.1.0-dev.{build}', TRACKS)

    def test_a_new_build_reaches_every_track_and_repeating_it_changes_nothing(self):
        play = GooglePlay({'internal': [74], 'alpha': [74]}, {74: OTHER})
        self.deploy(play)
        self.assertEqual(play.tracks, {'internal': [75], 'alpha': [75]})
        self.deploy(play)
        self.assertEqual((play.sent, play.commits), (1, 1))

    def test_a_bundle_uploaded_by_hand_on_one_track_is_only_assigned_to_the_other(self):
        play = GooglePlay({'internal': [74], 'alpha': [75]}, {75: THIS})
        self.deploy(play)
        self.assertEqual(play.tracks, {'internal': [75], 'alpha': [75]})
        self.assertEqual((play.sent, play.commits), (0, 1))

    def test_another_bundle_of_the_same_number_is_neither_replaced_nor_spread(self):
        play = GooglePlay({'internal': [75], 'alpha': [75]}, {75: OTHER})
        self.deploy(play)
        self.assertEqual((play.sent, play.commits), (0, 0))
        play = GooglePlay({'internal': [74], 'alpha': [75]}, {75: OTHER})
        with self.assertRaises(SystemExit):
            self.deploy(play)
        self.assertEqual((play.sent, play.commits), (0, 0))

    def test_an_older_build_never_replaces_a_newer_one(self):
        play = GooglePlay({'internal': [74], 'alpha': [76]}, {76: OTHER})
        with self.assertRaises(SystemExit):
            self.deploy(play)
        self.assertEqual((play.sent, play.commits), (0, 0))

    def test_a_bundle_of_another_build_is_not_committed(self):
        play = GooglePlay({}, {}, uploads=74)
        with self.assertRaises(SystemExit):
            self.deploy(play)
        self.assertEqual(play.commits, 0)


if __name__ == '__main__':
    unittest.main()
