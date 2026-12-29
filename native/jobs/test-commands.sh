#!/bin/sh
# Exercise the actual CLI parser, source adapters, dry runs and local exports.
# The caller owns the private disposable database and isolated network.
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
mkdir /fixtures/commands
cd /fixtures/commands
"$RUN" search:refresh:db --dry-run
"$RUN" delete:search:pins --dry-run
if CHRONOPIN_ENV=production "$RUN" init:shebang --dir missing; then exit 1; fi
"$RUN" suggestions:review --dry-run --limit 1
printf '%s\n' '[{"url":"https://example.org/fixture","title":"Offline article","text":"Original text in the fixture."}]' >links.json
"$RUN" wiki:prod export --links links.json --out wiki
grep -q 'Original text' wiki/text/1.json
echo '{"pins":{}}' >empty.json
"$RUN" products:competitors:prod --cache empty.json --out competitors.json
test -s competitors.json
echo '[]' >nothing.json
"$RUN" media:video-thumbs --limit 1 --dry-run
"$RUN" media:manga-scores --file nothing.json --dry-run
"$RUN" media:studio-locations --file nothing.json --dry-run
"$RUN" media:videos --file nothing.json --dry-run
"$RUN" media:twitch --file nothing.json --dry-run
printf '%s\n' '==United States==' '|-' '|rowspan="2"|February 29||National [[Apple]] Day' '|-' '|Pie Day' '|}' '==Another==' >food-days.txt
cat >checkiday-02-29.html <<'HTML'
<h2 class="mdl-card__title-text"><a>Pie Day</a></h2><div class="mdl-card__supporting-text">Observed annually on February 29th</div>
HTML
"$RUN" specialty-days:build --date 02-29 --out specialtyDays.json --fixtures .
grep -q 'Pie Day' specialtyDays.json
echo '{"Pie Day":["Bake pies"]}' >specialtyTraditions.json
"$RUN" specialty-days:translate --catalog . --locale fr --dry-run
"$RUN" specialty-days:traditions --catalog . --locale fr --dry-run
"$RUN" specialty-days:traditions-generate --catalog . --dry-run
echo '{"selected":[{"text":"The research mission began.","year":1904,"pages":[{"content_urls":{"desktop":{"page":"https://en.wikipedia.org/wiki/Fixture"}}}]}]}' >selected-02-29.json
echo '{"events":[]}' >events-02-29.json
"$RUN" on-this-day:build --date 02-29 --out history.json --fixtures .
grep -q 'research mission' history.json
mkdir icons
"$RUN" favicon:build --out icons
test -s icons/favicon.ico
echo '{"features":[{"properties":{"time":0,"type":"earthquake","url":"https://earthquake.usgs.gov/123","mag":6.1,"place":"22 km NW of Coast"},"geometry":{"coordinates":[-60.1,30.2,4.3]}}]}' >earthquakes.json
echo '{"results":[{"id":"example-id","net":"2030-04-08T05:30:00Z","net_precision":{"id":3},"pad":{"latitude":"28.5","longitude":"-80.3"},"name":"Rocket | Starlink","launch_service_provider":{"name":"SpaceX"},"rocket":{"configuration":{"name":"Rocket"}}}]}' >launches.json
echo '[]' >tv.json
echo '{"studies":[]}' >trials.json
echo '{"extract":"The tournament is scheduled to take place from 1 July to 8 July 2027."}' >tournament-0.json
echo '{"coordinates":{"lat":-26.13,"lon":28.05}}' >venue-0.json
echo '<table><tr><td>2027 Aug 02</td><td>10:07:00</td><td>Total</td><td>136</td><td>1.1</td><td>6m23s</td><td>N. America <strong>[Total: Egypt, Spain]</strong></td></tr></table>' >decade-2021.html
echo "Greatest Eclipse: Time = 10:05:00 Lat = 25 30.3'N Long = 033 11.0'E Path Width = 120 km" >path-2027-08-02.html
"$RUN" earthquakes --fixtures . --dry-run --out quakes.json
"$RUN" launches:upcoming --fixtures . --dry-run --out launches-plan.json
"$RUN" spacex:launches --fixtures . --dry-run --out spacex-plan.json
"$RUN" tv:premieres --fixtures . --dry-run --out tv-plan.json
"$RUN" health:trials --fixtures . --dry-run --out trials-plan.json
"$RUN" sports:tournaments --limit 1 --fixtures . --dry-run --out tournament-plan.json
grep -q '2027 Cricket World Cup' tournament-plan.json
"$RUN" astronomy:eclipses --decades 2021 --from 2027-01-01 --fixtures . --dry-run --out eclipses.json
grep -q 'Total Solar Eclipse Crosses Egypt' eclipses.json
"$RUN" places:resolve --ids 350021 --fixtures . --limit 0 --dry-run
"$RUN" places:refresh --ids 350021 --fixtures . --limit 0 --dry-run
"$RUN" events:refresh --ids 350021 --fixtures .. --export events.json
grep -q '350021' events.json
SCRIPT
