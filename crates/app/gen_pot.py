#!/usr/bin/env python3
"""Extract @tr("...") strings from ui/*.slint into lang/cleanmylinux.pot. Plain strings only (no context/plural)."""
import re, glob
seen = {}
for f in sorted(glob.glob("ui/*.slint")):
    for m in re.finditer(r'@tr\(\s*"((?:[^"\\]|\\.)*)"', open(f).read()):
        seen.setdefault(m.group(1), f)
out = ['msgid ""', 'msgstr ""', '"Content-Type: text/plain; charset=UTF-8\\n"', '']
for k, f in seen.items():
    out += [f'#: {f}', f'msgid "{k}"', 'msgstr ""', '']
open("lang/cleanmylinux.pot", "w").write("\n".join(out))
print(len(seen), "strings")
