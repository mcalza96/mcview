#!/bin/bash
# Comparador T-RUST-07 + T-RUST-07B + T-RUST-07C (acceptance 1): corre
# Python y Rust sobre los casos del recorte y reporta. Uso:
# `bash crates/cli/compare.sh [dir-salida]` desde la raíz del repo.
# Sale 0 solo si no hay deltas sin declarar.
#
# Normaliza lo volátil (segundos de cada corrida) y compara byte a byte todo
# lo demás. Deltas declarados (causa en los reportes T-RUST-07/07B/07C):
#   D4/D5 (07/07B) cerrados en 07C: el weave de T-RUST-03E cablea
#     --sequence ▸/--to/--decisions/--route; sin weave el literal
#     «--to» needs the workspace weave sigue siendo la respuesta de
#     ambos (paridad, no delta).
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

# =====================================================================
# T-RUST-07C: flags restantes (T1-T6). Deltas declarados nuevos:
#   --reindex: segundos y `reparsed` normalizados (caché de estado en
#     ambos implementaciones, stores distintos: .mcview/index.json
#     Python vs caché de extract Rust).
#   --status/--risk con 1 candidato en este repo: sin empates que
#     expongan el orden de set de Python (verificado en la corrida).
#   D14 (07C) orden de primera aparición: Python itera el orden de
#     walk/imagen de dict; Rust el ordenado por id del grafo exportado.
#     Afecta el desempate de --islands (mayor_pct empatado), el orden
#     (a,b) de los pares de merges en --hierarchy (el delta_Q es el
#     mismo), el orden de grupos de --modules y el orden de
#     nodos/aristas de --atlas --json. Los casos comparan esas
#     colecciones canonicalizadas (mismo contenido); todo lo demás
#     byte a byte. Cerrarlo en general exige orden de walk en el
#     grafo exportado (fuera de este ticket).
#   HTML de canvas (atlas/decisions/workshop): el JSON de `datos` se
#     compara parseado (orden de claves estructura Rust vs dict
#     Python, delta ya aceptado en canvas); el resto byte a byte.
#   --views: el oráculo exige numpy/scipy; presentes en este entorno,
#     ambos corren y se comparan.
# =====================================================================

# T1: --status / --risk
python3 mcview.py --status DEAD_CANDIDATE --limit 3 >"$OUT/py_status.txt" 2>&1; "$BIN" --status DEAD_CANDIDATE --limit 3 >"$OUT/rs_status.txt" 2>&1
check "07C-T1 --status texto" "$OUT/py_status.txt" "$OUT/rs_status.txt"
python3 mcview.py --status DEAD_CANDIDATE --limit 3 --json >"$OUT/py_status.json" 2>&1; "$BIN" --status DEAD_CANDIDATE --limit 3 --json >"$OUT/rs_status.json" 2>&1
jsonok "07C-T1 --status --json" "$OUT/py_status.json" "$OUT/rs_status.json"
python3 mcview.py --risk >"$OUT/py_risk.txt" 2>&1; "$BIN" --risk >"$OUT/rs_risk.txt" 2>&1
check "07C-T1 --risk texto" "$OUT/py_risk.txt" "$OUT/rs_risk.txt"
python3 mcview.py --risk --json >"$OUT/py_risk.json" 2>&1; "$BIN" --risk --json >"$OUT/rs_risk.json" 2>&1
jsonok "07C-T1 --risk --json" "$OUT/py_risk.json" "$OUT/rs_risk.json"

# T2: comunidades y vistas múltiples
norm_islands_txt() { # ordena las filas de datos (D14: empate mayor_pct)
python3 - "$1" "$2" <<'PYEOF'
import sys
lines=open(sys.argv[1],encoding="utf-8").read().splitlines(keepends=True)
out=[];rows=[];inrows=False
for l in lines:
    if l.startswith("  ---"): inrows=True; out.append(l); continue
    if inrows:
        if l.strip()=="": out.extend(sorted(rows)); rows=[]; inrows=False; out.append(l); continue
        rows.append(l); continue
    out.append(l)
if rows: out.extend(sorted(rows))
open(sys.argv[2],"w",encoding="utf-8").writelines(out)
PYEOF
}
python3 mcview.py --islands >"$OUT/py_isl.txt" 2>&1; "$BIN" --islands >"$OUT/rs_isl.txt" 2>&1
norm_islands_txt "$OUT/py_isl.txt" "$OUT/py_isl_n.txt"; norm_islands_txt "$OUT/rs_isl.txt" "$OUT/rs_isl_n.txt"
check "07C-T2 --islands (D14 filas)" "$OUT/py_isl_n.txt" "$OUT/rs_isl_n.txt"
python3 mcview.py --islands --json >"$OUT/py_isl.json" 2>&1; "$BIN" --islands --json >"$OUT/rs_isl.json" 2>&1
python3 - "$OUT/py_isl.json" "$OUT/py_isl_n.json" <<'PYEOF'
import json,sys
r=json.load(open(sys.argv[1])); r.sort(key=lambda f: f["file"])
json.dump(r,open(sys.argv[2],"w"),ensure_ascii=False)
PYEOF
python3 - "$OUT/rs_isl.json" "$OUT/rs_isl_n.json" <<'PYEOF'
import json,sys
r=json.load(open(sys.argv[1])); r.sort(key=lambda f: f["file"])
json.dump(r,open(sys.argv[2],"w"),ensure_ascii=False)
PYEOF
jsonok "07C-T2 --islands --json (D14)" "$OUT/py_isl_n.json" "$OUT/rs_isl_n.json"
norm_merges_txt() { # canonicaliza (a,b) de cada par ΔQ (D14)
python3 - "$1" "$2" <<'PYEOF'
import re,sys
pat=re.compile(r"^(\s*)([+-][0-9.]+)\s+(.+?)\s+\+ (\S.*?)\s*$")
out=[]
for l in open(sys.argv[1],encoding="utf-8").read().splitlines():
    m=pat.match(l)
    if m and "ΔQ" not in l and "pairs" not in l:
        a,b=sorted([m.group(3).strip(), m.group(4).strip()])
        out.append(f"    {float(m.group(2)):+8.4f}  {a:24s} + {b}")
    else: out.append(l)
open(sys.argv[2],"w",encoding="utf-8").write("\n".join(out)+"\n")
PYEOF
}
python3 mcview.py --hierarchy >"$OUT/py_hier.txt" 2>&1; "$BIN" --hierarchy >"$OUT/rs_hier.txt" 2>&1
norm_merges_txt "$OUT/py_hier.txt" "$OUT/py_hier_n.txt"; norm_merges_txt "$OUT/rs_hier.txt" "$OUT/rs_hier_n.txt"
check "07C-T2 --hierarchy (D14 pares)" "$OUT/py_hier_n.txt" "$OUT/rs_hier_n.txt"
python3 mcview.py --hierarchy --json >"$OUT/py_hier.json" 2>&1; "$BIN" --hierarchy --json >"$OUT/rs_hier.json" 2>&1
python3 - "$OUT/py_hier.json" "$OUT/py_hier_n.json" <<'PYEOF'
import json,sys
r=json.load(open(sys.argv[1]))
for x in r["merges"]: x["a"],x["b"]=sorted([x["a"],x["b"]])
json.dump(r,open(sys.argv[2],"w"),ensure_ascii=False)
PYEOF
python3 - "$OUT/rs_hier.json" "$OUT/rs_hier_n.json" <<'PYEOF'
import json,sys
r=json.load(open(sys.argv[1]))
for x in r["merges"]: x["a"],x["b"]=sorted([x["a"],x["b"]])
json.dump(r,open(sys.argv[2],"w"),ensure_ascii=False)
PYEOF
jsonok "07C-T2 --hierarchy --json (D14 pares)" "$OUT/py_hier_n.json" "$OUT/rs_hier_n.json"
python3 mcview.py --k >"$OUT/py_k.txt" 2>&1; "$BIN" --k >"$OUT/rs_k.txt" 2>&1
check "07C-T2 --k" "$OUT/py_k.txt" "$OUT/rs_k.txt"
python3 mcview.py --k --json >"$OUT/py_k.json" 2>&1; "$BIN" --k --json >"$OUT/rs_k.json" 2>&1
jsonok "07C-T2 --k --json" "$OUT/py_k.json" "$OUT/rs_k.json"
python3 mcview.py --modules >"$OUT/py_mod.txt" 2>&1; "$BIN" --modules >"$OUT/rs_mod.txt" 2>&1
check "07C-T2 --modules" "$OUT/py_mod.txt" "$OUT/rs_mod.txt"
python3 mcview.py --modules --json >"$OUT/py_mod.json" 2>&1; "$BIN" --modules --json >"$OUT/rs_mod.json" 2>&1
python3 - "$OUT/py_mod.json" "$OUT/py_mod_n.json" <<'PYEOF'
import json,sys
r=json.load(open(sys.argv[1])); r["grupos"].sort(key=lambda g: (-g["mass"], g["symbols"], g["files"]))
json.dump(r,open(sys.argv[2],"w"),ensure_ascii=False)
PYEOF
python3 - "$OUT/rs_mod.json" "$OUT/rs_mod_n.json" <<'PYEOF'
import json,sys
r=json.load(open(sys.argv[1])); r["grupos"].sort(key=lambda g: (-g["mass"], g["symbols"], g["files"]))
json.dump(r,open(sys.argv[2],"w"),ensure_ascii=False)
PYEOF
jsonok "07C-T2 --modules --json (D14 grupos)" "$OUT/py_mod_n.json" "$OUT/rs_mod_n.json"
python3 mcview.py --views >"$OUT/py_views.txt" 2>&1; "$BIN" --views >"$OUT/rs_views.txt" 2>&1
check "07C-T2 --views" "$OUT/py_views.txt" "$OUT/rs_views.txt"
python3 mcview.py --views --json >"$OUT/py_views.json" 2>&1; "$BIN" --views --json >"$OUT/rs_views.json" 2>&1
jsonok "07C-T2 --views --json" "$OUT/py_views.json" "$OUT/rs_views.json"

# T5: servicios y alcance (sobre este repo)
python3 mcview.py --services >"$OUT/py_svc.txt" 2>&1; "$BIN" --services >"$OUT/rs_svc.txt" 2>&1
check "07C-T5 --services" "$OUT/py_svc.txt" "$OUT/rs_svc.txt"
python3 mcview.py --services --json >"$OUT/py_svc.json" 2>&1; "$BIN" --services --json >"$OUT/rs_svc.json" 2>&1
jsonok "07C-T5 --services --json" "$OUT/py_svc.json" "$OUT/rs_svc.json"
python3 mcview.py --no-consumer >"$OUT/py_nc.txt" 2>&1; "$BIN" --no-consumer >"$OUT/rs_nc.txt" 2>&1
check "07C-T5 --no-consumer" "$OUT/py_nc.txt" "$OUT/rs_nc.txt"
python3 mcview.py --no-consumer --json >"$OUT/py_nc.json" 2>&1; "$BIN" --no-consumer --json >"$OUT/rs_nc.json" 2>&1
jsonok "07C-T5 --no-consumer --json" "$OUT/py_nc.json" "$OUT/rs_nc.json"
python3 mcview.py --reach >"$OUT/py_reach.txt" 2>&1; "$BIN" --reach >"$OUT/rs_reach.txt" 2>&1
check "07C-T5 --reach" "$OUT/py_reach.txt" "$OUT/rs_reach.txt"
python3 mcview.py --reach --json >"$OUT/py_reach.json" 2>&1; "$BIN" --reach --json >"$OUT/rs_reach.json" 2>&1
jsonok "07C-T5 --reach --json" "$OUT/py_reach.json" "$OUT/rs_reach.json"
python3 mcview.py --bridges >"$OUT/py_br.txt" 2>&1; "$BIN" --bridges >"$OUT/rs_br.txt" 2>&1
check "07C-T5 --bridges" "$OUT/py_br.txt" "$OUT/rs_br.txt"
python3 mcview.py --bridges --json >"$OUT/py_br.json" 2>&1; "$BIN" --bridges --json >"$OUT/rs_br.json" 2>&1
jsonok "07C-T5 --bridges --json" "$OUT/py_br.json" "$OUT/rs_br.json"
python3 mcview.py --bridges --html >"$OUT/py_br.html" 2>&1; "$BIN" --bridges --html >"$OUT/rs_br.html" 2>&1
python3 - "$OUT/py_br.html" "$OUT/rs_br.html" <<'PYEOF' >"$OUT/bridges_html.diff" 2>&1 || true
import re,sys
def norm(p):
    s=open(p,encoding="utf-8").read()
    s=re.sub(r'<script id="mermaid-gz".*?</script>\s*<script>.*?</script>', '<MOTOR/>', s, flags=re.S)
    s=re.sub(r'<p class="cmd mono">.*?</p>', '<p class="cmd mono">CMD</p>', s, flags=re.S)
    return s
a,b=norm(sys.argv[1]),norm(sys.argv[2])
print("ok   07C-T5 --bridges --html (fuera motor/comando)" if a==b else "DELTA --bridges --html")
if a!=b:
    import difflib
    print("\n".join(list(difflib.unified_diff(a.splitlines(), b.splitlines(), lineterm=""))[:40]))
PYEOF
cat "$OUT/bridges_html.diff"
head -1 "$OUT/bridges_html.diff" | grep -q '^ok' && pass=$((pass+1)) || fail=$((fail+1))

# T4 (repo): atlas + error de superficie
python3 mcview.py --atlas --json >"$OUT/py_atlas.json" 2>&1; "$BIN" --atlas --json >"$OUT/rs_atlas.json" 2>&1
python3 - "$OUT/py_atlas.json" "$OUT/py_atlas_n.json" <<'PYEOF'
import json,sys
r=json.load(open(sys.argv[1]))
for lv in r["levels"].values():
    lv["nodes"].sort(key=lambda n: n["id"]); lv["edges"].sort(key=lambda e: (e["from"], e["to"]))
json.dump(r,open(sys.argv[2],"w"),ensure_ascii=False)
PYEOF
python3 - "$OUT/rs_atlas.json" "$OUT/rs_atlas_n.json" <<'PYEOF'
import json,sys
r=json.load(open(sys.argv[1]))
for lv in r["levels"].values():
    lv["nodes"].sort(key=lambda n: n["id"]); lv["edges"].sort(key=lambda e: (e["from"], e["to"]))
json.dump(r,open(sys.argv[2],"w"),ensure_ascii=False)
PYEOF
jsonok "07C-T4 --atlas --json (D14 nodos)" "$OUT/py_atlas_n.json" "$OUT/rs_atlas_n.json"
python3 mcview.py --atlas --from nope >"$OUT/py_atlas_err.txt" 2>&1; pyc=$?
"$BIN" --atlas --from nope >"$OUT/rs_atlas_err.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "07C-T4 --atlas --from inexistente" "$OUT/py_atlas_err.txt" "$OUT/rs_atlas_err.txt" || { echo "DELTA exit atlas-from: $pyc vs $rsc"; fail=$((fail+1)); }
python3 mcview.py --route via >"$OUT/py_route_missing.txt" 2>&1; pyc=$?
"$BIN" --route via >"$OUT/rs_route_missing.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "07C-T3 --route sin workspace" "$OUT/py_route_missing.txt" "$OUT/rs_route_missing.txt" || { echo "DELTA exit route missing: $pyc vs $rsc"; fail=$((fail+1)); }

# --cross sobre --flow (sin seams declarados: crossings vacío en ambos)
python3 mcview.py --orient Vistas --flow --cross >"$OUT/py_cross.txt" 2>&1; "$BIN" --orient Vistas --flow --cross >"$OUT/rs_cross.txt" 2>&1
check "07C-T3 --orient --flow --cross texto" "$OUT/py_cross.txt" "$OUT/rs_cross.txt"
python3 mcview.py --orient Vistas --flow --cross --json >"$OUT/py_cross.json" 2>&1; "$BIN" --orient Vistas --flow --cross --json >"$OUT/rs_cross.json" 2>&1
jsonok "07C-T3 --flow --cross --json" "$OUT/py_cross.json" "$OUT/rs_cross.json"

# --sequence --html (precedencia json > html > mermaid) y --to sin weave
python3 mcview.py --sequence main --html >"$OUT/py_seqhtml.html" 2>&1; "$BIN" --sequence main --html >"$OUT/rs_seqhtml.html" 2>&1
python3 - "$OUT/py_seqhtml.html" "$OUT/rs_seqhtml.html" <<'EOF' >"$OUT/seqhtml.diff" 2>&1 || true
import re,sys
def norm(p):
    s=open(p,encoding="utf-8").read()
    s=re.sub(r'<script id="mermaid-gz".*?</script>\s*<script>.*?</script>', '<MOTOR/>', s, flags=re.S)
    s=re.sub(r'<p class="cmd mono">.*?</p>', '<p class="cmd mono">CMD</p>', s, flags=re.S)
    return s
a,b=norm(sys.argv[1]),norm(sys.argv[2])
print("ok   07C --sequence --html (fuera motor/comando)" if a==b else "DELTA --sequence --html")
if a!=b:
    import difflib
    print("\n".join(list(difflib.unified_diff(a.splitlines(), b.splitlines(), lineterm=""))[:40]))
EOF
cat "$OUT/seqhtml.diff"
head -1 "$OUT/seqhtml.diff" | grep -q '^ok' && pass=$((pass+1)) || fail=$((fail+1))

# =====================================================================
# Sintéticos 07C: workspace de dos proyectos + repo git para --diff.
# Rutas físicas (pwd -P): en macOS /tmp es symlink y las rutas lógicas
# rompen el snapshot_of de Python (worktree relativo al repo).
# =====================================================================
SYNTH="$(cd "$OUT" && pwd -P)/synthws"
rm -rf "$SYNTH"; mkdir -p "$SYNTH/principal" "$SYNTH/otro"
cat > "$SYNTH/mcview.principal.toml" <<'EOF'
[project]
name = "principal"
root = "principal"

[roots]
dirs = ["a.py"]
product_dirs = ["a.py"]

[modules]
"Core" = ["a.py", "b.py"]

[surfaces]
door = ["a.py:main"]
EOF
cat >> "$SYNTH/mcview.principal.toml" <<'EOF'

[[locks]]
name = "via mid"
src = "a.py:main"
dst = "a.py:leaf"
crosses = "a.py:mid"
EOF
cat > "$SYNTH/mcview.otro.toml" <<'EOF'
[project]
name = "otro"
root = "otro"

[roots]
dirs = ["c.py"]
product_dirs = ["c.py"]
EOF
cat > "$SYNTH/mcview.workspace.toml" <<'EOF'
[[routes]]
name = "via"
src = "principal▸a.py:main"
dst = "principal▸a.py:leaf"
EOF
cat > "$SYNTH/principal/a.py" <<'EOF'
def main():
    return mid()


def mid():
    return leaf()


def leaf():
    return 1
EOF
cat > "$SYNTH/principal/b.py" <<'EOF'
def other():
    return main()
EOF
cat > "$SYNTH/otro/c.py" <<'EOF'
def remote():
    return 2
EOF
PCFG="$SYNTH/mcview.principal.toml"
PY="python3 $REPO/mcview.py --config $PCFG"

# T3: route completo con weave
$PY --route via >"$OUT/py_route.txt" 2>&1; "$BIN" --config "$PCFG" --route via >"$OUT/rs_route.txt" 2>&1
check "07C-T3 --route via texto" "$OUT/py_route.txt" "$OUT/rs_route.txt"
$PY --route via --json >"$OUT/py_route.json" 2>&1; "$BIN" --config "$PCFG" --route via --json >"$OUT/rs_route.json" 2>&1
jsonok "07C-T3 --route --json" "$OUT/py_route.json" "$OUT/rs_route.json"
$PY --route nope >"$OUT/py_route_nope.txt" 2>&1; pyc=$?
"$BIN" --config "$PCFG" --route nope >"$OUT/rs_route_nope.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "07C-T3 --route inexistente" "$OUT/py_route_nope.txt" "$OUT/rs_route_nope.txt" || { echo "DELTA exit route nope: $pyc vs $rsc"; fail=$((fail+1)); }

# T3: locks y propose sobre el sintético
$PY --locks >"$OUT/py_locks.txt" 2>&1; "$BIN" --config "$PCFG" --locks >"$OUT/rs_locks.txt" 2>&1
check "07C-T3 --locks texto" "$OUT/py_locks.txt" "$OUT/rs_locks.txt"
$PY --locks --json >"$OUT/py_locks.json" 2>&1; "$BIN" --config "$PCFG" --locks --json >"$OUT/rs_locks.json" 2>&1
jsonok "07C-T3 --locks --json" "$OUT/py_locks.json" "$OUT/rs_locks.json"
$PY --propose a.py:main a.py:leaf >"$OUT/py_prop.txt" 2>&1; "$BIN" --config "$PCFG" --propose a.py:main a.py:leaf >"$OUT/rs_prop.txt" 2>&1
check "07C-T3 --propose texto" "$OUT/py_prop.txt" "$OUT/rs_prop.txt"
$PY --propose a.py:main a.py:leaf --json >"$OUT/py_prop.json" 2>&1; "$BIN" --config "$PCFG" --propose a.py:main a.py:leaf --json >"$OUT/rs_prop.json" 2>&1
jsonok "07C-T3 --propose --json" "$OUT/py_prop.json" "$OUT/rs_prop.json"

# T3: sequence sobre el weave, --to y decisions
$PY --sequence 'principal▸a.py:main' >"$OUT/py_seqw.txt" 2>&1; "$BIN" --config "$PCFG" --sequence 'principal▸a.py:main' >"$OUT/rs_seqw.txt" 2>&1
check "07C-T3 --sequence weave texto" "$OUT/py_seqw.txt" "$OUT/rs_seqw.txt"
$PY --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' >"$OUT/py_seqto.txt" 2>&1; "$BIN" --config "$PCFG" --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' >"$OUT/rs_seqto.txt" 2>&1
check "07C-T3 --sequence --to weave texto" "$OUT/py_seqto.txt" "$OUT/rs_seqto.txt"
$PY --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --json >"$OUT/py_seqto.json" 2>&1; "$BIN" --config "$PCFG" --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --json >"$OUT/rs_seqto.json" 2>&1
jsonok "07C-T3 --sequence --to --json" "$OUT/py_seqto.json" "$OUT/rs_seqto.json"
$PY --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --decisions >"$OUT/py_dec.txt" 2>&1; "$BIN" --config "$PCFG" --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --decisions >"$OUT/rs_dec.txt" 2>&1
check "07C-T3 --decisions texto" "$OUT/py_dec.txt" "$OUT/rs_dec.txt"
$PY --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --decisions --json >"$OUT/py_dec.json" 2>&1; "$BIN" --config "$PCFG" --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --decisions --json >"$OUT/rs_dec.json" 2>&1
jsonok "07C-T3 --decisions --json" "$OUT/py_dec.json" "$OUT/rs_dec.json"
$PY --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --decisions --no-collapse >"$OUT/py_dec_nc.txt" 2>&1; "$BIN" --config "$PCFG" --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --decisions --no-collapse >"$OUT/rs_dec_nc.txt" 2>&1
check "07C-T3 --decisions --no-collapse" "$OUT/py_dec_nc.txt" "$OUT/rs_dec_nc.txt"
$PY --sequence 'principal▸a.py:main' --decisions >"$OUT/py_dec_err.txt" 2>&1; pyc=$?
"$BIN" --config "$PCFG" --sequence 'principal▸a.py:main' --decisions >"$OUT/rs_dec_err.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "07C-T3 --decisions sin --to" "$OUT/py_dec_err.txt" "$OUT/rs_dec_err.txt" || { echo "DELTA exit decisions sin to: $pyc vs $rsc"; fail=$((fail+1)); }

# T4: atlas desde superficie y workshop sobre el sintético
$PY --atlas --from door --json >"$OUT/py_atlasfrom.json" 2>&1; "$BIN" --config "$PCFG" --atlas --from door --json >"$OUT/rs_atlasfrom.json" 2>&1
jsonok "07C-T4 --atlas --from door --json" "$OUT/py_atlasfrom.json" "$OUT/rs_atlasfrom.json"
$PY --atlas --workshop --json >"$OUT/py_ws.json" 2>&1; "$BIN" --config "$PCFG" --atlas --workshop --json >"$OUT/rs_ws.json" 2>&1
jsonok "07C-T4 --atlas --workshop --json" "$OUT/py_ws.json" "$OUT/rs_ws.json"
# canvas: datos se compara parseado; el resto byte a byte
canvascmp() { # canvascmp <nombre> <py> <rs>
python3 - "$1" "$2" "$3" <<'EOF'
import json,re,sys
def norm(p):
    s=open(p,encoding="utf-8").read()
    m=re.search(r'<script id="datos">(.*?)</script>', s, re.S)
    if not m: return s
    datos=json.loads(m.group(1).replace("<\\/","</"))
    return s[:m.start(1)] + json.dumps(datos, sort_keys=True, ensure_ascii=False) + s[m.end(1):]
a,b=norm(sys.argv[2]),norm(sys.argv[3])
ok = a==b
print(("ok   " if ok else "DELTA ")+sys.argv[1])
if not ok:
    import difflib
    print("\n".join(list(difflib.unified_diff(a.splitlines(), b.splitlines(), lineterm=""))[:30]))
sys.exit(0 if ok else 1)
EOF
}
canvasok() { out=$(canvascmp "$1" "$2" "$3"); code=$?; echo "$out"
  if [ "$code" = 0 ]; then pass=$((pass+1)); else fail=$((fail+1)); fi }
$PY --atlas --workshop >"$OUT/py_ws.html" 2>&1; "$BIN" --config "$PCFG" --atlas --workshop >"$OUT/rs_ws.html" 2>&1
canvasok "07C-T4 --atlas --workshop html" "$OUT/py_ws.html" "$OUT/rs_ws.html"
$PY --atlas >"$OUT/py_atlas.html" 2>&1; "$BIN" --config "$PCFG" --atlas >"$OUT/rs_atlas.html" 2>&1
canvasok "07C-T4 --atlas html" "$OUT/py_atlas.html" "$OUT/rs_atlas.html"
$PY --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --decisions --html >"$OUT/py_dec.html" 2>&1; "$BIN" --config "$PCFG" --sequence 'principal▸a.py:main' --to 'principal▸a.py:leaf' --decisions --html >"$OUT/rs_dec.html" 2>&1
canvasok "07C-T3 --decisions --html" "$OUT/py_dec.html" "$OUT/rs_dec.html"

# T6: walkthrough (weave) + png por el mismo destino en secuencia
cat > "$OUT/spec.toml" <<'EOF'
title = "Journey"

[[lane]]
id = "l1"
title = "Lane"

[[stage]]
lane = "l1"
title = "Start"
verify = "principal▸a.py:main"

[[stage]]
lane = "l1"
title = "End"
verify = "principal▸a.py:leaf"
EOF
$PY --walkthrough "$OUT/spec.toml" >"$OUT/py_wt.svg" 2>&1; "$BIN" --config "$PCFG" --walkthrough "$OUT/spec.toml" >"$OUT/rs_wt.svg" 2>&1
check "07C-T6 --walkthrough weave" "$OUT/py_wt.svg" "$OUT/rs_wt.svg"
cat > "$OUT/specbad.toml" <<'EOF'
[[lane]]
id = "l1"

[[stage]]
lane = "l1"
title = "Bad"
verify = "no-existe-xyz"
EOF
$PY --walkthrough "$OUT/specbad.toml" >"$OUT/py_wt_bad.txt" 2>&1; pyc=$?
"$BIN" --config "$PCFG" --walkthrough "$OUT/specbad.toml" >"$OUT/rs_wt_bad.txt" 2>&1; rsc=$?
[ "$pyc" = "$rsc" ] && check "07C-T6 --walkthrough no resuelve" "$OUT/py_wt_bad.txt" "$OUT/rs_wt_bad.txt" || { echo "DELTA exit walkthrough: $pyc vs $rsc"; fail=$((fail+1)); }
rm -f "$OUT/w.png"
$PY --walkthrough "$OUT/spec.toml" --png "$OUT/w.png" >"$OUT/py_wtpng.txt" 2>&1; pyc=$?
[ -f "$OUT/w.png" ] && cp "$OUT/w.png" "$OUT/w_py.png" || true
rm -f "$OUT/w.png"
"$BIN" --config "$PCFG" --walkthrough "$OUT/spec.toml" --png "$OUT/w.png" >"$OUT/rs_wtpng.txt" 2>&1; rsc=$?
if [ "$pyc" = "$rsc" ] && diff -q "$OUT/py_wtpng.txt" "$OUT/rs_wtpng.txt" >/dev/null; then
  if [ -f "$OUT/w_py.png" ] || [ -f "$OUT/w.png" ]; then
    if cmp -s "$OUT/w_py.png" "$OUT/w.png"; then echo "ok   07C-T6 --walkthrough --png (stdout y PNG)"; pass=$((pass+1)); else echo "DELTA 07C-T6 --png: PNG distinto"; fail=$((fail+1)); fi
  else echo "ok   07C-T6 --walkthrough --png (sin conversor en ambos)"; pass=$((pass+1)); fi
else echo "DELTA 07C-T6 --png: exit py=$pyc rs=$rsc"; diff "$OUT/py_wtpng.txt" "$OUT/rs_wtpng.txt" | head -5; fail=$((fail+1)); fi

# T1/T6: repo git sintético para --diff y --reindex
DIFFREPO="$(cd "$OUT" && pwd -P)/synthdiff"
rm -rf "$DIFFREPO"; mkdir -p "$DIFFREPO"
cat > "$DIFFREPO/mcview.toml" <<'EOF'
[project]
name = "synth"
root = "."

[roots]
dirs = ["a.py"]
product_dirs = ["a.py"]

[modules]
"Core" = ["a.py"]
EOF
cat > "$DIFFREPO/a.py" <<'EOF'
def main(x):
    return helper(x)


def helper(x):
    a = x + 1
    b = a * 2
    c = b - 3
    return c
EOF
git -C "$DIFFREPO" init -q
git -C "$DIFFREPO" add -A
git -C "$DIFFREPO" -c user.email=t@t -c user.name=t commit -qm base
cat >> "$DIFFREPO/a.py" <<'EOF'


def twin(y):
    a = y + 1
    b = a * 2
    c = b - 3
    return c
EOF
(cd "$DIFFREPO" && python3 "$REPO/mcview.py" --config "$DIFFREPO/mcview.toml" --diff HEAD >"$OUT/py_diff.txt" 2>&1; "$BIN" --config "$DIFFREPO/mcview.toml" --diff HEAD >"$OUT/rs_diff.txt" 2>&1)
check "07C-T1 --diff HEAD texto" "$OUT/py_diff.txt" "$OUT/rs_diff.txt"
(cd "$DIFFREPO" && python3 "$REPO/mcview.py" --config "$DIFFREPO/mcview.toml" --diff HEAD --json >"$OUT/py_diff.json" 2>&1; "$BIN" --config "$DIFFREPO/mcview.toml" --diff HEAD --json >"$OUT/rs_diff.json" 2>&1)
jsonok "07C-T1 --diff HEAD --json" "$OUT/py_diff.json" "$OUT/rs_diff.json"
rm -rf "$DIFFREPO/.mcview"
python3 "$REPO/mcview.py" --config "$DIFFREPO/mcview.toml" --reindex >"$OUT/py_reindex.txt" 2>&1
sed -E -e 's/· [0-9.]+s$/· T/' -e 's/[0-9]+ reparsed/N reparsed/' "$OUT/py_reindex.txt" >"$OUT/py_reindex_n.txt"
rm -rf "$DIFFREPO/.mcview"
"$BIN" --config "$DIFFREPO/mcview.toml" --reindex >"$OUT/rs_reindex.txt" 2>&1
sed -E -e 's/· [0-9.]+s$/· T/' -e 's/[0-9]+ reparsed/N reparsed/' "$OUT/rs_reindex.txt" >"$OUT/rs_reindex_n.txt"
check "07C-T6 --reindex (reparsed/segundos normalizados)" "$OUT/py_reindex_n.txt" "$OUT/rs_reindex_n.txt"

echo "----"; echo "pass=$pass fail=$fail"
[ "$fail" = 0 ]
