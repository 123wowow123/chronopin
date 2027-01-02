// Pango handles script shaping, bidirectional text and font fallback. The
// normal English card remains available on hosts without the runtime fonts.
use super::*;
use crate::cards::text::raster;
use crate::pages::locale::label;

fn timing_text(lang: &str, state: Countdown, compact: bool) -> String {
    let [cancelled, live, past, day, hour] = match lang {
        "es" => ["Cancelado", "En curso", "Hace {} d", "d", "h"],
        "fr" => ["Annulé", "En cours", "Il y a {} j", "j", "h"],
        "de" => ["Abgesagt", "Läuft jetzt", "Vor {} T.", "T.", "Std."],
        "ja" => ["中止", "開催中", "{}日前", "日", "時間"],
        "zh" => ["已取消", "进行中", "{}天前", "天", "小时"],
        "ko" => ["취소됨", "진행 중", "{}일 전", "일", "시간"],
        "hi" => ["रद्द", "जारी है", "{} दिन पहले", "दिन", "घं."],
        "ar" => ["ملغى", "جارٍ الآن", "منذ {} ي", "ي", "س"],
        "th" => ["ยกเลิก", "กำลังดำเนินอยู่", "{} วันที่แล้ว", "วัน", "ชม."],
        "it" => ["Annullato", "In corso", "{} g fa", "g", "h"],
        "ru" => ["Отменено", "Сейчас", "{} дн. назад", "дн.", "ч"],
        "pt" => ["Cancelado", "Em andamento", "Há {} d", "d", "h"],
        "ms" => [
            "Dibatalkan",
            "Sedang berlangsung",
            "{} hari lalu",
            "hari",
            "jam",
        ],
        "vi" => ["Đã hủy", "Đang diễn ra", "{} ngày trước", "ngày", "giờ"],
        "id" => [
            "Dibatalkan",
            "Sedang berlangsung",
            "{} hari lalu",
            "hari",
            "jam",
        ],
        _ => ["Cancelled", "Happening now", "{}d ago", "d", "h"],
    };
    match state {
        Countdown::Cancelled => cancelled.into(),
        Countdown::Live => live.into(),
        Countdown::Past(days) => past.replace("{}", &days.to_string()),
        Countdown::Future(hours, predicted) => {
            // A map leaves only 200px. Keep each unit with its number,
            // including languages whose hour suffix spans several glyphs.
            let gap = if compact { "\n" } else { "   " };
            let mut text = format!("{} {day}{gap}{:02} {hour}", hours / 24, hours % 24);
            if predicted {
                text.push_str(if compact { "\n" } else { "  ·  " });
                text.push_str(label(lang, "Predicted"))
            }
            text
        }
        Countdown::Undated => String::new(),
    }
}

pub(super) fn draw(canvas: &mut RgbImage, pin: &Pin, now: i64, has_map: bool) -> Option<()> {
    let lang = pin.lang;
    let (timer_x, timer_w) = timer_bounds(has_map);
    let date = pin
        .start
        .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
        .map(|d| d.date_naive().to_string())
        .unwrap_or_default();
    let meta = [date.as_str(), &pin.company, &pin.place]
        .into_iter()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let mut spans = Vec::new();
    let mut add = |text: &str, font: &str, color: &str, limit: usize| {
        if !text.is_empty() {
            let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let clean = clean.chars().take(limit).collect::<String>();
            spans.push(format!(
                "<span font_desc='Sans {font}' foreground='#{color}'>{}</span>",
                html_escape::encode_text(&clean)
            ));
        }
    };
    add(label(lang, &pin.category), "Bold 22", "c0c9de", 40);
    add(
        &pin.title,
        if pin.title.chars().count() > 52 {
            "Bold 40"
        } else {
            "Bold 48"
        },
        "ffffff",
        110,
    );
    add(&meta, "24", "b3bdd2", 95);
    let timing = timing_text(lang, countdown(pin, now), has_map);
    let text = raster(lang, &spans.join("\n"), true, CONTENT, BODY_H)?;
    let time = if timing.is_empty() {
        None
    } else {
        Some(raster(
            lang,
            &format!(
                "<span font_desc='Sans Bold 34' allow_breaks='false' foreground='#ededed'>{}</span>",
                html_escape::encode_text(&timing)
            ),
            true,
            timer_w,
            MAP_H,
        )?)
    };
    overlay(
        canvas,
        &text,
        (W - text.width()) / 2,
        TOP + (BODY_H - text.height()) / 2,
    );
    if let Some(image) = time {
        overlay(
            canvas,
            &image,
            timer_x + (timer_w - image.width()) / 2,
            FOOTER + (MAP_H - image.height()) / 2,
        )
    }
    Some(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn countdown_translates_all_languages() {
        for &(lang, _) in &crate::pages::locale::LANGUAGES[1..] {
            assert_ne!(timing_text(lang, Countdown::Cancelled, false), "Cancelled");
            assert!(timing_text(lang, Countdown::Past(12), false).contains("12"));
            let compact = timing_text(lang, Countdown::Future(73, false), true);
            assert_eq!(compact.lines().count(), 2);
            assert!(compact.contains("\n01 "));
            let future = timing_text(lang, Countdown::Future(73, true), false);
            assert!(
                future.starts_with("3 ")
                    && future.contains("01 ")
                    && future.ends_with(label(lang, "Predicted")),
                "{lang} {future}"
            );
        }
    }
}
