// Standalone administrative CLI. No web process or package manager required.
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};
use tokio_postgres::{Client, NoTls};

#[path = "jobs/checks.rs"]
mod checks;
#[path = "jobs/migration.rs"]
mod migration;

#[path = "jobs/tables.rs"]
mod tables;

#[path = "jobs/references.rs"]
mod references;

#[path = "jobs/maintenance.rs"]
mod maintenance;

#[path = "jobs/models.rs"]
mod models;

#[path = "jobs/seeds.rs"]
mod seeds;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Flags = BTreeMap<String, String>;

const USAGE: &str = r#"jobs <command> [options]
  create:db [--reset]                 Apply numbered SQL files and seed migration 0148
  db:reset                            Recreate the development schema
  db:check-pin-cache [--rebuild|--fix]
  db:check-estimated-location         Exercise the trigger in a rolled-back transaction
  create:data --only public|calendar|translations [--dir PATH]
  backup:data --only translations --dir NEW_DIRECTORY
  backup:tables [--dir PATH] [--only A,B] [--restore]
  references:list [--below 2] [--batch 0 --of 1] [--out PATH]
  references:reasoning:list [--batch 0 --of 1] [--out PATH]
  references:reasoning:apply --file PATH | --items JSON
  references:apply --id ID [--time-zone IANA] --file PATH | --refs JSON
  threads:models [--apply]
  wiki:mark-unusable --dir PATH [--dry-run]
  create:search | search:refresh [--pinfile PATH] [--dry-run]
  search:index:db | search:refresh:db | delete:search:pins [--dry-run]
  clean:e2e [--dry-run]
  e2e:product-pin
  e2e:admin EMAIL | e2e:verify-link EMAIL
  e2e:setting get KEY | e2e:setting put KEY JSON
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
    let url = env::var("DATABASE_URL").map_err(|_| "Set DATABASE_URL to the intended database")?;
    let (mut db, connection) = tokio_postgres::connect(&url, NoTls).await?;
    tokio::spawn(async move {
        if let Err(e) = connection.await {
            eprintln!("Connection error {e}")
        }
    });
    db.batch_execute("SET timezone='UTC'").await?;
    match command.as_str() {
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
        "create:data" | "backup:data" => {
            development()?;
            seeds::run(&mut db, &root, args, command == "backup:data").await?;
        }
        "backup:tables" => tables::run(&mut db, &root, args).await?,
        "references:list" => references::list(&db, args, false).await?,
        "references:reasoning:list" => references::list(&db, args, true).await?,
        "references:reasoning:apply" => references::explain(&mut db, args).await?,
        "references:apply" => references::apply(&mut db, args).await?,
        "threads:models" => models::run(&mut db, args).await?,
        "wiki:mark-unusable" => maintenance::unusable(&mut db, args).await?,
        "e2e:setting" | "e2e:product-pin" | "e2e:admin" | "e2e:verify-link" => {
            maintenance::fixture(&db, command, args).await?
        }
        "clean:e2e" => maintenance::cleanup(&mut db, args).await?,
        "create:search" | "search:refresh" | "delete:search:pins" | "search:index:db"
        | "search:refresh:db" => maintenance::index(&db, &root, command, args).await?,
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
