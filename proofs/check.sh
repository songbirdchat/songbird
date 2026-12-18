#!/bin/sh
# ProVerif also exits successfully for an inconclusive query. Check every
# result, including the deliberate disclosure and reachability controls.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -f "$tmp/run" "$tmp/results" "$tmp/expected"; rmdir "$tmp"' EXIT
for model in hybrid-step sealed sender-choice; do
    "${PROVERIF:-proverif}" "$model.pv" > "$tmp/run" || { cat "$tmp/run"; exit 1; }
    grep '^RESULT ' "$tmp/run" >> "$tmp/results"
done
cat > "$tmp/expected" <<'RESULTS'
RESULT not attacker(dhHidden[]) is true.
RESULT not attacker(kemHidden[]) is true.
RESULT not attacker(control[]) is false.
RESULT not attacker(sender[]) is true.
RESULT not attacker(payload[]) is true.
RESULT event(accepted(a_1,m_1,h_1)) ==> event(sent(a_1,m_1,h_1)) is true.
RESULT not event(accepted(a_1,m_1,h_1)) is false.
RESULT Observational equivalence is true.
RESULTS
diff -u "$tmp/expected" "$tmp/results"
cat "$tmp/results"
