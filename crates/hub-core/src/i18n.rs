//! Тексти з `locales/*.json`, спільних для Rust і TypeScript.

use crate::settings::Lang;
use std::collections::BTreeMap;
use std::sync::OnceLock;

type Texts = BTreeMap<String, String>;

fn texts(lang: Lang) -> &'static Texts {
    static ALL: OnceLock<[Texts; 2]> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        [
            include_str!("../../../locales/uk.json"),
            include_str!("../../../locales/en.json"),
        ]
        .map(|json| serde_json::from_str(json).expect("locale files are checked by tests"))
    });
    &all[lang as usize]
}

/// Текст за ключем. Якщо ключа немає, повертає сам ключ: так помилку видно одразу.
pub fn t(lang: Lang, key: &str) -> String {
    texts(lang)
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// Текст із підставленими значеннями замість `{назва}`.
pub fn tf(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    args.iter().fold(t(lang, key), |text, (name, value)| {
        text.replace(&format!("{{{name}}}"), value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceKind, ErrorCode, NoiseMode};

    fn holes(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = text
            .split('{')
            .skip(1)
            .filter_map(|s| s.split_once('}'))
            .map(|(n, _)| n)
            .collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn both_languages_have_the_same_keys_and_holes() {
        let (uk, en) = (texts(Lang::Uk), texts(Lang::En));
        assert_eq!(uk.keys().collect::<Vec<_>>(), en.keys().collect::<Vec<_>>());
        for (key, text) in uk {
            assert_eq!(holes(text), holes(&en[key]), "{key}");
            assert!(!text.is_empty() && !en[key].is_empty(), "{key}");
        }
    }

    #[test]
    fn every_code_has_a_text() {
        let has = |key: String| assert!(texts(Lang::Uk).contains_key(&key), "{key}");
        ErrorCode::ALL
            .iter()
            .for_each(|e| has(format!("error.{}", e.code())));
        DeviceKind::ALL
            .iter()
            .for_each(|k| has(format!("device.{}", k.id())));
        NoiseMode::ALL
            .iter()
            .for_each(|m| has(format!("noise.{}", m.id())));
    }

    #[test]
    fn no_long_dashes() {
        for lang in [Lang::Uk, Lang::En] {
            assert!(
                texts(lang)
                    .values()
                    .all(|t| !t.contains(['\u{2013}', '\u{2014}']))
            );
        }
    }

    #[test]
    fn fills_the_holes() {
        assert_eq!(tf(Lang::En, "battery.percent", &[("percent", "64")]), "64%");
        assert_eq!(t(Lang::Uk, "no.such.key"), "no.such.key");
    }
}
