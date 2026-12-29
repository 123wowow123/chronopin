#!/bin/sh
# Read-only plus in-memory SSE subscriptions, against the populated local Chronopin snapshot. Requires curl and jq.
set -eu
port=${1:-13923}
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
for wiki in people/1 companies/1 committees/HLIG trade-filings/executive/038F222E7B084F8C85258E3F002DB296; do
 check "$wiki/wiki" 'has("files")'
done
check people/1310/holdings '.portfolios|type=="array"'
check people/1/trade-watch '.watching==false'
check people/trade-watch '.watching==false'
check traders/recent '.locked and (.signedIn|not)'
check traders/nobody '.locked'
check trades/recent '.notifications|type=="array"'
check trades/high-volume?symbols=AAPL '.unchecked==["AAPL"]'
check trades/outlook 'has("picks")'
check trades/search-interest?symbols=AAPL 'has("series")'
check industry-forecasts?slugs=ai-labour-footprint 'type=="array"'
check pins/62/players 'type=="array"'
check pins/thread/1558 '.pins|length>0'
check pins/1/related 'type=="array"'
check pins/week-ahead 'has("watched")'
check pins/hazards 'has("shapes")'
check pins/1/stocks 'has("stocks")'
check pins/highlights 'has("trending")'
check jinsei 'has("leaders")'
check 'music/playlist' '.playlist|length==411'
check 'music/playlist?albumId=not-present' '.tracks==[]'
check 'pins/1/earnings-trends' 'has("trends")'
check viewer-country 'has("country")'
check 'place/search?q=x' '.==[]'
status 'place?tz=UTC' 204
status 'weather?lat=93&lon=20' 400
status 'weather?tz=UTC' 204
status 'music/preview/bad-id' 404
status 'pins/2147483647/weather' 404
status pins/1/series 204
status pins/1/place 204
status pins/1/shop 204
status pins/1/time-horizon 502
status stocks/AAPL/hurdle 403
check valuation-maps/nobody '.locked==true'
for path in pins/1/sources pins/1/okf pins/1/thread-suggestion youtube/transcript podcasts/transcript; do status "$path" 401; done
status pins/4980/series 502
status pins/1/model-chart 502
status pins/1/eci-chart 502
status pins/1/param-chart 502
for feed in tag/ai company/apple thread/1558;do
  request -f "$base/calendar/$feed.ics" | grep '^END:VCALENDAR' >/dev/null
done
status calendar/unknown/test.ics 404
check "pins/autocomplete?q=Tag%3Aconf" '.tags | any(.name=="Confirmed")'
check "pins/autocomplete?q=Company%3AApp" '.companies|length>0'
check "pins/autocomplete?q=misconduct%3A%3E3" '.people|length>0'
check "pins/autocomplete?q=Hallow" '.holidays|any(.name=="Halloween")'
check "pins/autocomplete?q=Solstice" '.holidays|any(.kind=="astronomy")'
for view in top upcoming discounts iconic courts trucks new; do
 check "restaurants/guide?region=san-diego&view=$view" 'has("details") and (.items|length)<=25 and (.total>=0)'
done
status 'restaurants/guide?region=unknown&view=top' 404
status 'restaurants/guide?region=san-diego' 400
check push 'has("publicKey")'
for path in place/autocomplete place/reverse podcasts/search pins/duplicates pins/1/duplicates pins/1/ai-feedback own-tickers move-alerts people/sidebar pins/1/subthread pins/sentiments; do status "$path" 401; done
status stocks/AAPL 404
status pins/1/trend 204
status ebay/account-deletion 400
request -N --max-time 4 "$base/live" 2>/dev/null | (
 while read -r event data; do
  if test "$event" = data:; then
   id=$(printf '%s' "$data" | jq -er '.id|select(test("^[0-9a-f-]{36}$"))')
   for kind in odds stocks; do
    test "$(request -o /dev/null -w '%{http_code}' -X PUT -H 'Content-Type: application/json' -d '{"pins":[1]}' "$base/live/$id/$kind")" = 204
   done
   exit 0
  fi
 done
 exit 1
)
echo "Checked $n response bodies, status codes and live subscriptions"
