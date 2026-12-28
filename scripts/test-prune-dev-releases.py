#!/usr/bin/env python3
import importlib.util
import json
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location('prune', Path(__file__).with_name('prune-dev-releases.py'))
PRUNE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PRUNE)


def release(number, tag, draft=False, prerelease=True):
    return {'id': number, 'tag_name': tag, 'draft': draft, 'prerelease': prerelease}


class GitHub:
    def __init__(self, releases, tags, refuses=()):
        self.releases, self.tags, self.refuses, self.removed = releases, tags, refuses, []

    def call(self, repository, path, *options):
        if 'DELETE' in options:
            if path in self.refuses:
                raise OSError('refused')
            self.removed.append(path)
            return ''
        if path.startswith('releases?'):
            # Two pages: what is on the second one counts as well.
            return json.dumps([self.releases[:1], self.releases[1:]])
        return json.dumps([[{'ref': f'refs/tags/{tag}'} for tag in self.tags]])


class Prune(unittest.TestCase):
    def prune(self, github, tag='v0.1.0-dev.75', dry_run=False):
        original, PRUNE.github = PRUNE.github, github.call
        self.addCleanup(setattr, PRUNE, 'github', original)
        self.said = []
        return PRUNE.prune('o/n', tag, dry_run, self.said.append)

    def test_only_older_development_releases_go_each_with_its_tag(self):
        names = ['v0.1.0-dev.75', 'v0.1.0-dev.9', 'v0.1.0-pre.70', 'v0.1.0-stable.60', 'v0.1.0-dev.76',
                 'extension/volume/v0.1.0']
        github = GitHub([release(number, name) for number, name in enumerate(names)], names)
        self.assertEqual(self.prune(github), 0)
        self.assertEqual(github.removed, ['releases/1', 'git/refs/tags/v0.1.0-dev.9'])

    def test_a_tag_left_without_its_release_goes_and_one_a_draft_uses_stays(self):
        github = GitHub([release(1, 'v0.1.0-dev.75'), release(2, 'v0.1.0-dev.72', draft=True)],
                        ['v0.1.0-dev.71', 'v0.1.0-dev.72', 'v0.1.0-dev.75'])
        self.prune(github)
        self.assertEqual(github.removed, ['git/refs/tags/v0.1.0-dev.71'])

    def test_nothing_goes_until_the_replacement_is_published(self):
        for replacement in ([], [release(1, 'v0.1.0-dev.75', draft=True)]):
            github = GitHub(replacement + [release(2, 'v0.1.0-dev.74')], ['v0.1.0-dev.74'])
            with self.assertRaises(ValueError):
                self.prune(github)
            self.assertEqual(github.removed, [])

    def test_a_rehearsal_removes_nothing(self):
        github = GitHub([release(1, 'v0.1.0-dev.75'), release(2, 'v0.1.0-dev.74')], ['v0.1.0-dev.74'])
        self.prune(github, dry_run=True)
        self.assertEqual((github.removed, self.said), ([], ['Would remove `v0.1.0-dev.74`']))

    def test_one_that_cannot_be_removed_fails_the_step_and_not_the_others(self):
        github = GitHub([release(number, f'v0.1.0-dev.{number}') for number in (73, 74, 75)],
                        ['v0.1.0-dev.73', 'v0.1.0-dev.74'], refuses=['releases/73'])
        self.assertEqual(self.prune(github), 1)
        self.assertEqual(github.removed, ['releases/74', 'git/refs/tags/v0.1.0-dev.74'])


if __name__ == '__main__':
    unittest.main()
