#!/bin/bash
# Comparador T-RUST-07 (acceptance 1): corre Python y Rust sobre los casos del
# recorte M-179 y reporta. Uso: `bash crates/cli/compare.sh [dir-salida]`
# desde la raíz del repo. Sale 0 solo si no hay deltas sin declarar.
#
# Normaliza lo volátil (segundos de cada corrida) y compara byte a byte todo
# lo demás. Deltas declarados (causa en el reporte T-RUST-07):
#   D1 T1 texto: falta la sección REDUNDANCY (sin huellas Python en Rust).
#   D2 T1 --json: "duplicates" es null (misma causa).
#   D3 --orient: paridad contra `--no-twins` (ALREADY EXISTS fuera, misma causa).
#   D4 --sequence --to: literal «--to» needs the workspace weave (sin weave).
#   D5 --sequence 'principal▸main': no resuelve sin weave (misma causa).
#   D6 config ausente: la ruta del traceback Python es volátil (se compara el
#      código y la última línea del mensaje en el caso --exists, fuera).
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
jsoncmp() { # jsoncmp <nombre> <py> <rs>
python3 - "$1" "$2" "$3" <<'EOF'
import json,sys
nombre=sys.argv[1]; py=json.load(open(sys.argv[2])); rs=json.load(open(sys.argv[3]))
worst=[0.0]
def walk(a,b,at):
    if isinstance(a,dict) and isinstance(b,dict):
        if sorted(a)!=sorted(b): return [f"{at}: claves {sorted(a)} vs {sorted(b)}"]
        bad=[]
        for k in a: bad+=walk(a[k],b[k],f"{at}.{k}")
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
{ echo "exit py=$pyc rs=$rsc"; } | grep -q . || true
[ "$pyc" = "$rsc" ] || { echo "DELTA exit summary: py=$pyc rs=$rsc"; fail=$((fail+1)); }
# quita la sección REDUNDANCY completa (D1) y compara el resto
awk '/REDUNDANCY/{stop=1} /Detail:/{stop=0} !stop' "$OUT/py_sum.txt" | norm_time >"$OUT/py_sum_cut.txt"
norm_time <"$OUT/rs_sum.txt" >"$OUT/rs_sum_n.txt"
check "T1 resumen (sin REDUNDANCY, D1)" "$OUT/py_sum_cut.txt" "$OUT/rs_sum_n.txt"
python3 mcview.py --json >"$OUT/py_sum.json" 2>&1
"$BIN" --json >"$OUT/rs_sum.json" 2>&1
python3 - "$OUT/py_sum.json" "$OUT/rs_sum.json" <<'EOF' >"$OUT/json_sum.diff" 2>&1
import json,sys
py=json.load(open(sys.argv[1])); rs=json.load(open(sys.argv[2]))
bad=[]
if sorted(py)!=sorted(rs): bad.append(f"claves: {sorted(py)} vs {sorted(rs)}")
for k in ("project","symbols","roots","runtime_window_min"):
    if py.get(k)!=rs.get(k): bad.append(f"{k}: {py.get(k)!r} vs {rs.get(k)!r}")
if py.get("levels")!=rs.get("levels"): bad.append("levels difieren")
if not (py.get("seconds")!=rs.get("seconds") or True): bad.append("seconds?!")
if rs.get("duplicates") is not None: bad.append("duplicates debe ser null (D2)")
print("ok   T1 --json (claves+valores salvo seconds/D2)" if not bad else "DELTA "+" | ".join(bad))
EOF
cat "$OUT/json_sum.diff"
grep -q '^ok' "$OUT/json_sum.diff" && pass=$((pass+1)) || fail=$((fail+1))

# T2
python3 mcview.py --map >"$OUT/py_map.txt" 2>&1; "$BIN" --map >"$OUT/rs_map.txt" 2>&1
check "T2 --map" "$OUT/py_map.txt" "$OUT/rs_map.txt"
python3 mcview.py --map --json >"$OUT/py_map.json" 2>&1; "$BIN" --map --json >"$OUT/rs_map.json" 2>&1
jsonok "T2 --map --json (D8 si solo ulp)" "$OUT/py_map.json" "$OUT/rs_map.json"
for t in orient sequence; do :; done
python3 mcview.py --orient Vistas --no-twins >"$OUT/py_orient.txt" 2>&1; "$BIN" --orient Vistas >"$OUT/rs_orient.txt" 2>&1
check "T2 --orient Vistas (paridad --no-twins)" "$OUT/py_orient.txt" "$OUT/rs_orient.txt"
# Delta declarado twins: el default de Python solo agrega ALREADY EXISTS.
python3 mcview.py --orient Vistas >"$OUT/py_orient_tw.txt" 2>&1
python3 - "$OUT/py_orient.txt" "$OUT/py_orient_tw.txt" <<'EOF'
import difflib,sys
a=open(sys.argv[1]).readlines(); b=open(sys.argv[2]).readlines()
ops=difflib.SequenceMatcher(None,a,b).get_opcodes()
ins=[(j1,j2) for tag,_,_,j1,j2 in ops if tag=="insert"]
ok=all(t in ("equal","insert") for t,_,_,_,_ in ops) and any("ALREADY EXISTS" in "".join(b[j1:j2]) for j1,j2 in ins)
print("ok   twins: default solo agrega ALREADY EXISTS" if ok else f"DELTA twins: {ops}")
sys.exit(0 if ok else 1)
EOF
[ $? = 0 ] && pass=$((pass+1)) || fail=$((fail+1))
python3 mcview.py --orient Vistas --no-twins --json >"$OUT/py_orient.json" 2>&1; "$BIN" --orient Vistas --json >"$OUT/rs_orient.json" 2>&1
jsonok "T2 --orient --json (D8 si solo ulp)" "$OUT/py_orient.json" "$OUT/rs_orient.json"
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

echo "----"; echo "pass=$pass fail=$fail"
[ "$fail" = 0 ]
