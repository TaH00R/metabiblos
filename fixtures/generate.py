#!/usr/bin/env python3
"""Regenerates every binary fixture. Self-authored content, CC0-1.0. Standard library only."""
import struct, warnings, zipfile, zlib
from pathlib import Path

HERE = Path(__file__).parent
DATE = (2024, 1, 1, 0, 0, 0)


def png(w, h, rgb, claim=None):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    cw, ch = claim or (w, h)
    rows = b"".join(b"\0" + bytes(rgb) * w for _ in range(h))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", cw, ch, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


def epub(name, files, extra=None):
    with warnings.catch_warnings(), zipfile.ZipFile(HERE / name, "w") as z:
        warnings.simplefilter("ignore")
        def add(path, data, method=zipfile.ZIP_DEFLATED, attr=None):
            info = zipfile.ZipInfo(path, DATE)
            info.compress_type = method
            if attr:
                info.external_attr, info.create_system = attr, 3
            z.writestr(info, data)
        add("mimetype", "application/epub+zip", zipfile.ZIP_STORED)
        for path, data in files.items():
            add(path, data)
        for item in extra or []:
            add(*item)


CONTAINER = """<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OEBPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"""


def opf(title, items, spine):
    manifest = "".join(f'<item id="{i}" href="{h}" media-type="{m}"{p}/>' for i, h, m, p in items)
    refs = "".join(f'<itemref idref="{s}"/>' for s in spine)
    return f"""<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:fixture</dc:identifier>
<dc:title>{title}</dc:title><dc:creator>Metabiblos Contributors</dc:creator><dc:language>en</dc:language>
<dc:rights>CC0-1.0</dc:rights></metadata><manifest>{manifest}</manifest><spine>{refs}</spine></package>"""


def xhtml(body, head="<title/>"):
    return f"""<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"
xmlns:epub="http://www.idpf.org/2007/ops"><head>{head}</head><body>{body}</body></html>"""


X = "application/xhtml+xml"
ONE = xhtml("""<section><h1 id="top">The Harbour</h1>
<p>The harbour lay <em>quiet</em> beneath a <strong>copper</strong> sky; caf\u00e9 lamps glowed.<a epub:type="noteref" href="#n1">1</a></p>
<p>Water is H<sub>2</sub>O and area is m<sup>2</sup>.</p>
<ul><li>rope</li><li>lantern<ol start="3"><li>wick</li></ol></li></ul>
<figure><img src="../images/boat.png" alt="A small orange boat"/><figcaption>The ferry at dusk</figcaption></figure>
<p>Continue to <a href="two.xhtml#tide">the tide tables</a> or <a href="https://example.org/">a website</a>.</p>
<aside epub:type="footnote" id="n1"><p>Lamps were lit at six. <a href="#top" role="doc-backlink">\u21a9</a></p></aside></section>""")
TWO = xhtml("""<h1>The Tide</h1><p>Numbers keep their own time.</p><h2 id="tide">Tables</h2>
<table><caption>Heights</caption><tr><th>Hour</th><th>Metres</th></tr><tr><td>06</td><td>1.4</td></tr><tr><td>12</td><td>3.9</td></tr></table>
<blockquote><p>All tides turn.</p></blockquote><pre><code class="language-python">def tide(h):
    return h * 2</code></pre><hr/><p>\u7d42\u308f\u308a \u2014 the end.</p>""")
NAV = xhtml("""<nav epub:type="toc"><ol><li><a href="text/one.xhtml">The Harbour</a></li>
<li><a href="text/two.xhtml">The Tide</a></li></ol></nav>""")
ITEMS = [("nav", "nav.xhtml", X, ' properties="nav"'), ("one", "text/one.xhtml", X, ""), ("two", "text/two.xhtml", X, ""),
         ("boat", "images/boat.png", "image/png", ""), ("css", "style.css", "text/css", "")]


def base(one=ONE, two=TWO):
    return {"META-INF/container.xml": CONTAINER, "OEBPS/book.opf": opf("Harbour &amp; Tide", ITEMS, ["nav", "one", "two"]),
            "OEBPS/nav.xhtml": NAV, "OEBPS/text/one.xhtml": one, "OEBPS/text/two.xhtml": two,
            "OEBPS/images/boat.png": png(48, 32, (217, 119, 66)), "OEBPS/style.css": "p{color:red}"}


epub("sample.epub", base())
epub("bad-traversal.epub", base(), [("../../evil.txt", "x")])
epub("bad-duplicate.epub", base(), [("OEBPS/text/one.xhtml", "shadow")])
epub("bad-symlink.epub", base(), [("OEBPS/link", "/etc/passwd", zipfile.ZIP_STORED, 0o120777 << 16)])
epub("bad-bomb.epub", base(), [(f"OEBPS/zeros{i}", b"\0" * (64 << 20)) for i in range(4)])
epub("bad-drm.epub", {**base(), "META-INF/encryption.xml": """<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<EncryptedData xmlns="http://www.w3.org/2001/04/xmlenc#"><EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes256-cbc"/>
</EncryptedData></encryption>"""})
epub("bad-missing-chapter.epub", {k: v for k, v in base().items() if not k.endswith("two.xhtml")})
epub("hostile.epub", {**base(xhtml("""<h1 onclick="alert(1)">Hostile &lt;script&gt;</h1><script>window.pwned=1</script>
<p>Safe text &lt;/script&gt;&lt;img src=x onerror=window.pwned=1&gt;</p><img src="x" onerror="window.pwned=1"/>
<p><a href="javascript:window.pwned=1">bad link</a> <a href="file:///etc/passwd">file</a></p>
<iframe src="https://example.org/"></iframe><svg><script>window.pwned=1</script></svg>
<img src="https://example.org/track.png" alt="tracker"/><img src="../images/huge.png" alt="huge"/>""")),
    "OEBPS/images/huge.png": png(1, 1, (0, 0, 0), claim=(60000, 60000)),
    "OEBPS/book.opf": '<!DOCTYPE package [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>' + opf(
        "&lt;/title&gt;&lt;script&gt;window.pwned=1&lt;/script&gt; &xxe;", ITEMS, ["one", "two"])})
(HERE / "bad-truncated.epub").write_bytes((HERE / "sample.epub").read_bytes()[:900])


def pdf(name, pages, info="", trailer="", outline=()):
    """pages: list of (content, has_image). outline: list of (title, page index, children)."""
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>", b"", b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths [" +
            b" ".join(str(w).encode() for w in WIDTHS) + b"] >>", f"<< {info} >>".encode(),
            b"<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /BitsPerComponent 8 /ColorSpace /DeviceGray /Length 4 >>\nstream\n\x00\xff\xff\x00\nendstream"]
    kids = []
    for content, image in pages:
        data = content.encode("cp1252")
        objs.append(b"<< /Length %d >>\nstream\n" % len(data) + data + b"\nendstream")
        res = "/Font << /F1 3 0 R >>" + (" /XObject << /Im 5 0 R >>" if image else "")
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << {res} >> /Contents {len(objs)} 0 R >>".encode())
        kids.append(f"{len(objs)} 0 R")
    if outline:
        def entries(items, parent):
            first = len(objs) + 1
            objs.extend([b""] * len(items))
            for i, (title, target, children) in enumerate(items):
                me = first + i
                links = (f" /Prev {me - 1} 0 R" if i else "") + (f" /Next {me + 1} 0 R" if i + 1 < len(items) else "")
                if children:
                    a, b = entries(children, me)
                    links += f" /First {a} 0 R /Last {b} 0 R /Count {len(children)}"
                objs[me - 1] = f"<< /Title ({title}) /Parent {parent} 0 R /Dest [{kids[target]} /Fit]{links} >>".encode()
            return first, first + len(items) - 1
        objs.append(b"")
        root = len(objs)
        a, b = entries(outline, root)
        objs[root - 1] = f"<< /Type /Outlines /First {a} 0 R /Last {b} 0 R /Count {len(outline)} >>".encode()
        objs[0] = f"<< /Type /Catalog /Pages 2 0 R /Outlines {root} 0 R >>".encode()
    objs[1] = f"<< /Type /Pages /Kids [{' '.join(kids)}] /Count {len(kids)} >>".encode()
    out, offsets = b"%PDF-1.4\n", []
    for i, obj in enumerate(objs, 1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % i + obj + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1) + b"".join(b"%010d 00000 n \n" % o for o in offsets)
    out += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R /Info 4 0 R {trailer} >>\nstartxref\n{xref}\n%%EOF\n".encode()
    (HERE / name).write_bytes(out)


# Helvetica advance widths for ASCII 32-126.
WIDTHS = [278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278] + [556] * 10 + [
    278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778,
    722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222,
    222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584]


def text(x, y, size, s):
    s = s.replace("\\", r"\\").replace("(", r"\(").replace(")", r"\)")
    return f"BT /F1 {size} Tf {x} {y} Td ({s}) Tj ET\n"


def page(number, items):
    out = text(72, 760, 9, "Field Notes on Lighthouses") + text(300, 30, 9, str(number))
    y = 700
    for size, lines in items:
        for line in lines:
            out += text(72, y, size, line)
            y -= size * 1.3
        y -= size * 0.9
    return out


IMG = "q 400 0 0 500 100 150 cm /Im Do Q\n"
P1 = page(1, [(20, ["The First Light"]), (11, ["A lighthouse is a promise made in stone. The keepers wrote every",
     "evening in a ledger, and each entry records the weather, the recon-", "struction of the lamp and the ships that passed."]),
     (11, ["Second paragraph (with parentheses) stands alone."]), (14, ["Lamp Oil"]), (11, ["Oil was measured twice a day and the total was carried over to the"])])
P2 = page(2, [(11, ["next page without a full stop in between."]), (20, ["The Second Light"]), (11, ["Later towers used electricity."])])
P3 = page(3, [(11, ["A two-column table follows."])]) + text(72, 500, 11, "Tower") + text(300, 500, 11, "Height")
pdf("sample.pdf", [(P1, False), (P2, False), (P3, True), (IMG, True)], "/Title (Field Notes) /Author (Metabiblos Contributors)")
pdf("untitled.pdf", [(page(1, [(24, ["The Keeper"]), (16, ["Winter"]), (11, ["The lamp burned for fifteen hours."]),
                               (11, ["\u2022 Trim the wick", "\u2022 Clean the glass and", "dry it"]), (16, ["Summer"]), (11, ["Summer was for painting."])]).split("\n", 2)[2], False)])  # no header or page number
# Two columns, drawn row by row across both, under a heading that spans them.
LEFT = ["The left column begins here and", "keeps its own thread of thought", "about the tower and the stairs", "while the wind moves outside", "and the keeper climbs up slowly", "to reach the lamp before", "darkness settles on the bay."]
RIGHT = ["The right column is a separate", "story about boats that arrive", "with oil and bread and letters", "from the harbour every second", "week unless the sea is rough", "when nobody can land on the", "rocks for many days at once."]
pdf("columns.pdf", [(text(72, 700, 20, "News from the Coast") + "".join(text(72, 650 - 15 * i, 11, l) + text(320, 650 - 15 * i, 11, r) for i, (l, r) in enumerate(zip(LEFT, RIGHT))), False)])
# A leftover reference to an encryption record that is not in the file. The file is not encrypted.
pdf("dangling-encrypt.pdf", [(P1, False)], trailer="/Encrypt 999 0 R")
pdf("scan-only.pdf", [(IMG, True), (IMG, True)])
pdf("bad-encrypted.pdf", [(P1, False)], trailer="/Encrypt << /Filter /Standard /V 1 /R 2 /O (" + "x" * 32 + ") /U (" + "y" * 32 + ") /P -4 >> /ID [(a) (a)]")
(HERE / "bad-truncated.pdf").write_bytes((HERE / "sample.pdf").read_bytes()[:700])


# A small textbook: parts, chapters, sections, a drawing, a ruled table, a formula, notes and lists.
def body(y, *lines, x=72, size=11):
    return "".join(text(x, y - 14 * i, size, l) for i, l in enumerate(lines))


FILL = ["Light travels in straight lines until something stands in its way. A mirror", "sends it back at the angle at which it came, and a lens bends it towards the", "middle. The keepers of a well-made tower use both, one after the other."]
CURVE = "1 w 150 560 m 200 640 300 640 350 560 c S 150 560 m 350 560 l S 250 560 m 250 640 l S 0.7 g 240 590 20 20 re f 0 g 250 600 m 330 575 l S 170 600 m 250 600 l S\n"
A1 = body(700, "Part I: Light", size=30) + body(640, *FILL)
A2 = (body(700, "1 Mirrors", size=20) + CURVE + text(140, 545, 9, "A") + text(355, 545, 9, "B")
      + body(520, "Figure 1.1 A ray meets a curved mirror.", x=150, size=9) + body(480, *FILL)
      + text(72, 424, 11, "Figure 1.1 shows the path. The angle was first measured by hand.") + text(72 + 324, 428, 7, "1")
      + body(396, "The brightness at a distance is") + text(110, 362, 11, "B = L / (a + b + c)") + text(500, 362, 11, "(1.1)")
      + body(328, "where the letters stand for lengths. By equation (1.1), twice the distance gives", "less than half of the brightness, which every keeper of a well-", "made tower knows from experience.")
      + "0.5 w 72 120 m 200 120 l S\n" + body(106, "1 With a brass quadrant, over three winters.", size=8))
A3 = (body(700, "2 Lenses", size=20) + body(664, *FILL) + body(604, "Bending", size=15) + body(576, "Glass slows the light down, and by how much depends on the kind of glass. The")
      + body(562, "values below were taken on a cold day in the north tower.")
      + body(530, "Table 2.1 Bending by material.", x=150, size=9)
      + "0.8 w 150 520 m 400 520 l S 150 500 m 400 500 l S 150 440 m 400 440 l S\n"
      + "".join(text(160, y, 10, a) + text(300, y, 10, b) for y, a, b in [(506, "Material", "Index"), (484, "Crown glass", "1.52"), (466, "Flint glass", "1.62"), (448, "Water", "1.33")])
      + body(410, "To clean a lens:") + body(390, "1. Dust it with a soft brush.", "2. Wipe it with spirit.", "3. Polish it until it is dry.") + body(330, *FILL))
A4 = body(700, "Part II: Sound", size=30) + body(640, *FILL)
A5 = body(700, "3 Horns", size=20) + body(664, *FILL, *FILL)
pdf("academic.pdf", [(p, False) for p in (A1, A2, A3, A4, A5)], "/Title (Light and Sound) /Author (Metabiblos Contributors)", outline=[
    ("Part I: Light", 0, [("1 Mirrors", 1, []), ("2 Lenses", 2, [("Bending", 2, [])])]), ("Part II: Sound", 3, [("3 Horns", 4, [])])])

# What large textbooks hold: contents in two columns, body text down to the last line of the page, and
# formulas with words in them.
def entries(y, x, *rows, wide=200):
    return "".join(text(x + (0 if n else 24), y - 14 * i, 10, f"{n}  {t}" if n else t) + text(x + wide, y - 14 * i, 10, p) for i, (n, t, p) in enumerate(rows))


C1 = (body(720, "Contents", size=26) + body(660, "Chapter 1  Lamps", size=14)
      + entries(636, 72, ("1.1", "Oil and wick", "2"), ("1.2", "Gas", "3"), ("1.3", "Electric light", "4"))
      + entries(636, 330, ("1.4", "Mirrors", "5"), ("1.5", "Lenses", "6"), ("", "Exercises", "6"))
      + body(560, "Chapter 2  Bells", size=14)
      + entries(536, 72, ("2.1", "Casting", "7"), ("2.2", "Tuning", "7"), ("2.3", "Ringing", "7"))
      + entries(536, 330, ("2.4", "Fog", "8"), ("2.5", "Echoes", "8"), ("", "Exercises", "8")))


def leaf(n, head, *parts):
    """A full page: running head with the page number, text, and a last line that names the same number."""
    out = text(72, 760, 9, f"Lamps and Bells   {n}") + (body(715, head, size=14) if head else "")
    y = 685
    for part in parts or (FILL, FILL):
        out += body(y, *part)
        y -= 14 * len(part) + 14
    return out + body(94, "The keeper of the north tower wrote down the time of every ship that came in.",
                      f"In the ledger, lines {n - 2} to {n} hold the hours of the watch, and within a given line the", x=72)


CASES = (body(570, "The lamp is a function of the hour, which we write as") + text(110, 540, 11, "w(n) = 1   if the hour n is even,")
         + text(145, 524, 11, "0   otherwise.") + body(490, "and nobody has found a simpler rule since."))
pdf("textbook.pdf", [(p, False) for p in (C1, leaf(1, ""), leaf(2, "1.1 Oil and wick"), leaf(3, "1.2 Gas", FILL) + CASES, leaf(4, "1.3 Electric light"),
                                          leaf(5, "1.4 Mirrors"), leaf(6, "1.5 Lenses"), leaf(7, "2.1 Casting"), leaf(8, "2.4 Fog"))],
    "/Title ([9780000000002] Lamps and Bells) /Author (Metabiblos Contributors)", outline=[
        ("Contents", 0, []), ("Chapter 1 Lamps", 1, [("1.1 Oil and wick", 2, []), ("1.2 Gas", 3, []), ("1.3 Electric light", 4, []), ("1.4 Mirrors", 5, []), ("1.5 Lenses", 6, [])]),
        ("Chapter 2 Bells", 7, [("2.1 Casting", 7, []), ("2.4 Fog", 8, [])])])

import base64
image = base64.b64encode(png(48, 32, (66, 119, 217))).decode()
(HERE / "sample.md").write_text(f"""---
title: A Small Atlas
author: Metabiblos Contributors
language: en
license: CC0-1.0
---

Opening words before any chapter, with na\u00efve caf\u00e9 accents and \u65e5\u672c\u8a9e text.

# Rivers

A river is *patient*, **strong** and occasionally `deterministic`.[^delta] See [Mountains](#mountains),
[the peaks](#peaks) or [a website](https://example.org/).

- source
- mouth
  1. delta
  2. estuary

![A blue square standing in for a map]({image and 'data:image/png;base64,' + image} "Map of the river")

> Quoted water\\
> runs deep.

[^delta]: Except at the delta.

# Mountains

## Peaks

| Peak | Height |
|------|-------:|
| Aster | 1200 |
| Birch | 2300 |

```rust
fn height() -> u32 {{ 2300 }} // <script>alert("no")</script>
```

$$h = \\frac{{gt^2}}{{2}}$$

Inline math $a < b$ and an [unsafe link](javascript:alert(1)).

<div><p>HTML block with <b>bold</b><script>window.pwned=1</script> text.</p></div>

---

The end.
""", encoding="utf-8")
