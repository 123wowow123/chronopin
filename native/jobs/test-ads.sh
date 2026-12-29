#!/bin/sh
# Called only by test.sh with its disposable DB and offline CLI.
sql <<'SQL'
INSERT INTO "Pin"(id,"userId",title,"sourceUrl","utcStartDateTime")
 VALUES(360051,17,'Winter holiday','https://example.org/ad-case','2026-12-25');
SELECT setval(pg_get_serial_sequence('"PinAd"','id'),(SELECT max(id)+1 FROM "PinAd"),false);
SELECT setval(pg_get_serial_sequence('"HolidayAd"','id'),coalesce((SELECT max(id)+1 FROM "HolidayAd"),1),false);
SELECT setval(pg_get_serial_sequence('"ProductAd"','id'),coalesce((SELECT max(id)+1 FROM "ProductAd"),1),false);
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
cd /fixtures
mkdir -p ad-pages
cat >ad-pages/B0ZZF12345.html <<'HTML'
<span id="productTitle">Winter tree ornament</span>
<a id="bylineInfo">Visit the Garden Store</a>
<div id="twister-plus-buying-options-price-data">{"desktop_buybox_group_1":[{"priceAmount":19.50}]}</div>
<i id="acrPopover" title="4.5 out of 5 stars"></i>
<span id="acrCustomerReviewText" aria-label="124 Reviews"></span>
<img id="landingImage" src="https://m.media-amazon.com/images/I/ZZ-test.jpg">
<div id="availability">Only 2 left in stock</div>
HTML
url='https://www.amazon.com/dp/B0ZZF12345?tag=ignore'
"$RUN" ads:products add "$url" Christmas --dir ad-pages | grep 'left:2'
"$RUN" ads:pin add 360051 "$url" --dir ad-pages | grep 'brandMatchesPin'
"$RUN" ads:holiday add christmas "$url" --dir ad-pages | grep '"tier"'
"$RUN" ads:holiday coverage | grep christmas
"$RUN" ads:holiday fill --holiday christmas --dir ad-pages | grep 'lacking'
"$RUN" ads:pin movies --ids 360051 --dir ad-pages
"$RUN" ads:products check --all --dir ad-pages | grep '"ok": 1'
"$RUN" ads:holiday check --all --dir ad-pages | grep '"ok": 1'
echo '<p>Incomplete</p>' > ad-pages/B0ZZF12345.html
"$RUN" ads:pin check --all --dir ad-pages | grep '"unread": [1-9]'
"$RUN" ads:pin list 360051 | grep '"status": "ok"'
touch ad-pages/B0ZZF12345.404
"$RUN" ads:pin check --all --dir ad-pages | grep '404'
"$RUN" ads:pin list 360051 | grep '"status": "broken"'
"$RUN" ads:holiday remove christmas B0ZZF12345
"$RUN" ads:pin remove 360051 B0ZZF12345
SCRIPT
sql -c "DELETE FROM \"ProductAd\" WHERE asin='B0ZZF12345'"
