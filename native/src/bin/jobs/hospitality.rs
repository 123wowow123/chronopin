use super::*;
#[path = "hospitality/admin.rs"]
mod admin;
#[path = "hospitality/fallback.rs"]
mod fallback;
#[path = "hospitality/locations.rs"]
mod locations;
#[path = "hospitality/menu.rs"]
mod menu;
#[path = "hospitality/photos.rs"]
mod photos;
#[path = "hospitality/reviews.rs"]
mod reviews;
#[path = "hospitality/travel.rs"]
mod travel;
#[path = "../../author/rubric_values.rs"]
mod values;

fn read(p: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_reader(fs::File::open(p)?)?)
}
fn save(p: impl AsRef<Path>, v: &Value) -> Result<()> {
    use std::io::Write;
    let mut f = fs::File::create_new(p)?;
    serde_json::to_writer_pretty(&mut f, v)?;
    writeln!(f)?;
    Ok(())
}
fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    Ok(v[k]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing {k}"))?)
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    Ok(v.as_array().ok_or("Expected an array")?)
}
fn input(root: &Path, f: &Flags, name: &str) -> Result<Value> {
    read(
        f.get("file")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join(name)),
    )
}
pub(super) async fn run(db: &mut Client, root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["apply"],
        &[
            "file",
            "out",
            "dir",
            "prefix",
            "base",
            "token-file",
            "snapshot",
            "fixtures",
            "region",
            "public-url",
            "input",
            "cities",
            "country",
            "suffix",
            "remove",
            "state",
            "catalog",
        ],
    )?;
    match cmd {
        "restaurants:import-special-menu" => menu::run(&f),
        "hotels:expand-travel-shelves" => travel::run(root, &f).await,
        "activities:sync-fixes" => locations::sync(db, root, &f).await,
        "places:geocode-missing" => locations::geocode(db, &f).await,
        "hotels:seed-budget-friendly-resorts" => Err(
            "Retired unsafe seed. Use authenticated hotel management and source URL identity."
                .into(),
        ),
        "restaurants:check-fallback" => fallback::check(db).await,
        "restaurants:audit-guides"
        | "restaurants:repair-specials"
        | "restaurants:import-guide"
        | "restaurants:menu-reviews" => admin::run(root, cmd, &f).await,
        "restaurants:backfill-media" => photos::backfill(db, root, &f).await,
        "restaurants:merge-guides" => photos::merge(root, &f).await,
        "restaurants:upload-dishes" | "restaurants:upload-specials" | "restaurants:upload-pins" => {
            photos::uploads(db, root, cmd, &f).await
        }
        "hotels:resort-rubrics" | "hotels:resort-reviews" | "restaurants:dining-reviews" => {
            reviews::run(db, root, cmd, &f).await
        }
        _ => Err("Unrecognized hospitality job".into()),
    }
}
#[test]
fn offline_guide_fixtures() -> Result<()> {
    let data: Value = serde_json::from_str(include_str!("hospitality/fixture-guide.json"))?;
    restaurants::profile(&data["entries"][0]["content"]["profile"], false, None)
        .map_err(|_| "Invalid fixture")?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/jobs/hospitality");
    assert_eq!(rows(&read(root.join("fixture-dining.json"))?)?.len(), 18);
    Ok(())
}
