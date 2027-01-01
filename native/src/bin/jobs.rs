// Standalone administrative CLI. No web process or package manager required.
use serde_json::{Value, json};
#[path = "jobs/annual.rs"]
mod annual;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};
use tokio_postgres::{Client, NoTls};

// Shared by multiple commands. Import each source once per executable.
#[path = "../pages/activity.rs"]
mod activity_data;
#[path = "../pages/ads/identity.rs"]
mod ad_identity;
#[path = "jobs/releases.rs"]
mod model_releases;
#[path = "../media/remote.rs"]
mod remote_media;
#[path = "../author/rubric_values.rs"]
mod rubric_values;
#[path = "../pages/source_wiki.rs"]
mod source_wiki;

#[path = "jobs/checks.rs"]
mod checks;
#[path = "jobs/china_ranges.rs"]
mod china_ranges;
#[path = "jobs/migration.rs"]
mod migration;
#[path = "jobs/operations.rs"]
mod operations;

#[path = "jobs/tables.rs"]
mod tables;

#[path = "jobs/references.rs"]
mod references;

#[path = "jobs/maintenance.rs"]
mod maintenance;

#[path = "jobs/calendar.rs"]
mod calendar;
#[path = "jobs/entertainment.rs"]
mod entertainment;
#[path = "jobs/filings.rs"]
mod filings;
#[path = "jobs/models.rs"]
mod models;
#[path = "jobs/predicted.rs"]
mod predicted;
#[path = "jobs/prequels.rs"]
mod prequels;
#[path = "jobs/publish.rs"]
mod publish;
#[path = "jobs/remote_admin.rs"]
mod remote_admin;
#[path = "jobs/research.rs"]
mod research;
#[path = "jobs/rubrics.rs"]
mod rubrics;
#[path = "jobs/sentiment.rs"]
mod sentiment;
#[path = "jobs/sources.rs"]
mod sources;

#[path = "jobs/seeds.rs"]
mod seeds;

#[path = "jobs/daily.rs"]
mod daily;

#[path = "jobs/people.rs"]
mod people;

#[path = "jobs/media.rs"]
mod media;

#[path = "jobs/tags.rs"]
mod tags;

#[path = "jobs/activities.rs"]
mod activities;
#[path = "jobs/ads.rs"]
mod ads;
#[path = "jobs/committees.rs"]
mod committees;
#[path = "jobs/companies.rs"]
mod companies;
#[path = "jobs/restaurants.rs"]
mod restaurants;
#[path = "jobs/source_cli.rs"]
mod source_cli;
#[path = "jobs/traders.rs"]
mod traders;
#[path = "jobs/translations.rs"]
mod translations;
#[path = "jobs/user_wiki.rs"]
mod user_wiki;
#[path = "jobs/wiki.rs"]
#[allow(dead_code)]
mod wiki;
#[path = "jobs/wiki_cli.rs"]
mod wiki_cli;

#[path = "jobs/corporate.rs"]
mod corporate;
#[path = "jobs/diagnostics.rs"]
mod diagnostics;
#[path = "jobs/geodata.rs"]
mod geodata;
#[path = "jobs/hospitality.rs"]
mod hospitality;
#[path = "jobs/imports.rs"]
mod imports;
#[path = "jobs/industry.rs"]
mod industry;
#[path = "jobs/music.rs"]
mod music;
#[path = "jobs/people_extra.rs"]
mod people_extra;
#[path = "jobs/power.rs"]
mod power;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Flags = BTreeMap<String, String>;

const USAGE: &str = r#"jobs <command> [options]
  warm --base URL [--dry-run]
  db:pull-prod --file DUMP --target LOCAL_DATABASE [--yes]
  db:dump-local --file NEW_DUMP --target LOCAL_DATABASE
  thumbs:push [--dir SOURCE_DIR] (--to TARGET_DIR | --azure ACCOUNT) [--apply]
  create:db [--reset]                 Apply numbered SQL files and seed migration 0148
  db:reset                            Recreate the development schema
  db:check-pin-cache [--rebuild|--fix]
  db:check-estimated-location         Exercise the trigger in a rolled-back transaction
  music:catalog | music:drafts | music:seed | music:media | music:wikis [see native/jobs/MUSIC.md]
  routes:course-line | routes:osm-line | routes:osm-route | routes:race-circuits | routes:prod [--out FILE] [--apply]
  boundaries:fetch --group angola|ballot-jurisdictions|large2|large4|spain|us-redraws [--only FILES --fixtures DIR --dir DIR --out FILE --apply]
  boundaries:centres --manifest FILE [--out FILE --apply]
  boundaries:research-wikis [--file FILE --out FILE --apply]
  boundaries:import --manifest FILE [--fixtures DIR --out FILE] [--apply]
  events:earthquakes | events:storms | events:storm-imagery | events:gdacs | events:volcanoes [--fixtures DIR --out FILE] [--apply --base ORIGIN]
  restaurants:audit-guides | restaurants:backfill-media | restaurants:check-fallback | restaurants:dining-reviews | restaurants:import-guide
  restaurants:menu-reviews | restaurants:merge-guides | restaurants:repair-specials | restaurants:upload-dishes | restaurants:upload-pins | restaurants:upload-specials
  activities:sync-fixes | places:geocode-missing | hotels:seed-budget-friendly-resorts | hotels:expand-travel-shelves
  hotels:resort-rubrics | hotels:resort-reviews
  power:epoch | power:backfill | power:campuses | power:seed | power:wikis [see native/jobs/POWER.md]
  power:titles | power:normalize | power:cooling | power:plant-shapes | power:site-shapes | power:export [--ids IDS --file FILE --out FILE --apply]
  construction:status | construction:research | construction:power | construction:dams
  construction:estimates | construction:timelines | construction:media | power:nuclear [--manifest FILE --ids IDS --out NEW_FILE]
  construction:titles | construction:apply [--file FILE --apply]
  jobs:restore-series | jobs:restore-credits | jobs:thin-drafts --file FILE --ids IDS [--apply]
  products:batch --batch KEY [--user-id ID --limit N --out FILE --apply]
  products:pictures-load | products:review-replay [--file FILE --apply]
  jobs:check-outlook RUN_ID OUTLOOK_JSON
  company:hub-draft NAME [rules.json]
  company:media --batch founding|cisco --input DIR --prefix URL [--dir DIR] [--ids A,B] [--alternate|--map FILE] [--apply]
  ads:audit-relevance
  models:personality [--out FILE] [--apply]
  earnings:annual --out FILE
  data:china-ranges --file FILE --out FILE
  markets:mirror-photos --ids IDS --input DIR --public-url URL [--cache FILE|--base URL --token-file FILE] [--out FILE --apply]
  markets:contenders --batch eurovision|jayz|spotify [--pin ID --input DIR --dir STORE --public-url URL --out FILE --apply]
  models:perf-tiles --file FILE [--apply]
  products:review-dates --audit FILE --output FILE
  restaurants:import-special-menu --file FILE [--out FILE]
  products:picture-sheets --input DIR [--only FILE]
  products:picture-gather --input DIR --file FILE
  markets:outcome-photos | products:picture-upload --file FILE --input DIR --public-url URL [--dir DIR --apply]
  products:review-audit [--out NEW_FILE]
  summarize:dump --out NEW_FILE | summarize:set --pin ID --file PATH [--apply]
  tags:product-lifecycle | hardware:perf | hotels:prices | factories:capability [--file FILE] [--apply]
  sales:rows --file FILE | sales:cars --dir DIR | products:blurbs --file FILE [--apply]
  create:data [--only public|calendar|translations|sources|stocks|people|private] [--dir PATH]
  db:refresh | init:shebang [--dir PATH]
  Seed commands accept --pinfile FILE, --translationfile FILE and other overrides in native/jobs/README.md
  backup:data [--only public|translations|sources|stocks|people|private] [--calendar-dir DIR] --dir NEW_DIRECTORY
  backup:tables [--dir PATH] [--only A,B] [--restore]
  references:list [--below 2] [--batch 0 --of 1] [--out PATH]
  references:reasoning:list [--batch 0 --of 1] [--out PATH]
  references:reasoning:apply --file PATH | --items JSON
  references:apply --id ID [--time-zone IANA] --file PATH | --refs JSON
  people:apply | people:gap FILE... [--dry-run]
  people:apply --prod --base URL [--only SLUG,SLUG] [--token-file FILE] [--dry-run]
  people:radar FILE... [--skip-hosts A,B] [--dry-run]
  people:sweep --out DIRECTORY [--date YYYY-MM-DD] FILE... [--dry-run]
  people:link-pins [--dry-run]
  people:notes FILE... [--topic legal] [--date YYYY-MM-DD] [--coverage partial] [--dry-run]
  people:assess | people:add-assessed FILE... [--dry-run]
  people:oge-transcribed [--person NAME] [--file PATH] [--dry-run]
  people:terms [--apply] [--dir PATH]
  people:terms and people:oge-transcribed accept --prod (--base URL --token-file FILE | --people-file PREVIEW.json --dry-run)
  people:netizen-avatars [--save] [--file FILE] [--dir LOCAL_DIR] [--prefix PUBLIC_URL]
  people:netizens [--save] [--file FILE]
  people:wiki [--all|--id ID] [--sources --limit N] [--out DIR] [--dry-run]
  thumbs:pull [--restaurants] [--dir LOCAL_DIR] [--dry-run]
  thumbs:small [--dir LOCAL_DIR] [--dry-run]
  thumbs:cards [--pin-ids A,B] [--dir LOCAL_DIR] [--dry-run]
  activities:photos [--catalog DATA_DIR] [--dir LOCAL_DIR] [--prefix PUBLIC_URL] [--dry-run]
  activities:photos:import FILE... [--catalog DATA_DIR] [--dir LOCAL_DIR] [--prefix PUBLIC_URL] [--dry-run]
  images:prepared [--prefix root|FOLDER] [--limit N] [--dir LOCAL_DIR] [--dry-run] [--prune]
  industry:forecasts [--dir PATH] [--dry-run]
  industry:btos [--file National.xlsx] [--dry-run]
  industry:ramp | industry:ornn [--file JSON_PATH] [--dry-run]
  ads:products list | stock | add URL [CATEGORY ...] | check [--all]
  ads:pin | ads:holiday add ID URL | check [--all]
  ads:holiday coverage | fill [--holiday ID]
  ads:pin movies [--ids ID,ID] [--max N]
    Listing commands accept --dir DIR for offline Amazon HTML.
  ads:pin | ads:holiday list ID | remove ID ASIN
  ads:pin | ads:holiday titles [--apply PATH | --export NEW_PATH] [--locale A,B] [--limit N]
  translations:sync [--pin ID [--force]] [--locale A,B] [--limit N] [--export NEW_PATH | --dry-run]
  translations:sync --apply FILE
  traders:seed [--file PATH] [--prices] [--dry-run]
  companies:logos [--id ID] [--all] [--file FILE] [--dry-run]
  companies:describe [--id ID] [--all] [--file FILE] [--dry-run]
  companies:local-names [--id ID] [--all] [--file FILE] [--dry-run]
  companies:sentiment [--products] [--limit N] [--workers N] [--dry-run|--export FILE|--apply FILE|--responses FILE]
  companies:sentiment --prod [--base URL --token-file FILE ...|--needed FILE] [--send|--export FILE]
  comments:sentiment [--limit N] [--workers N] [--dry-run|--export FILE|--apply FILE|--responses FILE]
  reviews:sentiment [--limit N] [--workers N] [--dry-run|--export FILE|--apply FILE|--responses FILE]
  players:backfill --plan PATH|--apply PATH [--cache PATH]
  games:info [--apply] [--pin ID | --ids ID,ID] [--cache PATH] [--pause MS] [--out FILE]
  merchants:steam [--apply] [--pin ID | --ids ID,ID] [--cache PATH] [--pause MS] [--out FILE]
  products:taste [--apply] [--file PATH] [--out PATH]
  products:carperf [--dry] [--file PATH] [--out PATH]
  restaurants:dining [--dry] [--file PATH] [--out PATH]
  merchants:prices [--apply] [--limit N] [--pin ID] [--all] [--file PATH]
  media:video-thumbs [--apply] [--limit N] [--pin ID] [--dir PATH]
  media:dedupe [--apply] [--limit N] [--pin ID ...] [--distance 0..64] [--dir STORE]
  favicon:build [--out DIR] [--dry-run]
  on-this-day:build [--fixtures DIR] [--date MM-DD] [--out FILE] [--dry-run]
  specialty-days:build [--fixtures DIR] [--date MM-DD] [--out FILE] [--dry-run]
  specialty-days:translate [--locale LIST] [--limit N] [--export FILE|--apply FILE] [--catalog DIR] [--dry-run]
  specialty-days:traditions [--locale LIST] [--limit N] [--export FILE|--apply FILE] [--catalog DIR] [--dry-run]
  specialty-days:traditions-generate [--locale LIST] [--limit N] [--export FILE|--apply FILE] [--catalog DIR] [--dry-run]
  astronomy:eclipses [--decades LIST] [--from DATE] [--fixtures DIR] [--base URL] [--limit N] [--refresh] [--out FILE] [--dry-run]
  wiki:sync [options in native/jobs/SOURCES.md]
  wiki:recover-dead [options in native/jobs/SOURCES.md]
  wiki:refetch-blocked [options in native/jobs/SOURCES.md]
  wiki:transcripts [options in native/jobs/SOURCES.md]
  okf:export [options in native/jobs/SOURCES.md]
  okf:lint [options in native/jobs/SOURCES.md]
  stocks:sync [options in native/jobs/SOURCES.md]
  markets:volume [options in native/jobs/SOURCES.md]
  markets:photo-gaps [--kind person|logo|cover] [--ids A,B] [--skip A,B] [--limit N] [--odds FILE] [--wiki FILE] [--no-hints] [--out FILE]
  markets:photo-leads --file FILE [--wiki FILE] [--provider FILE] [--out FILE]
  markets:photo-batch --batch flags|logos|lima|covers|wiki|infobox|teams|people|gaps|all [--ids A,B --provider FILE --wiki FILE --odds FILE --out FILE]
  markets:photo-ids [--out FILE]
  references:podcasts [options in native/jobs/SOURCES.md]
  wiki:prod [options in native/jobs/SOURCES.md]
  industry:ornn-row | industry:forecasts:prod [--base URL --token-file PATH|--cache FILE] [--out FILE] [--apply]
  reviews:sentiment:prod [--base URL --token-file PATH|--cache FILE] [--out FILE] [--apply]
  reviews:critic:prod [--base URL --token-file PATH|--cache FILE] [--out FILE] [--apply]
  hotels:rubric:prod [--base URL --token-file PATH|--cache FILE] [--out FILE] [--apply]
  products:competitors:prod [--base URL --token-file PATH|--cache FILE] [--out FILE] [--apply]
  restaurants:dining:prod [--base URL --token-file PATH|--cache FILE] [--out FILE] [--apply]
  media:studio-locations [options in native/jobs/ENTERTAINMENT.md]
  media:manga-scores [options in native/jobs/ENTERTAINMENT.md]
  media:screen [options in native/jobs/ENTERTAINMENT.md]
  merchants:movies [options in native/jobs/ENTERTAINMENT.md]
  games:markets [options in native/jobs/ENTERTAINMENT.md]
  media:alt-videos [options in native/jobs/ENTERTAINMENT.md]
  media:score-markets [options in native/jobs/ENTERTAINMENT.md]
  media:videos [options in native/jobs/ENTERTAINMENT.md]
  media:twitch [options in native/jobs/ENTERTAINMENT.md]
  media:awards [options in native/jobs/ENTERTAINMENT.md]
  media:top-up [options in native/jobs/ENTERTAINMENT.md]
  earthquakes [--feed KEY] [--min-mag N] [--media] [--head ID --parent ID --prev-head ID] [--base URL] [--dry-run] [--limit N] [--fixtures DIR] [--out FILE]
  launches:upcoming [--provider LIST] [--base URL] [--dry-run] [--limit N] [--fixtures DIR] [--out FILE]
  spacex:launches [--base URL] [--dry-run] [--limit N] [--fixtures DIR] [--out FILE]
  tv:premieres [--min-weight N] [--from DATE --to DATE] [--base URL] [--dry-run] [--limit N] [--fixtures DIR] [--out FILE]
  health:trials [--min-enrollment N] [--from DATE --to DATE] [--base URL] [--dry-run] [--limit N] [--fixtures DIR] [--out FILE]
  companies:parents [--set CHILD=PARENT]... [--company NAME] [--all] [--dry-run] [--apply FILE] [--out FILE]
  Company parents and executives accept --prod (--base URL --token-file FILE | --companies-file PREVIEW.json --dry-run)
  companies:executives [--all] [--company NAME] [--apply FILE] [--out FILE] [--dry-run]
  events:refresh [--ids LIST --hours N --limit N --pause N --export FILE --extra FILE --fixtures DIR|--import FILE --tasks FILE] [--apply --push BASE]
  duplicates:suggest [--id N] [--dry-run]
  duplicates:verify [--id N] [--dry-run] [--all]
  duplicates:feed [--id N] [--dry-run]
  suggestions:review [--id N] [--limit N] [--dry-run] [--retry-failed] [--export FILE|--apply FILE]
  products:pictures [--company-id ID] [--retry] [--dry-run] [--export FILE|--apply FILE]
  sports:tournaments [--dry-run] [--limit N] [--fixtures DIR] [--base URL] [--out FILE] [--refresh]
  places:resolve [--ids A,B --fixtures DIR --limit N --pause N --category NAME --apply]
  places:refresh [--ids A,B --fixtures DIR --limit N --pause N --hours N --apply]
  ai:retirements [options in native/jobs/RESEARCH.md]
  models:frontier-tag [options in native/jobs/RESEARCH.md]
  series:attach [options in native/jobs/RESEARCH.md]
  trends:discover [options in native/jobs/RESEARCH.md]
  commodities:oil [options in native/jobs/RESEARCH.md]
  jobs:prices [options in native/jobs/RESEARCH.md]
  people:holdings | people:districts | people:autopilot | people:full-profiles | people:ptr-probe [see native/jobs/PEOPLE.md]
  people:import (--congress [--file JSON --limit N] | --former [--dir DIR]) [--dry-run]
  people:import [--salary-current] [--salary-former] [--limit N] [--dry-run]
  people:import [--enrich] [--education] [--education-wiki] [--tenure] [--laws] [--salary] [--former] --file JSON [--limit N] [--dry-run]
  people:campaigns [--file JSON | --dir DIR --cycles LIST] [--dry-run] [--prod --base URL --token-file FILE]
  people:trades (--file JSON | --house | --executive | --senate-file FILE | --senate --agree-efd)
    [--year YYYY --days N --limit N --fixtures DIR --replace --dry-run] [--prod --base URL --token-file FILE]
  companies:marketcap [--id ID] [--all] [--file FILE] [--dry-run]
  companies:wiki [--id ID] [--dry-run]
  gov:wiki [--committees] [--filings] [--dry-run]
  people:committees [--seats] [--sectors] [--names] [--dir PATH] [--dry-run]
  restaurants:seed [--regions A,B] [--user-id ID] [--no-specials] [--dry-run]
  restaurants:specials:seed [--dir PATH] [--dry-run]
  restaurants:special-pins [--region SLUG] [--dry-run]
  restaurants:specials list|get|create|update|enable|disable [--id ID] [--url BASE] [--file PATH] [--revision N] [--region SLUG]
  activities:seed [--cities A,B] [--dir PATH] [--dry-run]
  user-wiki:build [--user ID]... [--out NEW_PRIVATE_DIRECTORY]
  tags:sync [--pin ID]... [--dry-run]
  threads:models [--apply]
  threads:predicted [--apply] [--all] [--ids ID,ID]
  threads:prequels [--apply] [--ids ID,ID] [--file FILE]
  wiki:export --out NEW_DIRECTORY [--limit N] [--pin ID]... [--retry-failed]
  wiki:apply --dir DIRECTORY [--by ACTOR] [--rewrite] [--dry-run]
  wiki:mark-unusable --dir PATH [--dry-run]
  create:search | search:refresh [--pinfile PATH] [--dry-run]
  search:index:db | search:refresh:db | delete:search:pins [--dry-run]
  clean:e2e [--dry-run]
  e2e:product-pin
  e2e:admin EMAIL | e2e:verify-link EMAIL
  e2e:setting get KEY | e2e:setting put KEY JSON
  jobs:run (--job ID | --all [--jobs A,B]) [--prepare --out PATH | --driver auto|api|session]
  jobs:tick [--dry-run [--at RFC3339]] [--driver auto|api|session]
  jobs:run --finish ID [--report PATH]
  jobs:mcp (--run ID | --follow | --all [--jobs A,B])
  jobs:export <id>                    Emit actions and sentiment rows as JSON
Set DATABASE_URL explicitly. Set CHRONOPIN_ROOT to the checkout containing scripts/ and src/."#;

fn parse(args: &[String], bools: &[&str], keys: &[&str]) -> Result<Flags> {
    let mut it = args.iter();
    let mut out = Flags::new();
    while let Some(raw) = it.next() {
        let arg = raw
            .strip_prefix("--")
            .ok_or_else(|| format!("Unexpected argument {raw}"))?;
        let (k, v) = arg
            .split_once('=')
            .map_or((arg, None), |(k, v)| (k, Some(v)));
        let val = if bools.contains(&k) && v.is_none() {
            "true"
        } else if keys.contains(&k) {
            match v {
                Some(v) => v,
                None => it
                    .next()
                    .filter(|v| !v.starts_with("--"))
                    .ok_or_else(|| format!("Missing value for --{k}"))?,
            }
        } else {
            return Err(format!("Invalid option {raw}").into());
        };
        if val.is_empty() || out.insert(k.to_string(), val.to_string()).is_some() {
            return Err(format!("Empty or repeated --{k}").into());
        }
    }
    Ok(out)
}

fn development() -> Result<()> {
    for name in ["NODE_ENV", "CHRONOPIN_ENV", "APP_ENV"] {
        if matches!(
            env::var(name).unwrap_or_default().to_lowercase().as_str(),
            "production" | "prod"
        ) {
            return Err("This operation is disabled in production".into());
        }
    }
    Ok(())
}

async fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((command, args)) = args.split_first() else {
        println!("{USAGE}");
        return Ok(());
    };
    if command == "--help" || command == "help" {
        println!("{USAGE}");
        return Ok(());
    }
    let root = env::var_os("CHRONOPIN_ROOT")
        .map(PathBuf::from)
        .unwrap_or(env::current_dir()?);
    if command == "boundaries:fetch" || command.starts_with("boundaries:fetch-") {
        return geodata::fetch_catalog(&root, command, args).await;
    }
    if let Some(result) = power::offline(&root, command, args) {
        return result;
    }
    if matches!(command.as_str(), "warm" | "db:pull-prod" | "db:dump-local") {
        return operations::run(&root, command, args).await;
    }
    if matches!(
        command.as_str(),
        "products:picture-sheets" | "products:picture-gather"
    ) {
        return imports::photos::prepare(command, args).await;
    }
    if command == "restaurants:specials" {
        return restaurants::manage(args).await;
    }
    if matches!(
        command.as_str(),
        "activities:photos" | "activities:photos:import"
    ) {
        return media::activity_photos::run(&root, command, args).await;
    }
    if matches!(
        command.as_str(),
        "favicon:build"
            | "on-this-day:build"
            | "specialty-days:build"
            | "specialty-days:translate"
            | "specialty-days:traditions"
            | "specialty-days:traditions-generate"
    ) {
        return calendar::files(&root, command, args).await;
    }
    if matches!(command.as_str(), "wiki:prod") {
        return sources::offline(&root, command, args).await;
    }
    if command == "okf:lint" && args.iter().any(|v| v == "--dir" || v.starts_with("--dir=")) {
        return sources::offline(&root, command, args).await;
    }
    if command == "products:review-dates" {
        return imports::dates::run(args).await;
    }
    if command == "data:china-ranges" {
        return china_ranges::run(args);
    }
    if command == "markets:photo-leads" {
        return sources::photo_gaps::leads(args).await;
    }
    if command == "images:prepared" {
        return media::prepare(args).await;
    }
    if matches!(command.as_str(), "music:catalog" | "music:drafts") {
        return music::run(None, &root, command, args).await;
    }
    if command == "people:ptr-probe"
        || (command == "people:holdings"
            && args
                .iter()
                .any(|v| v == "--refresh-dir" || v.starts_with("--refresh-dir=")))
    {
        return people_extra::run(None, &root, command, args).await;
    }
    let url = env::var("DATABASE_URL").map_err(|_| "Set DATABASE_URL to the intended database")?;
    let (mut db, connection) = tokio_postgres::connect(&url, NoTls).await?;
    tokio::spawn(async move {
        if let Err(e) = connection.await {
            eprintln!("Connection error {e}")
        }
    });
    db.batch_execute("SET timezone='UTC'").await?;
    match command.as_str() {
        "earnings:annual" => annual::run(&db, &root, args).await?,
        "markets:contenders"
        | "models:perf-tiles"
        | "summarize:dump"
        | "summarize:set"
        | "tags:product-lifecycle"
        | "hardware:perf"
        | "hotels:prices"
        | "factories:capability"
        | "sales:rows"
        | "sales:cars"
        | "jobs:restore-series"
        | "jobs:restore-credits"
        | "jobs:thin-drafts"
        | "products:batch"
        | "products:pictures-load"
        | "products:review-replay"
        | "models:personality"
        | "markets:outcome-photos"
        | "products:picture-upload"
        | "products:review-audit"
        | "products:blurbs" => imports::run(&mut db, command, args).await?,
        "db:reset" | "create:db" => {
            let flags = parse(args, &["reset"], &[])?;
            let reset = command == "db:reset" || flags.contains_key("reset");
            if reset {
                development()?;
            }
            migration::run(&mut db, &root, reset).await?;
        }
        "db:check-pin-cache" => {
            checks::cache(&mut db, parse(args, &["fix", "rebuild"], &[])?).await?
        }
        "db:check-estimated-location" => {
            parse(args, &[], &[])?;
            development()?;
            checks::locations(&mut db).await?
        }
        "db:refresh" | "init:shebang" => {
            development()?;
            let pinfile = seeds::init_path(&root, args)?;
            migration::run(&mut db, &root, false).await?;
            seeds::run(&mut db, &root, args, false).await?;
            if command == "init:shebang" {
                maintenance::index(
                    &db,
                    &root,
                    "search:refresh",
                    &["--pinfile".into(), pinfile.to_string_lossy().into_owned()],
                )
                .await?;
            }
        }
        "create:data" | "backup:data" => {
            development()?;
            seeds::run(&mut db, &root, args, command == "backup:data").await?;
        }
        "backup:tables" => tables::run(&mut db, &root, args).await?,
        "references:list" => references::list(&db, args, false).await?,
        "references:reasoning:list" => references::list(&db, args, true).await?,
        "references:reasoning:apply" => references::explain(&mut db, args).await?,
        "references:apply" => references::apply(&mut db, args).await?,
        "thumbs:push" => media::push(&db, args).await?,
        "thumbs:pull" | "thumbs:small" | "thumbs:cards" => media::run(&db, command, args).await?,
        "industry:btos" | "industry:forecasts" | "industry:ramp" | "industry:ornn" => {
            industry::run(&mut db, &root, command, args).await?
        }
        "ads:pin" | "ads:products" | "ads:holiday" => ads::run(&mut db, command, args).await?,
        "translations:sync" => translations::run(&mut db, args).await?,
        "traders:seed" => traders::run(&mut db, args).await?,
        "companies:logos"
        | "companies:describe"
        | "companies:local-names"
        | "companies:marketcap" => companies::run(&db, command, args).await?,
        "companies:wiki" | "gov:wiki" => wiki_cli::run(&mut db, command, args).await?,
        "people:netizen-avatars" => media::avatars::run(&db, args).await?,
        "companies:sentiment" | "comments:sentiment" | "reviews:sentiment" => {
            sentiment::run(&mut db, command, args).await?
        }
        "players:backfill" | "games:info" | "merchants:steam" => {
            entertainment::run(&mut db, command, args).await?
        }
        "products:taste" | "products:carperf" | "restaurants:dining" => {
            rubrics::run(&mut db, &root, command, args).await?
        }
        "merchants:prices" | "media:video-thumbs" | "media:dedupe" => {
            entertainment::run(&mut db, command, args).await?
        }
        "astronomy:eclipses" => calendar::run(&mut db, &root, command, args).await?,
        "wiki:sync"
        | "wiki:recover-dead"
        | "wiki:refetch-blocked"
        | "wiki:transcripts"
        | "okf:export"
        | "okf:lint"
        | "stocks:sync"
        | "markets:volume"
        | "references:podcasts" => sources::run(&mut db, &root, command, args).await?,
        "markets:mirror-photos"
        | "industry:ornn-row"
        | "industry:forecasts:prod"
        | "reviews:sentiment:prod"
        | "reviews:critic:prod"
        | "hotels:rubric:prod"
        | "products:competitors:prod"
        | "restaurants:dining:prod" => publish::run(&mut db, &root, command, args).await?,
        "media:studio-locations"
        | "media:manga-scores"
        | "media:screen"
        | "merchants:movies"
        | "games:markets"
        | "media:alt-videos"
        | "media:score-markets"
        | "media:videos"
        | "media:twitch"
        | "media:awards"
        | "media:top-up" => entertainment::run(&mut db, command, args).await?,
        "earthquakes" | "launches:upcoming" | "spacex:launches" | "tv:premieres"
        | "health:trials" => calendar::run(&mut db, &root, command, args).await?,
        "companies:parents" | "companies:executives" => {
            companies::directory::run(&mut db, command, args).await?
        }
        "events:refresh" => calendar::run(&mut db, &root, command, args).await?,
        c if c.starts_with("music:") => music::run(Some(&mut db), &root, command, args).await?,
        c if c.starts_with("power:") || c.starts_with("construction:") => {
            power::run(&mut db, &root, command, args).await?
        }
        c if c.starts_with("routes:")
            || c.starts_with("boundaries:")
            || c.starts_with("events:") =>
        {
            geodata::run(&mut db, &root, command, args).await?
        }
        "duplicates:suggest" | "duplicates:verify" | "duplicates:feed" | "suggestions:review" => {
            sources::run(&mut db, &root, command, args).await?
        }
        "markets:photo-batch" => sources::photo_gaps::batch(&db, args).await?,
        "markets:photo-gaps" | "markets:photo-ids" => {
            sources::photo_gaps::run(&db, command, args).await?
        }
        "company:media" => corporate::run(&mut db, args).await?,
        "products:pictures" => companies::pictures::run(&mut db, args).await?,
        "sports:tournaments" => calendar::run(&mut db, &root, command, args).await?,
        "places:resolve" | "places:refresh" => calendar::run(&mut db, &root, command, args).await?,
        "ai:retirements"
        | "models:frontier-tag"
        | "series:attach"
        | "trends:discover"
        | "commodities:oil"
        | "jobs:prices" => research::run(&mut db, &root, command, args).await?,
        "people:holdings" | "people:districts" | "people:autopilot" | "people:full-profiles" => {
            people_extra::run(Some(&mut db), &root, command, args).await?
        }
        "jobs:check-outlook" | "company:hub-draft" | "ads:audit-relevance" => {
            diagnostics::run(&mut db, &root, command, args).await?
        }
        "people:import" => people::run(&mut db, &root, command, args).await?,
        "people:campaigns" | "people:trades" => filings::run(&mut db, command, args).await?,
        "people:committees" => committees::run(&mut db, args).await?,
        "restaurants:seed" => restaurants::catalog(&db, args).await?,
        "restaurants:specials:seed" | "restaurants:special-pins" => {
            restaurants::specials(&mut db, &root, command, args).await?
        }
        c if matches!(c, "activities:sync-fixes" | "places:geocode-missing")
            || c.starts_with("restaurants:")
            || c.starts_with("hotels:") =>
        {
            hospitality::run(&mut db, &root, command, args).await?
        }
        "activities:seed" => activities::run(&mut db, &root, args).await?,
        "user-wiki:build" => wiki_cli::users(&mut db, args).await?,
        "tags:sync" => tags::sync(&mut db, args).await?,
        "people:apply"
        | "people:gap"
        | "people:radar"
        | "people:sweep"
        | "people:link-pins"
        | "people:notes"
        | "people:assess"
        | "people:add-assessed"
        | "people:terms"
        | "people:netizens"
        | "people:wiki"
        | "people:oge-transcribed" => people::run(&mut db, &root, command, args).await?,
        "threads:predicted" => predicted::run(&mut db, args).await?,
        "threads:prequels" => prequels::run(&mut db, args).await?,
        "threads:models" => models::run(&mut db, args).await?,
        "wiki:export" => source_cli::export(&mut db, args).await?,
        "wiki:apply" => source_cli::apply(&mut db, args).await?,
        "wiki:mark-unusable" => maintenance::unusable(&mut db, args).await?,
        "e2e:setting" | "e2e:product-pin" | "e2e:admin" | "e2e:verify-link" => {
            maintenance::fixture(&db, command, args).await?
        }
        "clean:e2e" => maintenance::cleanup(&mut db, args).await?,
        "create:search" | "search:refresh" | "delete:search:pins" | "search:index:db"
        | "search:refresh:db" => maintenance::index(&db, &root, command, args).await?,
        "jobs:tick" => daily::tick(&mut db, &root, args).await?,
        "jobs:run" => daily::run(&mut db, &root, args).await?,
        "jobs:mcp" => daily::mcp(&mut db, &root, args).await?,
        "jobs:export" if args.len() == 1 => checks::export(&db, args[0].parse()?).await?,
        _ => return Err(format!("Invalid command or arguments\n{USAGE}").into()),
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            if let Some(pg) = e
                .downcast_ref::<tokio_postgres::Error>()
                .and_then(|e| e.as_db_error())
            {
                eprintln!("{}", pg.message());
            }
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn options() {
        let parse_flags = |s: &str| {
            parse(
                &s.split_whitespace().map(String::from).collect::<Vec<_>>(),
                &["restore"],
                &["dir"],
            )
        };
        assert_eq!(
            parse_flags("--dir=/demo").unwrap(),
            parse_flags("--dir /demo").unwrap()
        );
        for s in [
            "--restore=false",
            "--dir",
            "--dir --restore",
            "--restore --restore",
            "--typo",
            "--dir=",
        ] {
            assert!(parse_flags(s).is_err());
        }
    }
}
