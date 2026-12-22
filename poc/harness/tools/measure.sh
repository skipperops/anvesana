#!/bin/sh
# Records 30 cold child-process samples plus warm/size measurements.
set -eu
OUT="${1:-/tmp/opencode/evidence/measurements_final.json}"
DIR=$(dirname "$OUT")
TMP="$DIR/measure_cold_samples.txt"
: > "$TMP"
i=1
while [ "$i" -le 30 ]; do
  node "$(dirname "$0")/measure-cold.mjs" ta >> "$TMP"
  node "$(dirname "$0")/measure-cold.mjs" tb >> "$TMP"
  i=$((i + 1))
done
node "$(dirname "$0")/measure.mjs" "$OUT" > /dev/null
python3 - "$OUT" "$TMP" <<'PY'
import json, sys
out_path, samples_path = sys.argv[1], sys.argv[2]
d = json.load(open(out_path))
samples = {'ta': [], 'tb': []}
for line in open(samples_path):
    r = json.loads(line)
    samples[r['target']].append(r)
def summary(rows, field):
    xs = [r[field] for r in rows]
    s = sorted(xs)
    return {'n': len(xs), 'median_ms': s[len(s)//2], 'p95_ms': s[min(len(s)-1, int(0.95*len(s)))], 'min_ms': min(xs), 'max_ms': max(xs), 'samples_ms': xs}
def memory(rows, field):
    xs = [r.get(field, 0) for r in rows]
    s = sorted(xs)
    return {'n': len(xs), 'median': s[len(s)//2], 'min': min(xs), 'max': max(xs), 'samples': xs}
d['TA_cold'] = summary(samples['ta'], 'cold_ms')
d['TB_cold'] = summary(samples['tb'], 'cold_ms')
d['TA_memory'] = {'rss_kb': memory(samples['ta'], 'rss_kb'), 'wasm_memory_bytes': memory(samples['ta'], 'wasm_memory_bytes'), 'note': 'Fresh child process after init + exec; includes Node baseline RSS.'}
d['TB_memory'] = {'rss_kb': memory(samples['tb'], 'rss_kb'), 'wasm_memory_bytes': memory(samples['tb'], 'wasm_memory_bytes'), 'note': 'Fresh Node WASI child process after init + exec; includes Node baseline RSS.'}
json.dump(d, open(out_path, 'w'), indent=2)
print(json.dumps({k: (v if k not in ('samples_ms',) else '...') for k, v in d['TA_cold'].items()}))
print(json.dumps({k: (v if k not in ('samples_ms',) else '...') for k, v in d['TB_cold'].items()}))
PY
