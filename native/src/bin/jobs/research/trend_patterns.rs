static EVENT_HINTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\b(releases?|released|launch(es|ed|ing)?|unveil(s|ed|ing)?|announce(s|d|ment)?|reveal(s|ed))\b|\b(premieres?|debuts?|arrives?|opens?|opening|begins?|returns?)\b|\b(set (for|to)|due (in|on|to)|scheduled|slated|coming (to|in)|goes on sale|on sale)\b|\b(approved?|approval|ruling|ruled|signed into law|takes effect|deadline|ban(s|ned)?)\b|\b(trailer|first look|pre-?order|price[ds]?|sequel|season \d+)\b|\b(merger|acquisition|acquires?|ipo|files? for|contract|deal worth|wins? \S+ contract)\b|\b(january|february|march|april|may|june|july|august|september|october|november|december)\b|\b20(2[6-9]|[3-9]\d)\b)").unwrap()
});
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\b(vs\.?|v)\b|\bhow to watch\b|\bwhere to watch\b|\bonde assistir\b|\bne zaman\b|\blive (stream|blog|ticker|updates?|score|commentary)|\b(direct|liveblog|en direct)\b|\b(score|scores|scoreboard|standings|results?|recap|highlights|full time|game blog)\b|\b(prediction|predictions|odds|picks?|betting|preview|start or sit|fantasy|contention)\b|\b(lottery|lotto|mega.?sena|powerball|jackpot|quina)\b|\b(weather|forecast|hurricane track)\b|\b(match report|game recap|resumen|escala(ç|c)(õ|o)es|compositions|muhtemel)\b|\b(week \d+|matchday|gameweek|journ(é|e)e|jornada)\b|\b\d+\s*-\s*\d+\b)").unwrap()
});
static NOISE_TERMS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\b(nfl|nba|mlb|nhl|epl|laliga|liga|serie a|bundesliga|ligue ?1|brasileirao|premier league|champions league)\b|\b(espn|cbs sports|fox sports|sky sports|bild|rtl|bbc sport|globo)\b|\b(scores?|schedule|tabela|calendario|standings|classement)\b|^(stock market today|weather forecast today)$)").unwrap()
});
