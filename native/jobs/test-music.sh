#!/bin/sh
# Source from test.sh after its disposable CLI and SQL services are ready.
# Uses the existing development admin fixture and no external resources.
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
cd /fixtures
mkdir music-fixtures
cd music-fixtures
cat >songs.json <<'SONGS'
[{"id":"xx-2024-1","year":2024,"rank":1,"title":"Mixtape","artist":"Example & Guest","chartName":"Test Singles","country":"Test Country","countryCode":"XX","continent":"Asia","sourceUrl":"https://test.example/offline-chart","genres":["Pop","pop"],"releaseDate":"2024-04-01","summary":"A reviewed entry.","artworkUrl":"https://test.example/cover.jpg"}]
SONGS
cp songs.json wave4Enriched.json
echo '{"xx-2024-1":{"youtubeId":"abcdefg-123"}}' >musicYoutubeMap.json
echo '{"xx-2024-1":"https://test.example/song.m4a"}' >musicAudioPreviews.json
echo '{"example":{"code":"SG"}}' >originOverrides.json
echo '{"xx-2024-1":"unverifiable"}' >musicAuditVerdicts.json
echo '[{"url":"https://test.example/offline-chart","kind":"web","title":"Test Singles","generatedBy":"process:offline-fixture","wiki":{"title":"Local example chart","body":"A citation.","summary":"Summary","tags":["pop"]}}]' >musicWikis.json
env -u DATABASE_URL "$RUN" music:catalog --dir . --file songs.json --waves 4 --enrich --bundle release | grep '1 songs, 1 previews, 1 videos'
env -u DATABASE_URL "$RUN" music:drafts --dir . --file release/music.json.gz --out drafts.json
grep 'Unverified chart claim' drafts.json
"$RUN" music:seed --dir . --file release/music.json.gz --user-id 17 | grep '1 initially missing'
"$RUN" music:seed --dir . --file release/music.json.gz --user-id 17 --out mapped.json --apply | grep '1 mapped, 1 initially missing, 2 media'
"$RUN" music:seed --dir . --file release/music.json.gz --user-id 17 --apply | grep '1 mapped, 0 initially missing, 0 media'
"$RUN" music:media --dir . --file release/music.json.gz --user-id 17 --apply | grep '0 media'
"$RUN" music:wikis --dir . --file release/music.json.gz --user-id 17 --apply | grep '1 wikis'
"$RUN" music:wikis --dir . --file release/music.json.gz --user-id 17 --apply | grep '0 wikis'
"$RUN" music:catalog --dir . --file release/music.json.gz --map mapped.json --out final.json
grep '"originCountry": "Singapore"' final.json
grep '"pinId"' final.json
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "Pin" p JOIN "PinMedium" m ON m."pinId"=p.id WHERE p."sourceUrl"=$$https://test.example/offline-chart$$')" = 2 ]
[ "$(sql -c 'SELECT count(*) FROM "SourceWiki" WHERE title=$$Local example chart$$')" = 1 ]
