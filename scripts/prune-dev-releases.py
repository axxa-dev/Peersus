#!/usr/bin/env python3
"""Remove the development releases, and their tags, that a newer published development release has replaced.

Usage: prune-dev-releases.py OWNER/NAME v<version>-dev.<build> [--dry-run]

Only the dev channel: releases of `pre` and `stable`, drafts and every other tag are never touched. Nothing is removed
unless the release named is itself published. It may be repeated.
"""
import json
import os
import re
import subprocess
import sys

TAG = re.compile(r'v[0-9]+\.[0-9]+\.[0-9]+-dev\.([1-9][0-9]*)')


def github(repository, path, *options):
    done = subprocess.run(['gh', 'api', f'repos/{repository}/{path}', *options], capture_output=True, text=True)
    if done.returncode:
        raise OSError(done.stderr.strip()[:300] or f'gh api failed on {path}')
    return done.stdout


def everything(repository, path):
    """Every page, read before anything is removed."""
    return [item for page in json.loads(github(repository, path, '--paginate', '--slurp')) for item in page]


def prune(repository, tag, dry_run, report):
    build = int(TAG.fullmatch(tag)[1])

    def replaced(name):
        match = TAG.fullmatch(name)
        return bool(match) and int(match[1]) < build

    releases = everything(repository, 'releases?per_page=100')
    if [release['draft'] for release in releases if release['tag_name'] == tag] != [False]:
        raise ValueError(f'{tag} is not one published release: nothing removed')
    drafts = {release['tag_name'] for release in releases if release['draft']}
    old = {release['tag_name']: release['id'] for release in releases
           if not release['draft'] and release['prerelease'] and replaced(release['tag_name'])}
    kept = {release['tag_name'] for release in releases} - set(old) | drafts
    tags = {item['ref'].removeprefix('refs/tags/')
            for item in everything(repository, 'git/matching-refs/tags/v?per_page=100')}
    # A tag whose release was removed by hand goes too.
    names = sorted((name for name in set(old) | tags if replaced(name) and name not in kept),
                   key=lambda name: int(TAG.fullmatch(name)[1]))
    if not names:
        report('No older development release to remove.')
    failed = False
    for name in names:
        if dry_run:
            report(f'Would remove `{name}`')
            continue
        try:
            if name in old:
                github(repository, f'releases/{old[name]}', '--method', 'DELETE')
            if name in tags:
                github(repository, f'git/refs/tags/{name}', '--method', 'DELETE')
            report(f'Removed `{name}`')
        except OSError as error:
            report(f'Could not remove `{name}`: {error}')
            failed = True
    return int(failed)


def main(arguments):
    dry_run = '--dry-run' in arguments
    names = [argument for argument in arguments if argument != '--dry-run']
    if len(names) != 2 or not TAG.fullmatch(names[1]):
        sys.exit(__doc__)
    summary = os.environ.get('GITHUB_STEP_SUMMARY')

    def report(line):
        print(line, flush=True)
        if summary:
            with open(summary, 'a', encoding='utf-8') as file:
                file.write(f'- {line}\n')

    try:
        return prune(*names, dry_run, report)
    except (OSError, ValueError) as error:
        sys.exit(f'Development releases not cleaned: {error}')


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
