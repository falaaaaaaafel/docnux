#!/usr/bin/env python3
"""Extract @tr("...") strings, plurals included, from ui/*.slint into lang/docnux.pot, and report what each .po is missing.

Run from crates/app."""
import glob, re

STR = r'"((?:[^"\\]|\\.)*)"'
seen = {}
for f in sorted(glob.glob("ui/*.slint")):
    for m in re.finditer(rf"@tr\(\s*{STR}(?:\s*\|\s*{STR})?", open(f).read()):
        plural, where = seen.get(m[1], (None, f))
        seen[m[1]] = (plural or m[2], where)
out = ['msgid ""', 'msgstr ""', '"Content-Type: text/plain; charset=UTF-8\\n"', '"Plural-Forms: nplurals=2; plural=(n != 1);\\n"', ""]
for key, (plural, f) in seen.items():
    out += [f"#: {f}", f'msgid "{key}"']
    out += [f'msgid_plural "{plural}"', 'msgstr[0] ""', 'msgstr[1] ""', ""] if plural else ['msgstr ""', ""]
open("lang/docnux.pot", "w").write("\n".join(out))
print(len(seen), "strings")

for po in sorted(glob.glob("lang/*/LC_MESSAGES/*.po")):
    have = {m[1] for m in re.finditer(rf'^msgid {STR}\n(?:msgid_plural .*\n)?msgstr(?:\[0\])? "(?!")', open(po).read(), re.M)}
    print(po, "missing:", [k for k in seen if k not in have], "unused:", sorted(have - seen.keys()))
