#!/usr/bin/env python3
"""Check tracked Markdown: every relative link and heading anchor resolves, and no file holds a merge-conflict marker.

    python3 toolchain/check_docs.py

Links to the web are not fetched. Vendored files and the dated records under archive/eras/ are checked for links to files, not for anchors."""
import re, subprocess, sys
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[1]
LINK = re.compile(r'(?<!\\)\]\(<?([^)\s>]+)>?(?:\s+"[^"]*")?\)')
FENCE = re.compile(r'^\s*(```|~~~)')


def prose(text):
    """The lines outside code fences, with inline code removed."""
    fenced = False
    for n, line in enumerate(text.split('\n'), 1):
        if FENCE.match(line):
            fenced = not fenced
        elif not fenced:
            yield n, re.sub(r'(`+)(?:(?!\1).)+?\1', '', line)


def anchors(path, cache={}):
    if path not in cache:
        found, seen, fenced = set(), {}, False
        for line in path.read_text(errors='replace').split('\n'):
            if FENCE.match(line):
                fenced = not fenced
            found.update(re.findall(r'<a (?:id|name)="([^"]+)"', line))
            m = None if fenced else re.match(r'#{1,6}\s+(.*?)\s*#*$', line)
            if m:
                title = re.sub(r'!?\[([^\]]*)\]\([^)]*\)', r'\1', m.group(1))
                slug = re.sub(r'[^\w\- ]', '', title.lower()).replace(' ', '-')
                k = seen.get(slug, 0); seen[slug] = k + 1
                found.add(f'{slug}-{k}' if k else slug)
        cache[path] = found
    return cache[path]


def main():
    out = subprocess.run(['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard', '*.md'], cwd=ROOT, capture_output=True, text=True, check=True).stdout
    files, bad = [f for f in out.split('\0') if f and '/vendor/' not in f and (ROOT / f).is_file()], []
    for f in files:
        text = (ROOT / f).read_text(errors='replace')
        for n, line in enumerate(text.split('\n'), 1):
            if re.match(r'(<{7}|>{7}) ', line):
                bad.append(f'{f}:{n}: merge-conflict marker')
        for n, line in prose(text):
            for url in LINK.findall(line):
                if re.match(r'[a-z][a-z0-9+.-]*:', url):
                    continue
                path, _, frag = unquote(url).partition('#')
                target = (ROOT / f).parent / path if path else ROOT / f
                if not target.exists():
                    bad.append(f'{f}:{n}: no such file: {url}')
                elif frag and target.suffix == '.md' and not f.startswith('archive/eras/') and frag not in anchors(target.resolve()):
                    bad.append(f'{f}:{n}: no such heading: {url}')
    print('\n'.join(bad))
    print(f'{len(files)} Markdown files, {len(bad)} problems')
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
