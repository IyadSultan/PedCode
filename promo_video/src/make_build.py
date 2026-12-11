import html, sys
P = sys.argv[1]
svg = open(f"{P}/assets/hboc_grouped.svg").read().replace("<svg xmlns", "<svg data-layout-allow-overlap xmlns", 1)
src = open("/Users/USER/code/family_pedigree_code/examples/hboc.pedc").read().splitlines()
def find(prefix): return next(l for l in src if l.startswith(prefix))
rows = [("hd0","pedcode 0.1",1),("hd1",find("title"),1),("b0","",1),
  ("c1",find("condition BrCa"),1),("c2",find("condition OvCa"),1),("c3",find("condition PrCa"),1),
  ("v1",find("variant V1"),1),("v2",find("variant V2"),1),("b1","",1)]
ids = ["I-1","I-2","I-3","I-4","II-1","II-2","II-3","II-4","II-5","III-1","III-2","III-3","III-4","III-5","IV-1","IV-2"]
for i in ids: rows.append(("L-"+i, find(i+" "), 0))
rows.append(("b2","",0))
rows += [("u1",find("I-1   ="),0),("u2",find("I-3   ="),0),("u3",find("II-2  ="),0),("u4",find("III-5 ="),0),("tw",find("twins"),0)]
def fmt(t):
    e = html.escape(t)
    e = e.replace("dx:BrCa@44y", '<span id="tk-dx">dx:BrCa@44y</span>')
    if t.startswith("III-1 "): e = e.replace("var:V1/het var:V2/het", '<span id="tk-var">var:V1/het var:V2/het</span>')
    for kw in ("pedcode","title","condition","variant","twins"):
        if e.startswith(kw+" "): e = f'<span class="kw">{kw}</span>' + e[len(kw):]
    return e or "&nbsp;"
lines = "\n".join(f'<div class="ln{"" if vis else " hid"}" id="{k.replace("-","_")}"><span class="tx">{fmt(t)}</span></div>' for k,t,vis in rows)
tpl = open("" + P + "/src/build_template.html").read()
open(f"{P}/compositions/build.html","w").write(tpl.replace("%%LINES%%", lines).replace("%%SVG%%", svg))
print("ok", len(rows))
