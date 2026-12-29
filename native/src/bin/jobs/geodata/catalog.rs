//! Rebuild the reviewed boundary download list from pinned source queries.
use super::*;
use url::Url;
pub(super) const GROUPS: [&str; 6] = [
    "angola",
    "ballot-jurisdictions",
    "large2",
    "large4",
    "spain",
    "us-redraws",
];
const CENSUS: &str = "https://tigerweb.geo.census.gov/arcgis/rest/services/TIGERweb/";
const IGN: &str = "https://api-features.ign.es/collections/administrativeunit/items";
#[derive(Debug)]
pub(super) struct Source {
    pub name: String,
    pub url: Url,
    pub count: Option<usize>,
    pub id: Option<String>,
    pub expected: Vec<String>,
    pub spain: bool,
}
fn src(name: &str, url: Url, count: Option<usize>, id: Option<&str>) -> Source {
    Source {
        name: name.to_string(),
        url,
        count,
        id: id.map(str::to_owned),
        expected: vec![],
        spain: false,
    }
}
fn raw(name: &str, url: &str) -> Result<Source> {
    Ok(src(name, https(url)?, None, None))
}
fn arc(
    name: &str,
    base: &str,
    filter: &str,
    fields: &str,
    count: usize,
    id: Option<&str>,
    offset: Option<&str>,
) -> Result<Source> {
    let mut url = https(&format!("{}/query", base.trim_end_matches('/')))?;
    url.query_pairs_mut().extend_pairs([
        ("where", filter),
        ("outFields", fields),
        ("outSR", "4326"),
        ("f", "geojson"),
    ]);
    if let Some(offset) = offset {
        url.query_pairs_mut()
            .append_pair("maxAllowableOffset", offset);
    }
    Ok(src(name, url, Some(count), id))
}
fn selected(
    name: &str,
    base: &str,
    key: &str,
    fields: &str,
    ids: &str,
    offset: Option<&str>,
) -> Result<Source> {
    let codes = ids.split(',').map(str::to_owned).collect::<Vec<_>>();
    let mut s = arc(
        name,
        base,
        &format!("{key} IN ('{}')", codes.join("','")),
        fields,
        codes.len(),
        Some(fields.split(',').next().unwrap()),
        offset,
    )?;
    s.expected = codes;
    Ok(s)
}
fn ballot() -> Result<Vec<Source>> {
    let states = format!("{CENSUS}State_County/MapServer/0");
    let counties = format!("{CENSUS}State_County/MapServer/1");
    let places = format!("{CENSUS}Places_CouSub_ConCity_SubMCD/MapServer/");
    let overview = Some("0.001");
    Ok(vec![
        selected(
            "large-states2026.geojson",
            &states,
            "STATE",
            "GEOID,NAME",
            "06,36,29,32,51,16",
            overview,
        )?,
        selected(
            "large-places2025.geojson",
            &format!("{places}18"),
            "GEOID",
            "GEOID,NAME",
            "2507000,3651000,0644000,0666000,0667000",
            overview,
        )?,
        selected(
            "large-places2026.geojson",
            &format!("{places}4"),
            "GEOID",
            "GEOID,NAME",
            "3651000,0644000,0666000,0667000",
            overview,
        )?,
        selected(
            "large-places2026-full.geojson",
            &format!("{places}4"),
            "GEOID",
            "GEOID,NAME",
            "0644000,0666000",
            None,
        )?,
        selected(
            "large-counties2026.geojson",
            &counties,
            "GEOID",
            "GEOID,NAME",
            "06073,06001,06013,06075,06081,06085",
            overview,
        )?,
        selected(
            "large-canada-cities.geojson",
            "https://geo.statcan.gc.ca/geo_wa/rest/services/2021/Digital_boundary_files/MapServer/9",
            "CSDUID",
            "CSDUID,CSDNAME",
            "3520005,3506008,5915022",
            overview,
        )?,
        raw(
            "us-states-2024.zip",
            "https://www2.census.gov/geo/tiger/GENZ2024/shp/cb_2024_us_state_500k.zip",
        )?,
        src(
            "bih-round2.geojson",
            https(
                "https://media.githubusercontent.com/media/wmgeolab/geoBoundaries/90a1d52/releaseData/gbOpen/BIH/ADM1/geoBoundaries-BIH-ADM1.geojson",
            )?,
            Some(3),
            Some("shapeName"),
        ),
    ])
}
fn spain() -> Result<Vec<Source>> {
    let mut index = https(IGN)?;
    index.query_pairs_mut().extend_pairs([
        ("f", "json"),
        ("limit", "10000"),
        ("nationallevelname", "Municipio"),
        ("skipGeometry", "true"),
    ]);
    let mut first = src("spain-ign-municipality-index.json", index, Some(8213), None);
    first.spain = true;
    let mut out = vec![
        first,
        raw(
            "spain-2026-ine.xlsx",
            "https://www.ine.es/daco/daco42/codmun/26codmun.xlsx",
        )?,
    ];
    for i in (0..8213).step_by(100) {
        let mut url = https(IGN)?;
        url.query_pairs_mut().extend_pairs([
            ("f", "json"),
            ("limit", "100"),
            ("offset", &i.to_string()),
            ("nationallevelname", "Municipio"),
        ]);
        let mut page = src(
            &format!("spain-ign-round2-{i}.geojson"),
            url,
            Some((8213 - i).min(100)),
            None,
        );
        page.spain = true;
        out.push(page)
    }
    Ok(out)
}
fn redraws(catalog: &Value) -> Result<Vec<Source>> {
    let mut out = vec![];
    for (year, field) in [(119, "beforeSourceUrl"), (120, "afterCensusSourceUrl")] {
        out.push(arc(
            &format!("us{year}-redraw.geojson"),
            required(catalog, field)?,
            &format!("STATE NOT IN ('60','66','69','72','78','11') AND CD{year}<>'ZZ'"),
            &format!("GEOID,NAME,STATE,CDSESSN,CD{year}"),
            435,
            Some("GEOID"),
            Some("0.002"),
        )?);
    }
    for state in catalog["states"]
        .as_array()
        .ok_or("Missing state catalog")?
    {
        if let Some(url) = state["downloadUrl"].as_str() {
            let id = required(state, "id")?;
            if !id.bytes().all(|c| c.is_ascii_lowercase() || c == b'-') {
                return Err("Invalid state slug".into());
            }
            out.push(raw(&format!("{id}-official.zip"), url)?);
        }
    }
    Ok(out)
}
pub(super) fn sources(group: &str, root: &Path, f: &Flags) -> Result<Vec<Source>> {
    match group {
        "angola" => {
            let base = "https://services.arcgis.com/iQ1dY19aHwbSDYIF/ArcGIS/rest/services/WB_GAD/FeatureServer/17";
            Ok(vec![
                arc(
                    "angola-wb-large5.geojson",
                    base,
                    "ISO_A3='AGO'",
                    "*",
                    21,
                    Some("ADM1CD_t"),
                    None,
                )?,
                src(
                    "angola-2021-provinces.geojson",
                    https(
                        "https://media.githubusercontent.com/media/wmgeolab/geoBoundaries/9469f09/releaseData/gbOpen/AGO/ADM1/geoBoundaries-AGO-ADM1.geojson",
                    )?,
                    Some(18),
                    Some("shapeID"),
                ),
                raw("wb-large5-layer-17.json", &format!("{base}?f=pjson"))?,
                raw(
                    "angola-geoboundaries-2021-metadata.json",
                    "https://www.geoboundaries.org/api/current/gbOpen/AGO/ADM1/",
                )?,
            ])
        }
        "ballot-jurisdictions" => ballot(),
        "large2" => Ok(vec![
            raw(
                "tw-cities-2024-ncdr.zip",
                "https://alerts.ncdr.nat.gov.tw/web/StaticFile/Document/city_113.shp(utf8).zip",
            )?,
            raw(
                "tw-villages-2024-ncdr.zip",
                "https://alerts.ncdr.nat.gov.tw/web/StaticFile/Document/village_113.shp(utf8).zip",
            )?,
            raw(
                "taiwan-districts.csv",
                "https://data.cec.gov.tw/第11屆立法委員選舉區範圍/立法委員選舉區範圍.csv",
            )?,
            src(
                "peru-provinces-2020.geojson",
                https(
                    "https://media.githubusercontent.com/media/wmgeolab/geoBoundaries/9469f09/releaseData/gbOpen/PER/ADM2/geoBoundaries-PER-ADM2.geojson",
                )?,
                Some(196),
                Some("shapeID"),
            ),
            arc(
                "australia-niafed-full.geojson",
                "https://services1.arcgis.com/gtRkYQyUQLMTM1uS/arcgis/rest/services/NIAFED_v20200623/FeatureServer/0",
                "1=1",
                "*",
                1,
                None,
                None,
            )?,
        ]),
        "large4" => {
            let states = format!("{CENSUS}State_County/MapServer/0");
            let offset = Some("0.002");
            Ok(vec![
                arc(
                    "electoral-college-states2026.geojson",
                    &states,
                    "STATE NOT IN ('60','66','69','72','78')",
                    "GEOID,NAME,STATE",
                    51,
                    Some("GEOID"),
                    offset,
                )?,
                selected(
                    "electoral-college-states2026-full.geojson",
                    &states,
                    "STATE",
                    "GEOID,NAME,STATE",
                    "31,40,48,38,27",
                    None,
                )?,
                arc(
                    "electoral-college-districts2026-full.geojson",
                    &format!("{CENSUS}Legislative/MapServer/0"),
                    "STATE IN ('23','31')",
                    "GEOID,NAME,STATE,CDSESSN,CD120",
                    5,
                    Some("GEOID"),
                    None,
                )?,
                selected(
                    "large4-bay-counties2026.geojson",
                    &format!("{CENSUS}State_County/MapServer/1"),
                    "GEOID",
                    "GEOID,NAME",
                    "06001,06013,06075,06081,06085",
                    offset,
                )?,
            ])
        }
        "spain" => spain(),
        "us-redraws" => redraws(&read(f.get("catalog").map(PathBuf::from).unwrap_or_else(
            || root.join("scripts/boundaries/us-redraw-sources-2026-10-25.json"),
        ))?),
        _ => Err(format!("Unknown boundary catalog. Choose {}", GROUPS.join(", ")).into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_source_urls() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for (group, n) in GROUPS.into_iter().zip([4, 8, 5, 4, 85, 6]) {
            if group == "us-redraws" && !root.join("scripts/boundaries").exists() {
                continue;
            }
            let list = sources(group, root, &Flags::new())?;
            assert_eq!(list.len(), n);
            let names = list.iter().map(|s| &s.name).collect::<BTreeSet<_>>();
            assert_eq!(names.len(), n);
            assert!(
                list.iter()
                    .all(|s| s.url.scheme() == "https" && !s.name.contains('/'))
            );
        }
        let spain = spain()?;
        assert_eq!(spain.last().unwrap().count, Some(13));
        assert!(spain.last().unwrap().url.as_str().contains("offset=8200"));
        let ballot = ballot()?;
        assert_eq!(
            ballot[3]
                .url
                .query_pairs()
                .find(|(k, _)| k == "where")
                .unwrap()
                .1,
            "GEOID IN ('0644000','0666000')"
        );
        assert!(!ballot[3].url.as_str().contains("maxAllowableOffset"));
        Ok(())
    }
    #[test]
    fn redraw_sources_checked() -> Result<()> {
        let mut data = json!({"beforeSourceUrl":"https://example.org/a","afterCensusSourceUrl":"https://example.org/b","states":[{"id":"sample","downloadUrl":"https://example.org/districts.zip"}]});
        let sources = redraws(&data)?;
        assert_eq!(sources.len(), 3);
        assert_eq!(sources[1].count, Some(435));
        data["states"][0]["id"] = json!("../bad");
        assert!(redraws(&data).is_err());
        Ok(())
    }
}
