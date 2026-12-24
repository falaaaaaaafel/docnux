"""Build the bundled fonts: subsets of Instrument Sans ('Docnux Sans', tabular figures by default) and IBM Plex Mono ('Docnux Mono').

Usage: gen_font.py <dir with InstrumentSans-*.otf> <dir with IBMPlexMono-*.ttf> <out>. Both sources are under the SIL Open Font License."""
import os, sys
from fontTools import subset
from fontTools.ttLib import TTFont

sans, mono, out = sys.argv[1:4]
U = [*range(0x20, 0x7f), *range(0xa0, 0x250), *range(0x370, 0x530), *range(0x1e00, 0x1f00), *range(0x2010, 0x2028), *range(0x2030, 0x203b), 0x2044, 0x20ac, 0x20b9, 0x2116, 0x2122,
     *range(0x2190, 0x2200), 0x2212, 0x221e, 0x2248, 0x2260, 0x2264, 0x2265, 0x2713, 0x2717, 0x25cf]

def tabular(f):
    """Swap the default digits for their tabular forms."""
    m, g = {}, f["GSUB"].table
    for fr in g.FeatureList.FeatureRecord:
        if fr.FeatureTag == "tnum":
            for i in fr.Feature.LookupListIndex:
                for st in g.LookupList.Lookup[i].SubTable: m.update(getattr(getattr(st, "ExtSubTable", st), "mapping", {}))
    for t in f["cmap"].tables:
        for c, n in list(t.cmap.items()):
            if chr(c) in "0123456789" and n in m: t.cmap[c] = m[n]
    return len(m)

for family, src, ext, weights in (("Docnux Sans", f"{sans}/InstrumentSans-", "otf", ("Regular", "Medium", "SemiBold")), ("Docnux Mono", f"{mono}/IBMPlexMono-", "ttf", ("Regular", "Medium"))):
    ps = family.replace(" ", "")
    for w in weights:
        f = TTFont(f"{src}{w}.{ext}")
        n = tabular(f) if family == "Docnux Sans" else 0
        o = subset.Options(); o.layout_features = ["kern", "mark", "mkmk", "ccmp", "locl", "calt"]; o.name_IDs = ["*"]; o.notdef_outline = True
        s = subset.Subsetter(o); s.populate(unicodes=U); s.subset(f)
        for r in f["name"].names:
            t = {1: family + ("" if w == "Regular" else " " + w), 3: f"{ps}-{w}", 4: f"{family} {w}", 6: f"{ps}-{w}", 16: family, 17: w}.get(r.nameID)
            if t: r.string = t
        if "CFF " in f:
            c = f["CFF "].cff; c.fontNames[0] = f"{ps}-{w}"; c.topDictIndex[0].FamilyName = family; c.topDictIndex[0].FullName = f"{family} {w}"
        p = f"{out}/{ps}-{w}.{ext}"; f.save(p)
        miss = [ch for ch in "→↓↑–…“”•é" if ord(ch) not in f.getBestCmap()]
        print(p, os.path.getsize(p) // 1024, "KB,", n, "tabular forms, missing:", miss)
