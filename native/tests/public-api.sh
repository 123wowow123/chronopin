#!/bin/sh
# GET only, against the populated local Chronopin snapshot. Requires curl and jq.
set -eu
port=${1:-13704}
case "$port" in *[!0-9]*) exit 2 ;; esac
base="http://127.0.0.1:$port/api"
request() { curl -q --noproxy '*' --max-time 30 -sS "$@"; }
n=0
check() {
    request -f --cookie "tz=America%2FNew_York" "$base/$1" | jq -es "length == 1 and (.[0] | ($2))" >/dev/null || {
        echo "Unexpected response for GET /api/$1" >&2
        exit 1
    }
    n=$((n + 1))
}
status() {
    test "$(request -w '%{http_code}' -o /dev/null "$base/$1")" = "$2" || {
        echo "Expected $2 for GET /api/$1" >&2
        exit 1
    }
}
for pair in 796/aircraft-performance 1962/candidates 14000/car-performance 1/competitors \
    1/critic-reviews 20919/dam 135/datacenter 2455/dining 2838/energy 251/event-info \
    105/factory 1955/forecast 62/game-info 20204/game-performance 15214/gas-car-performance \
    520/hotel 1796/llm-performance 234/market-impact 1805/model-training 1949/outcome-photos \
    115/performance 20/power 2108/pro-tips 105/project 105/purpose 1/sales 1648/site-shape \
    3200/taste 19632/video-performance
do
    check "pins/$pair" '(type == "object" or type == "array") and length > 0'
done
for path in companies people companies/1/parent companies/1/executives pins/1/comment \
    pins/1/photos pins/popular-queries; do
    check "$path" 'type == "array"'
done
check people/1 '.id == 1'
check people/1/trades '.personId == 1 and (.trades | type == "array")'
check people/1/campaigns '.personId == 1 and (.cycles | type == "array")'
check pins/1/reviews '.summary.count >= 0 and (.reviews | type == "array")'
check 'pins/review-summaries?ids=1' 'type == "object"'
check 'dates?start=2026-01-01&end=2026-02-01' '.queryCount == (.dateTimes | length)'
check dams '.totals.count > 0'
check 'pins/map?from=2026-01-01&to=2026-01-02' '.pins | type == "array"'
check 'pins.geojson?from=2026-01-01&to=2026-01-02' '.type == "FeatureCollection"'
check pins/tag-counts 'type == "array"'
check pins/place-counts 'has("city") and has("country")'
check 'main/day?day=2026-01-01&tz=America/New_York&near=40,-74&within=50mi' '.count >= 0 and .count <= 500'
check 'cultural-days?year=2026&lang=es' '.["2026-11-26"][0].name == "Thanksgiving"'
check 'specialty-days?lang=fr' '.["09-13"][0].label | length > 0'
check specialty-days/09-13 '.monthDay == "09-13"'
check on-this-day '.["01-01"].text | length > 0'
check on-this-day/02-29 '.label == "February 29" and (.years | type == "array")'
check 'pins/map?q=pin:20919&near=0,0&f=watch' '.pins[0].id == 20919'
check 'pins/map?q=pin:20919%20within:me&near=0,0' '.pins | length == 0'
check 'pins/tag-counts?q=pin:20919%20tag:%22No%20such%20tag%22' 'any(.[]; .count == 1)'
status dates 400
status 'main/day?day=2026-01-01&tz=bogus' 400
status 'cultural-days?year=2101' 400
status 'specialty-days/13-01' 400
status 'on-this-day/02-30' 404
echo "Passed $n public read checks and 5 invalid-request checks"
