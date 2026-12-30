pub(super) fn path_for(file: &str) -> String {
    let path = file
        .strip_prefix("src/app/[lang]")
        .unwrap()
        .strip_suffix("/page.tsx")
        .unwrap()
        .replace("/(account)", "")
        .replace("/(timeline)", "");
    match path.as_str() {
        "" => "/".into(),
        "/activities/[city]" => "/activities/new-york".into(),
        "/restaurants/[region]" => "/restaurants/seattle".into(),
        "/company/[slug]" => "/company/page-works".into(),
        "/company/[slug]/[product]" => "/company/page-works/example".into(),
        "/pin/[id]/[slug]" => "/pin/994001/first-page".into(),
        "/tag/[slug]" => "/tag/page-guide".into(),
        "/person/[slug]" => "/person/page-person".into(),
        "/election/[year]" => "/election/2026".into(),
        "/on-this-day/[day]" => "/on-this-day/07-11".into(),
        "/forecasts/[industry]" => "/forecasts/pages".into(),
        "/update/[id]" => "/update/994001".into(),
        "/respond/[respondId]" => "/respond/994001".into(),
        _ => path,
    }
}
