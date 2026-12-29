use super::*;
#[path = "committee_shared.rs"]
mod shared;
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(args, &["dry-run", "seats", "sectors", "names"], &["dir"])?;
    let all = !["seats", "sectors", "names"]
        .iter()
        .any(|k| f.contains_key(*k));
    shared::refresh(
        db,
        all || f.contains_key("seats"),
        all || f.contains_key("sectors"),
        all || f.contains_key("names"),
        f.contains_key("dry-run"),
        f.get("dir").map(PathBuf::from),
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}
