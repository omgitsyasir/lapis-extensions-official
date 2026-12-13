//! BCP 47 tags and Steam's language names.

const ENGLISH: &str = "english";

/// Tag, Steam's name in URLs, and the name in `supported_languages`.
const LANGUAGES: &[(&str, &str, &str)] = &[
    ("en", ENGLISH, "English"),
    ("de", "german", "German"),
    ("fr", "french", "French"),
    ("it", "italian", "Italian"),
    ("es", "spanish", "Spanish - Spain"),
    ("es-419", "latam", "Spanish - Latin America"),
    ("pt-BR", "brazilian", "Portuguese - Brazil"),
    ("pt", "portuguese", "Portuguese - Portugal"),
    ("zh-Hans", "schinese", "Simplified Chinese"),
    ("zh-Hant", "tchinese", "Traditional Chinese"),
    ("ja", "japanese", "Japanese"),
    ("ko", "koreana", "Korean"),
    ("ru", "russian", "Russian"),
    ("pl", "polish", "Polish"),
    ("nl", "dutch", "Dutch"),
    ("sv", "swedish", "Swedish"),
    ("tr", "turkish", "Turkish"),
    ("uk", "ukrainian", "Ukrainian"),
    ("th", "thai", "Thai"),
    ("ar", "arabic", "Arabic"),
    ("cs", "czech", "Czech"),
    ("da", "danish", "Danish"),
    ("fi", "finnish", "Finnish"),
    ("no", "norwegian", "Norwegian"),
    ("hu", "hungarian", "Hungarian"),
    ("el", "greek", "Greek"),
    ("ro", "romanian", "Romanian"),
    ("bg", "bulgarian", "Bulgarian"),
    ("vi", "vietnamese", "Vietnamese"),
    ("id", "indonesian", "Indonesian"),
];

/// Other tags that mean one of the above.
const ALIASES: &[(&str, &str)] = &[
    ("es-mx", "es-419"),
    ("zh-cn", "zh-Hans"),
    ("zh-tw", "zh-Hant"),
    ("nb", "no"),
];

/// Steam's name for a tag, matching as many of its leading subtags as are known.
pub fn steam_language(tag: &str) -> &'static str {
    let mut tag = tag;
    loop {
        let alias = ALIASES.iter().find(|(a, _)| a.eq_ignore_ascii_case(tag));
        let meant = alias.map_or(tag, |(_, meant)| meant);
        let found = LANGUAGES
            .iter()
            .find(|(t, _, _)| t.eq_ignore_ascii_case(meant));
        if let Some((_, steam, _)) = found {
            return steam;
        }
        match tag.rsplit_once('-') {
            Some((shorter, _)) => tag = shorter,
            None => return ENGLISH,
        }
    }
}

/// The tag for a name in an English `supported_languages` list.
pub(crate) fn tag_of(english_name: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(_, _, name)| name.eq_ignore_ascii_case(english_name))
        .map(|(tag, _, _)| *tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_map_to_steam_names_ignoring_case() {
        for (tag, steam) in [
            ("en", "english"),
            ("EN-gb", "english"),
            ("de-AT", "german"),
            ("es", "spanish"),
            ("es-419", "latam"),
            ("es-mx", "latam"),
            ("PT-br", "brazilian"),
            ("pt-PT", "portuguese"),
            ("zh-CN", "schinese"),
            ("zh-Hant-HK", "tchinese"),
            ("zh", "english"),
            ("nb-NO", "norwegian"),
            ("ko", "koreana"),
            ("xx", "english"),
            ("", "english"),
        ] {
            assert_eq!(steam_language(tag), steam, "{tag}");
        }
    }

    #[test]
    fn english_names_map_back_to_tags() {
        assert_eq!(tag_of("Portuguese - Brazil"), Some("pt-BR"));
        assert_eq!(tag_of("Klingon"), None);
    }
}
