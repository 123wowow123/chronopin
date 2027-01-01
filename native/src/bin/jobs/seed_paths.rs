//! Resolve historical per-file flags while retaining private snapshot creation.
use super::*;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
const FILES: &[(&str, &str)] = &[
    ("pinfile", "seedPins.json"),
    ("userfile", "seedUsers.json"),
    ("publicuserfile", "seedUsersPublic.json"),
    ("commentfile", "seedComments.json"),
    ("commentreactionfile", "seedCommentReactions.json"),
    ("followfile", "seedFollows.json"),
    ("companyfollowfile", "seedCompanyFollows.json"),
    ("userblockfile", "seedUserBlocks.json"),
    ("threadwatchfile", "seedThreadWatches.json"),
    ("messagefile", "seedMessages.json"),
    ("listingfile", "seedListings.json"),
    ("notinterestedfile", "seedPinNotInterested.json"),
    ("companyblockfile", "seedCompanyBlocks.json"),
    ("duplicatefile", "seedPinDuplicates.json"),
    ("aifeedbackfile", "seedAiFeedback.json"),
    ("updatefile", "seedPinUpdates.json"),
    ("sourcefile", "seedSources.json"),
    ("sourcetextfile", "seedSourceTexts.json.gz"),
    ("stockfile", "seedStocks.json"),
    ("tagfile", "seedTags.json"),
    ("flightpathfile", "seedFlightPaths.json"),
    ("placefile", "seedPlaces.json"),
    ("eventinfofile", "seedEventInfo.json"),
    ("candidatefile", "seedCandidates.json"),
    ("competitorfile", "seedCompetitors.json"),
    ("seriesfile", "seedSeries.json"),
    ("translationfile", "seedTranslations.json.gz"),
    ("sentimentfile", "seedPinSentiments.json"),
    ("productpicturefile", "seedProductPictures.json"),
    ("executivefile", "seedCompanyExecutives.json"),
    ("personfile", "seedPeople.json"),
    ("companyfile", "seedCompanies.json"),
    ("aphelionfile", "aphelion.json"),
    ("equinoxfile", "equinox.json"),
    ("perihelionfile", "perihelion.json"),
    ("solsticefile", "solstice.json"),
    ("religiousfile", "religiousDays.json"),
];
pub(super) fn options(args: &[String]) -> Result<Flags> {
    let mut names = vec!["dir", "only", "calendar-dir"];
    names.extend(FILES.iter().map(|(k, _)| *k));
    parse(args, &[], &names)
}
pub(super) struct Paths {
    pub(super) base: PathBuf,
    overrides: BTreeMap<String, PathBuf>,
}
impl Paths {
    pub(super) fn new(base: PathBuf, flags: &Flags, save: bool) -> Result<Self> {
        let mut overrides = BTreeMap::new();
        let mut seen = std::collections::BTreeSet::new();
        for &(k, name) in FILES {
            let Some(file) = flags.get(k) else { continue };
            let path = PathBuf::from(file);
            if path.file_name().is_none() || !seen.insert(path.clone()) {
                return Err(format!("Invalid or duplicate --{k} path").into());
            }
            if save && !CALENDAR_FILES.contains(&name) && (path.exists() || path.is_symlink()) {
                return Err(format!("Refusing to replace {}", path.display()).into());
            }
            overrides.insert(name.to_owned(), path);
        }
        Ok(Self { base, overrides })
    }
    pub(super) fn join(&self, name: impl AsRef<str>) -> PathBuf {
        let key = name.as_ref();
        self.overrides
            .get(key)
            .cloned()
            .unwrap_or_else(|| self.base.join(key))
    }
    pub(super) fn translations(&self) -> Result<(PathBuf, String, String)> {
        let path = self.join("seedTranslations.json.gz");
        let folder = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid translation path")?;
        let suffix = if filename.ends_with(".json.gz") {
            ".json.gz"
        } else if filename.ends_with(".json") {
            ".json"
        } else {
            return Err("Use --translationfile NAME.json.gz or NAME.json".into());
        };
        let stem = filename.strip_suffix(suffix).unwrap();
        if stem.is_empty() {
            return Err("Missing translation name".into());
        }
        Ok((folder.to_path_buf(), format!("{stem}."), suffix.to_owned()))
    }
    pub(super) fn parts(&self) -> Result<Vec<(usize, PathBuf)>> {
        let (folder, prefix, suffix) = self.translations()?;
        let mut files = vec![];
        if folder.try_exists()? {
            for entry in fs::read_dir(folder)? {
                let file = entry?;
                if let Some(n) = file
                    .file_name()
                    .to_str()
                    .and_then(|name| name.strip_prefix(&prefix))
                    .and_then(|tail| tail.strip_suffix(&suffix))
                {
                    files.push((n.parse::<usize>()?, file.path()));
                }
            }
        }
        files.sort();
        if files.is_empty() {
            let mut single = self.join("seedTranslations.json.gz");
            if !self.overrides.contains_key("seedTranslations.json.gz") && !single.try_exists()? {
                single = self.join("seedTranslations.json");
            }
            if single.try_exists()? {
                files.push((1, single));
            }
        }
        for (i, (n, _)) in files.iter().enumerate() {
            if *n != i + 1 {
                return Err("Noncontiguous translation parts".into());
            }
        }
        Ok(files)
    }
}
pub(super) fn input(path: &Path) -> Result<Box<dyn Read>> {
    let file =
        BufReader::new(fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?);
    Ok(if path.extension().is_some_and(|s| s == "gz") {
        Box::new(GzDecoder::new(file))
    } else {
        Box::new(file)
    })
}
pub(super) enum Writer {
    Plain(BufWriter<fs::File>),
    Zip(Box<GzEncoder<BufWriter<fs::File>>>),
}
impl Writer {
    pub(super) fn create(path: &Path) -> Result<Self> {
        let file = BufWriter::new(
            fs::OpenOptions::new()
                .mode(0o600)
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|e| format!("{}: {e}", path.display()))?,
        );
        Ok(if path.extension().is_some_and(|s| s == "gz") {
            Self::Zip(Box::new(GzEncoder::new(file, Compression::default())))
        } else {
            Self::Plain(file)
        })
    }
    pub(super) fn finish(self) -> Result<()> {
        match self {
            Self::Plain(mut f) => f.flush()?,
            Self::Zip(gz) => gz.finish()?.flush()?,
        }
        Ok(())
    }
}
impl Write for Writer {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(f) => f.write(b),
            Self::Zip(gz) => gz.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(f) => f.flush(),
            Self::Zip(gz) => gz.flush(),
        }
    }
}
#[test]
fn historical_names() -> Result<()> {
    let args = [
        "--pinfile",
        "new.json.gz",
        "--translationfile=elsewhere/words.json",
        "--publicuserfile",
        "safe.json",
    ]
    .map(str::to_owned);
    let paths = Paths::new("base".into(), &options(&args)?, false)?;
    assert_eq!(paths.join("seedPins.json"), Path::new("new.json.gz"));
    assert_eq!(paths.join("seedUsersPublic.json"), Path::new("safe.json"));
    assert_eq!(
        paths.join("seedUsers.json"),
        Path::new("base/seedUsers.json")
    );
    assert_eq!(
        paths.translations()?,
        ("elsewhere".into(), "words.".into(), ".json".into())
    );
    Ok(())
}
