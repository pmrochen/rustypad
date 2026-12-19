#!/usr/bin/env python3
"""Makes the variable fonts the PDF writer's tests print with (`print/pdf.rs`), so the tests need no
font installed and carry no one else's font: `test-variable.ttf` (TrueType outlines, glyf + gvar)
and `test-variable-cff2.otf` (CFF2), each with a weight axis from 100 to 900, default 400, and two
glyphs: a space and an "l" drawn as a bar whose width is the weight's stroke (40 font units at 100,
100 at 400, 260 at 900, in 1000 per em; 600 wide at every weight, as a monospace font).

Needs fontTools (`pip install fonttools`). Run from anywhere:
    python3 crates/rp-win/src/print/fixtures/make_test_fonts.py
"""
import pathlib

from fontTools.designspaceLib import AxisDescriptor, DesignSpaceDocument, SourceDescriptor
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.varLib import build

HERE = pathlib.Path(__file__).resolve().parent
FAMILY = "rustypad Test Variable"
# weight -> the bar's width
STEMS = {100: 40, 400: 100, 900: 260}
ADVANCE = 600


def bar(pen, stem):
    x0 = 50
    pen.moveTo((x0, 0))
    pen.lineTo((x0 + stem, 0))
    pen.lineTo((x0 + stem, 700))
    pen.lineTo((x0, 700))
    pen.closePath()


def master(weight, cff):
    fb = FontBuilder(1000, isTTF=not cff)
    order = [".notdef", "space", "l"]
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap({0x20: "space", 0x6C: "l"})
    names = {"familyName": FAMILY, "styleName": f"W{weight}", "psName": "RustypadTestVariable-W%d" % weight}
    fb.setupNameTable(names)
    if cff:
        def cs(stem=None):
            p = T2CharStringPen(ADVANCE, None)
            if stem:
                bar(p, stem)
            return p.getCharString()
        fb.setupCFF("RustypadTestVariable", {}, {".notdef": cs(), "space": cs(), "l": cs(STEMS[weight])}, {})
    else:
        glyphs = {}
        for name in order:
            p = TTGlyphPen(None)
            if name == "l":
                bar(p, STEMS[weight])
            glyphs[name] = p.glyph()
        fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics({n: (ADVANCE, 50) for n in order})
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupOS2(usWeightClass=weight, sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
    fb.setupPost(isFixedPitch=1)
    return fb.font


def variable(cff, out):
    ds = DesignSpaceDocument()
    axis = AxisDescriptor()
    axis.tag, axis.name, axis.minimum, axis.default, axis.maximum = "wght", "Weight", 100, 400, 900
    ds.addAxis(axis)
    for w in STEMS:
        src = SourceDescriptor()
        src.font = master(w, cff)
        src.location = {"Weight": w}
        ds.addSource(src)
    # (varLib makes CFF2 from CFF masters)
    font, _, _ = build(ds, exclude=["STAT"])
    font.save(out)
    print(out, ", ".join(sorted(font.keys())))


variable(False, HERE / "test-variable.ttf")
variable(True, HERE / "test-variable-cff2.otf")
