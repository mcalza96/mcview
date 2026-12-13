#!/bin/bash
# Comparador T-RUST-07 + T-RUST-07B (acceptance 1): corre Python y Rust sobre
# los casos del recorte y reporta. Uso: `bash crates/cli/compare.sh [dir-salida]`
# desde la raíz del repo. Sale 0 solo si no hay deltas sin declarar.
#
# Normaliza lo volátil (segundos de cada corrida) y compara byte a byte todo
# lo demás. Deltas declarados (causa en los reportes T-RUST-07/07B):
#   D4 --sequence --to: literal «--to» needs the workspace weave (sin weave).
#   D5 --sequence 'principal▸main': no resuelve sin weave (misma causa).
#   D7 --blueprint --json: orden de ventanas de evidence (iteración).
#   D8 JSON: flotantes en el último ulp por orden de acumulación.
#   --exists inexistente: el traceback CPython es irreproducible; se exigen
#      mismo código (1) y errno 2 visible en ambos mensajes. Python además
#      escribe su caché `.mcview/index.json` y Rust no (se borra antes de
#      cada corrida Python para comparar sobre índice fresco).
#   --html: el bloque del motor (JS del renderer: Rust sin fallback a CDN,
#      decisión de T-RUST-06B) y la línea de comando (argv0 según cómo se
#      invocó) se normalizan; todo lo demás es byte a byte.
set -u
OUT="${1:-/tmp/t07cmp}"
REPO="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="$REPO/target/debug/mcview"
mkdir -p "$OUT"
cargo build -p mcview-cli --quiet 2>"$OUT/build.log" || { echo "BUILD FAIL"; cat "$OUT/build.log"; exit 1; }

norm_time() { sed -E -e 's/[0-9]+ symbols · [0-9]+ files · [0-9.]+s/SYM FILES TIME/' -e 's/"seconds": [0-9.]+/"seconds": T/'; }
pass=0; fail=0
check() { # check <nombre> <salida-py> <salida-rs>
  if diff -q "$2" "$3" >/dev/null; then echo "ok   $1"; pass=$((pass+1));
  else echo "DELTA $1:"; diff "$2" "$3" | head -20; fail=$((fail+1)); fi
}

# Comparación JSON: estructura exacta (claves, strings, enteros, formas)
# y flotantes con tolerancia 1e-12 relativa (D8: ruido de último ulp por el
# orden de iteración —Python inserción, Rust BTreeMap ordenado— en sumas no
# asociativas; el texto con %.2f ya es idéntico). Informa el peor caso.
# `seconds` del resumen es volátil (como en el texto) y se ignora arriba.
jsoncmp() { # jsoncmp <nombre> <py> <rs>
python3 - "$1" "$2" "$3" <<'EOF'
import json,sys
nombre=sys.argv[1]; py=json.load(open(sys.argv[2])); rs=json.load(open(sys.argv[3]))
worst=[0.0]
def walk(a,b,at):
    if isinstance(a,dict) and isinstance(b,dict):
        if sorted(a)!=sorted(b): return [f"{at}: claves {sorted(a)} vs {sorted(b)}"]
        bad=[]
        for k in a:
            if at=="$" and k=="seconds": continue
            bad+=walk(a[k],b[k],f"{at}.{k}")
        return bad
    if isinstance(a,list) and isinstance(b,list):
        if len(a)!=len(b): return [f"{at}: len {len(a)} vs {len(b)}"]
        bad=[]
        for i,(x,y) in enumerate(zip(a,b)): bad+=walk(x,y,f"{at}[{i}]")
        return bad
    if isinstance(a,float) or isinstance(b,float):
        try: d=abs(float(a)-float(b))/max(1e-300,abs(float(a)),abs(float(b)))
        except Exception: return [f"{at}: {a!r} vs {b!r}"]
        worst[0]=max(worst[0],d)
        return [] if d<=1e-12 else [f"{at}: {a!r} vs {b!r} (rel {d:.2e})"]
    return [] if a==b else [f"{at}: {a!r} vs {b!r}"]
bad=walk(py,rs,"$")
print(("ok   " if not bad else "DELTA ")+nombre+("" if not bad else ": "+" | ".join(bad))+f" [peor rel {worst[0]:.2e}]")
sys.exit(1 if bad else 0)
EOF
}
jsonok() { # jsonok <nombre> <py> <rs> : corre jsoncmp y suma pass/fail
  out=$(jsoncmp "$1" "$2" "$3"); code=$?
  echo "$out"
  if [ "$code" = 0 ]; then pass=$((pass+1)); else fail=$((fail+1)); fi
}

cd "$REPO" || exit 1
# T1
python3 mcview.py >"$OUT/py_sum.txt" 2>&1; pyc=$?
"$BIN" >"$OUT/rs_sum.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] || { echo "DELTA exit summary: py=$pyc rs=$rsc"; fail=$((fail+1)); }
norm_time <"$OUT/py_sum.txt" >"$OUT/py_sum_n.txt"
norm_time <"$OUT/rs_sum.txt" >"$OUT/rs_sum_n.txt"
check "T1 resumen con REDUNDANCY" "$OUT/py_sum_n.txt" "$OUT/rs_sum_n.txt"
python3 mcview.py --json >"$OUT/py_sum.json" 2>&1
"$BIN" --json >"$OUT/rs_sum.json" 2>&1
jsonok "T1 --json con duplicates (D8 si solo ulp)" "$OUT/py_sum.json" "$OUT/rs_sum.json"
python3 mcview.py --no-duplicates >"$OUT/py_sum_nd.txt" 2>&1
"$BIN" --no-duplicates >"$OUT/rs_sum_nd.txt" 2>&1
norm_time <"$OUT/py_sum_nd.txt" >"$OUT/py_sum_nd_n.txt"
norm_time <"$OUT/rs_sum_nd.txt" >"$OUT/rs_sum_nd_n.txt"
check "T1 --no-duplicates" "$OUT/py_sum_nd_n.txt" "$OUT/rs_sum_nd_n.txt"
python3 mcview.py --no-duplicates --json >"$OUT/py_sum_nd.json" 2>&1
"$BIN" --no-duplicates --json >"$OUT/rs_sum_nd.json" 2>&1
jsonok "T1 --no-duplicates --json" "$OUT/py_sum_nd.json" "$OUT/rs_sum_nd.json"

# T2
python3 mcview.py --map >"$OUT/py_map.txt" 2>&1; "$BIN" --map >"$OUT/rs_map.txt" 2>&1
check "T2 --map" "$OUT/py_map.txt" "$OUT/rs_map.txt"
python3 mcview.py --map --json >"$OUT/py_map.json" 2>&1; "$BIN" --map --json >"$OUT/rs_map.json" 2>&1
jsonok "T2 --map --json (D8 si solo ulp)" "$OUT/py_map.json" "$OUT/rs_map.json"
python3 mcview.py --orient Vistas >"$OUT/py_orient.txt" 2>&1; "$BIN" --orient Vistas >"$OUT/rs_orient.txt" 2>&1
check "T1 --orient Vistas con twins" "$OUT/py_orient.txt" "$OUT/rs_orient.txt"
python3 mcview.py --orient Vistas --no-twins >"$OUT/py_orient_nt.txt" 2>&1; "$BIN" --orient Vistas --no-twins >"$OUT/rs_orient_nt.txt" 2>&1
check "T1 --orient Vistas --no-twins" "$OUT/py_orient_nt.txt" "$OUT/rs_orient_nt.txt"
python3 mcview.py --orient Vistas --json >"$OUT/py_orient.json" 2>&1; "$BIN" --orient Vistas --json >"$OUT/rs_orient.json" 2>&1
jsonok "T1 --orient --json con twins (D8 si solo ulp)" "$OUT/py_orient.json" "$OUT/rs_orient.json"
python3 mcview.py --orient Vistas --no-twins --json >"$OUT/py_orient_nt.json" 2>&1; "$BIN" --orient Vistas --no-twins --json >"$OUT/rs_orient_nt.json" 2>&1
jsonok "T1 --orient --no-twins --json (D8 si solo ulp)" "$OUT/py_orient_nt.json" "$OUT/rs_orient_nt.json"
python3 mcview.py --sequence main >"$OUT/py_seq.txt" 2>&1; "$BIN" --sequence main >"$OUT/rs_seq.txt" 2>&1
check "T2 --sequence main" "$OUT/py_seq.txt" "$OUT/rs_seq.txt"
python3 mcview.py --sequence main --json >"$OUT/py_seq.json" 2>&1; "$BIN" --sequence main --json >"$OUT/rs_seq.json" 2>&1
jsonok "T2 --sequence --json" "$OUT/py_seq.json" "$OUT/rs_seq.json"
python3 mcview.py --sequence main --all --json >"$OUT/py_all.json" 2>&1; "$BIN" --sequence main --all --json >"$OUT/rs_all.json" 2>&1
jsonok "T2 --sequence --all --json" "$OUT/py_all.json" "$OUT/rs_all.json"
python3 mcview.py --sequence main --runtime >"$OUT/py_rt.txt" 2>&1; "$BIN" --sequence main --runtime >"$OUT/rs_rt.txt" 2>&1
check "T2 --sequence --runtime (sin censo)" "$OUT/py_rt.txt" "$OUT/rs_rt.txt"
python3 mcview.py --sequence main --depth 2 >"$OUT/py_d2.txt" 2>&1; "$BIN" --sequence main --depth 2 >"$OUT/rs_d2.txt" 2>&1
check "T2 --sequence --depth 2" "$OUT/py_d2.txt" "$OUT/rs_d2.txt"
python3 mcview.py --sequence main --all >"$OUT/py_all.txt" 2>&1; "$BIN" --sequence main --all >"$OUT/rs_all.txt" 2>&1
check "T2 --sequence --all" "$OUT/py_all.txt" "$OUT/rs_all.txt"
python3 mcview.py --sequence main --mermaid >"$OUT/py_mer.txt" 2>&1; "$BIN" --sequence main --mermaid >"$OUT/rs_mer.txt" 2>&1
check "T2 --sequence --mermaid" "$OUT/py_mer.txt" "$OUT/rs_mer.txt"
python3 mcview.py --blueprint >"$OUT/py_bp.txt" 2>&1; "$BIN" --blueprint >"$OUT/rs_bp.txt" 2>&1
check "T2 --blueprint" "$OUT/py_bp.txt" "$OUT/rs_bp.txt"
python3 mcview.py --blueprint --json >"$OUT/py_bp.json" 2>&1; "$BIN" --blueprint --json >"$OUT/rs_bp.json" 2>&1
python3 - "$OUT/py_bp.json" "$OUT/rs_bp.json" <<'EOF' >"$OUT/bp.diff" 2>&1
import json,sys
py=json.load(open(sys.argv[1])); rs=json.load(open(sys.argv[2]))
# D7: todo idéntico salvo las ventanas de evidencia (primeras 3 sobre
# distinto orden de origen: Python inserción, Rust BTreeMap ordenado).
def sin_evidencia(r):
    r=json.loads(json.dumps(r))
    for e in r["edges"]: e["evidence"]=[]
    return r
print("iguales sin evidencia:", sin_evidencia(py)==sin_evidencia(rs))
n=sum(1 for a,b in zip(py["edges"],rs["edges"]) if a["evidence"]!=b["evidence"])
print("aristas con distinta evidencia:",n,"de",len(py["edges"]))
d=sum(1 for a,b in zip(py["edges"],rs["edges"]) for x,y in zip(a["evidence"],b["evidence"]) if x!=y)
print("líneas de evidencia distintas:",d)
EOF
cat "$OUT/bp.diff"
grep -q 'iguales sin evidencia: True' "$OUT/bp.diff" && { echo "ok   T2 --blueprint --json (D7 declarado)"; pass=$((pass+1)); } || { echo "DELTA T2 --blueprint --json (más que D7)"; fail=$((fail+1)); }
python3 mcview.py --blueprint --runtime >"$OUT/py_bprt.txt" 2>&1; "$BIN" --blueprint --runtime >"$OUT/rs_bprt.txt" 2>&1
check "T2 --blueprint --runtime texto" "$OUT/py_bprt.txt" "$OUT/rs_bprt.txt"
python3 mcview.py --blueprint --runtime --json >"$OUT/py_bprt.json" 2>&1; "$BIN" --blueprint --runtime --json >"$OUT/rs_bprt.json" 2>&1
python3 - "$OUT/py_bprt.json" "$OUT/rs_bprt.json" <<'EOF' >"$OUT/bprt.diff" 2>&1
import json,sys
py=json.load(open(sys.argv[1])); rs=json.load(open(sys.argv[2]))
for r in (py,rs):
    for e in r["edges"]: e["evidence"]=[]
worst=[0.0]
def walk(a,b,at):
    if isinstance(a,dict) and isinstance(b,dict):
        if sorted(a)!=sorted(b): return [f"{at}: claves"]
        return [x for k in a for x in walk(a[k],b[k],f"{at}.{k}")]
    if isinstance(a,list) and isinstance(b,list):
        if len(a)!=len(b): return [f"{at}: len"]
        return [x for i,(x0,y0) in enumerate(zip(a,b)) for x in walk(x0,y0,f"{at}[{i}]")]
    if isinstance(a,float) or isinstance(b,float):
        d=abs(float(a)-float(b))/max(1e-300,abs(float(a)),abs(float(b)))
        worst[0]=max(worst[0],d)
        return [] if d<=1e-12 else [f"{at}: {a!r} vs {b!r}"]
    return [] if a==b else [f"{at}: {a!r} vs {b!r}"]
bad=walk(py,rs,"$")
print(("ok   T2 --blueprint --runtime --json (D7+D8)" if not bad else "DELTA T2 --blueprint --runtime --json: "+" | ".join(bad))+f" [peor rel {worst[0]:.2e}]")
sys.exit(1 if bad else 0)
EOF
code=$?
cat "$OUT/bprt.diff"
[ "$code" = 0 ] && pass=$((pass+1)) || fail=$((fail+1))
python3 mcview.py --seams >"$OUT/py_seams.txt" 2>&1; "$BIN" --seams >"$OUT/rs_seams.txt" 2>&1
check "T2 --seams" "$OUT/py_seams.txt" "$OUT/rs_seams.txt"
python3 mcview.py --seams --json >"$OUT/py_seams.json" 2>&1; "$BIN" --seams --json >"$OUT/rs_seams.json" 2>&1
check "T2 --seams --json" "$OUT/py_seams.json" "$OUT/rs_seams.json"

# T2 errores esperados del recorte
python3 mcview.py --sequence main --to views/sequence.py:trace >"$OUT/py_to.txt" 2>&1
"$BIN" --sequence main --to views/sequence.py:trace >"$OUT/rs_to.txt" 2>&1
check "T2 --to literal (D4)" "$OUT/py_to.txt" "$OUT/rs_to.txt"

# T3
python3 mcview.py --orient no-existe-xyz >"$OUT/py_oe.txt" 2>&1; pyc=$?
"$BIN" --orient no-existe-xyz >"$OUT/rs_oe.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "T3 --orient inexistente" "$OUT/py_oe.txt" "$OUT/rs_oe.txt" || { echo "DELTA exit orient: $pyc vs $rsc"; fail=$((fail+1)); }
python3 mcview.py --sequence no-existe-xyz >"$OUT/py_se.txt" 2>&1; pyc=$?
"$BIN" --sequence no-existe-xyz >"$OUT/rs_se.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "T3 --sequence inexistente" "$OUT/py_se.txt" "$OUT/rs_se.txt" || { echo "DELTA exit sequence: $pyc vs $rsc"; fail=$((fail+1)); }
VACIO="$OUT/vacio"; rm -rf "$VACIO"; mkdir -p "$VACIO"
(cd "$VACIO" && python3 "$REPO/mcview.py" >cfg1.txt 2>&1; echo "exit=$?" >cfg1.code; "$BIN" >cfg1.rs.txt 2>&1; echo "exit=$?" >cfg1.rs.code)
(cd "$VACIO" && python3 "$REPO/mcview.py" --config /no/existe.toml >cfg2.txt 2>&1; echo "exit=$?" >cfg2.code; "$BIN" --config /no/existe.toml >cfg2.rs.txt 2>&1; echo "exit=$?" >cfg2.rs.code)
(cd "$VACIO" && python3 "$REPO/mcview.py" --project nose >cfg3.txt 2>&1; echo "exit=$?" >cfg3.code; "$BIN" --project nose >cfg3.rs.txt 2>&1; echo "exit=$?" >cfg3.rs.code)
for n in 1 2 3; do check "T3 config ausente forma $n" "$VACIO/cfg$n.txt" "$VACIO/cfg$n.rs.txt"; check "T3 config ausente código $n" "$VACIO/cfg$n.code" "$VACIO/cfg$n.rs.code"; done

# T-RUST-07B T2: --exists (real, stdin, inexistente). Python escribe su
# caché .mcview/index.json al construir; se borra antes de cada corrida
# Python para comparar ambos sobre índice fresco (Rust no cachea).
rm -f "$REPO/.mcview/index.json"
python3 mcview.py --exists views/flow.py >"$OUT/py_exists.txt" 2>&1; pyc=$?
"$BIN" --exists views/flow.py >"$OUT/rs_exists.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "T2 --exists views/flow.py" "$OUT/py_exists.txt" "$OUT/rs_exists.txt" || { echo "DELTA exit exists: $pyc vs $rsc"; fail=$((fail+1)); }
rm -f "$REPO/.mcview/index.json"
python3 mcview.py --exists views/flow.py --json >"$OUT/py_exists.json" 2>&1
"$BIN" --exists views/flow.py --json >"$OUT/rs_exists.json" 2>&1
jsonok "T2 --exists --json" "$OUT/py_exists.json" "$OUT/rs_exists.json"
printf 'def brand_new_function_xyz():\n    return 42\n' >"$OUT/candidate.py"
python3 mcview.py --exists - <"$OUT/candidate.py" >"$OUT/py_exists_stdin.txt" 2>&1; pyc=$?
"$BIN" --exists - <"$OUT/candidate.py" >"$OUT/rs_exists_stdin.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "T2 --exists stdin sin match" "$OUT/py_exists_stdin.txt" "$OUT/rs_exists_stdin.txt" || { echo "DELTA exit exists stdin: $pyc vs $rsc"; fail=$((fail+1)); }
rm -f "$REPO/.mcview/index.json"
python3 mcview.py --exists no-existe-xyz.py >"$OUT/py_exists_missing.txt" 2>&1; pyc=$?
"$BIN" --exists no-existe-xyz.py >"$OUT/rs_exists_missing.txt" 2>&1; rsc=$?
if [ "$pyc" = 1 ] && [ "$rsc" = 1 ] && grep -q '\[Errno 2\]' "$OUT/py_exists_missing.txt" && grep -q '(os error 2)' "$OUT/rs_exists_missing.txt"; then
  echo "ok   T2 --exists inexistente: código 1 y errno 2 en ambos (traceback declarado)"; pass=$((pass+1))
else
  echo "DELTA T2 --exists inexistente: py=$pyc rs=$rsc"; tail -2 "$OUT/py_exists_missing.txt"; cat "$OUT/rs_exists_missing.txt"; fail=$((fail+1))
fi

# T-RUST-07B T3: --flow, --mermaid de mapa y --html sobre --orient
python3 mcview.py --orient Vistas --flow >"$OUT/py_flow.txt" 2>&1; "$BIN" --orient Vistas --flow >"$OUT/rs_flow.txt" 2>&1
check "T3 --orient --flow texto" "$OUT/py_flow.txt" "$OUT/rs_flow.txt"
python3 mcview.py --orient Vistas --flow --json >"$OUT/py_flow.json" 2>&1; "$BIN" --orient Vistas --flow --json >"$OUT/rs_flow.json" 2>&1
jsonok "T3 --orient --flow --json (D8 si solo ulp)" "$OUT/py_flow.json" "$OUT/rs_flow.json"
python3 mcview.py --orient Vistas --flow --mermaid >"$OUT/py_flow_ms.txt" 2>&1; "$BIN" --orient Vistas --flow --mermaid >"$OUT/rs_flow_ms.txt" 2>&1
check "T3 --flow --mermaid secuencia" "$OUT/py_flow_ms.txt" "$OUT/rs_flow_ms.txt"
python3 mcview.py --orient Vistas --flow --mermaid map >"$OUT/py_flow_mm.txt" 2>&1; "$BIN" --orient Vistas --flow --mermaid map >"$OUT/rs_flow_mm.txt" 2>&1
check "T3 --flow --mermaid map" "$OUT/py_flow_mm.txt" "$OUT/rs_flow_mm.txt"
python3 mcview.py --orient Vistas --mermaid map >"$OUT/py_mm_sinflow.txt" 2>&1; "$BIN" --orient Vistas --mermaid map >"$OUT/rs_mm_sinflow.txt" 2>&1
check "T3 --mermaid sin --flow cae a texto" "$OUT/py_mm_sinflow.txt" "$OUT/rs_mm_sinflow.txt"
# --html: se normalizan el bloque del motor (JS del renderer, sin CDN en
# Rust desde T-RUST-06B) y la línea de comando (argv0 de la invocación).
python3 mcview.py --orient Vistas --flow --html >"$OUT/py_page.html" 2>&1; "$BIN" --orient Vistas --flow --html >"$OUT/rs_page.html" 2>&1
python3 - "$OUT/py_page.html" "$OUT/rs_page.html" <<'EOF' >"$OUT/html.diff" 2>&1 || true
import re,sys
def norm(p):
    s=open(p,encoding="utf-8").read()
    s=re.sub(r'<script id="mermaid-gz".*?</script>\s*<script>.*?</script>', '<MOTOR/>', s, flags=re.S)
    s=re.sub(r'<p class="cmd mono">.*?</p>', '<p class="cmd mono">CMD</p>', s, flags=re.S)
    return s
a,b=norm(sys.argv[1]),norm(sys.argv[2])
print("ok   T3 --flow --html (fuera motor/comando)" if a==b else "DELTA T3 --html")
if a!=b:
    import difflib
    print("\n".join(list(difflib.unified_diff(a.splitlines(), b.splitlines(), lineterm=""))[:40]))
EOF
cat "$OUT/html.diff"
head -1 "$OUT/html.diff" | grep -q '^ok' && pass=$((pass+1)) || fail=$((fail+1))

echo "----"; echo "pass=$pass fail=$fail"
[ "$fail" = 0 ]
