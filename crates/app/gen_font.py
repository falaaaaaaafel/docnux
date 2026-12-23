"""Build the bundled UI font: Inter (OFL) subset, tabular figures by default, family renamed to 'Docnux UI'."""
import sys, os
from fontTools.ttLib import TTFont
from fontTools import subset
src, out = sys.argv[1], sys.argv[2]
U = [*range(0x20,0x7f), *range(0xa0,0x250), *range(0x370,0x400), *range(0x400,0x530), *range(0x1e00,0x1f00), *range(0x2010,0x2028), *range(0x2030,0x203b), 0x2044,0x20ac,0x20b9,0x2116,0x2122,*range(0x2190,0x2200),0x2212,0x221e,0x2248,0x2260,0x2264,0x2265,0x2026,0x2713,0x2717,0x25cf]
for w in ("Regular","Medium","SemiBold"):
    f = TTFont(f"{src}/Inter-{w}.otf")
    # freeze tnum: swap the default digits for their tabular forms
    m = {}
    g = f["GSUB"].table
    for fr in g.FeatureList.FeatureRecord:
        if fr.FeatureTag == "tnum":
            for i in fr.Feature.LookupListIndex:
                for st in g.LookupList.Lookup[i].SubTable:
                    st = getattr(st, "ExtSubTable", st)
                    m.update(getattr(st, "mapping", {}))
    for t in f["cmap"].tables:
        for c, n in list(t.cmap.items()):
            if chr(c) in "0123456789" and n in m: t.cmap[c] = m[n]
    o = subset.Options(); o.layout_features = ["kern","mark","mkmk","ccmp","locl","calt"]; o.name_IDs = ["*"]; o.notdef_outline = True
    s = subset.Subsetter(o); s.populate(unicodes=U); s.subset(f)
    for n in f["name"].names:
        t = {1: "Docnux UI" + ("" if w == "Regular" else " " + w), 4: f"Docnux UI {w}", 6: f"DocnuxUI-{w}", 16: "Docnux UI", 3: f"DocnuxUI-{w}"}.get(n.nameID)
        if t: n.string = t
    if "CFF " in f:
        c = f["CFF "].cff; c.fontNames[0] = f"DocnuxUI-{w}"; c.topDictIndex[0].FamilyName = "Docnux UI"; c.topDictIndex[0].FullName = f"Docnux UI {w}"
    p = f"{out}/DocnuxUI-{w}.otf"; f.save(p); print(p, os.path.getsize(p)//1024, "KB", len(m))
