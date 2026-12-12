//! Configurable multilingual accent folding, phonetic encoding, stop-word filtering, and synonym expansion.

use crate::config::LanguageSearchConfig;
use crate::index::language_data::{SYNONYM_GROUPS, normalize_lang_code, stop_words_for_lang};

pub fn fold_accents(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            'ß' => 's',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

fn active_lang_codes(cfg: &LanguageSearchConfig) -> Vec<String> {
    let mut out = Vec::new();
    for raw in &cfg.languages {
        let code = normalize_lang_code(raw);
        if code == "all" {
            return vec![
                "pt".into(),
                "en".into(),
                "es".into(),
                "fr".into(),
                "de".into(),
            ];
        }
        if !code.is_empty() && !out.contains(&code) {
            out.push(code);
        }
    }
    out
}

/// Lightweight phonetic key with language-configurable digraph rules
/// (e.g. "carolina" / "karolina" / "carolyna" -> "KRLN").
pub fn phonetic_key_with_config(word: &str, cfg: &LanguageSearchConfig) -> String {
    if !cfg.phonetic_enabled {
        return fold_accents(word).to_ascii_uppercase();
    }
    let folded = fold_accents(word);
    let mut s = String::with_capacity(folded.len());
    for c in folded.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        }
    }
    if s.is_empty() {
        return String::new();
    }

    let langs = active_lang_codes(cfg);
    let has = |code: &str| langs.iter().any(|l| l == code);

    let mut replaced = s.replace("ph", "f").replace("qu", "k").replace("ck", "k");
    if has("pt") || has("es") {
        replaced = replaced
            .replace("lh", "l")
            .replace("nh", "n")
            .replace("ll", "l");
    }
    if has("en") || has("pt") || has("fr") {
        replaced = replaced
            .replace("ch", "x")
            .replace("sh", "x")
            .replace("th", "t");
    }
    if has("de") {
        replaced = replaced.replace("sch", "x").replace("tz", "s");
    }

    let mut out = String::new();
    let mut prev: Option<char> = None;
    for (idx, ch) in replaced.chars().enumerate() {
        let mapped = match ch {
            'h' => continue,
            'y' => 'i',
            'w' => 'v',
            'c' => 'k',
            'q' => 'k',
            'z' => 's',
            'j' | 'g' if idx == 0 => 'j',
            other => other,
        };
        if idx > 0 && matches!(mapped, 'a' | 'e' | 'i' | 'o' | 'u') {
            continue;
        }
        if prev != Some(mapped) {
            out.push(mapped);
            prev = Some(mapped);
        }
    }
    out.to_ascii_uppercase()
}

/// Default PT/EN phonetic key.
pub fn phonetic_key(word: &str) -> String {
    phonetic_key_with_config(word, &LanguageSearchConfig::default())
}

pub fn is_stop_word_with_config(word: &str, cfg: &LanguageSearchConfig) -> bool {
    if !cfg.stop_words_enabled {
        return false;
    }
    let norm = fold_accents(word.trim());
    if norm.is_empty() {
        return false;
    }
    if cfg
        .extra_stop_words
        .iter()
        .any(|w| fold_accents(w.trim()) == norm)
    {
        return true;
    }
    for lang in active_lang_codes(cfg) {
        if stop_words_for_lang(&lang).contains(&norm.as_str()) {
            return true;
        }
    }
    false
}

pub fn is_stop_word(word: &str) -> bool {
    is_stop_word_with_config(word, &LanguageSearchConfig::default())
}

pub fn filter_stop_words_with_config(query: &str, cfg: &LanguageSearchConfig) -> Vec<String> {
    let tokens: Vec<String> = query.split_whitespace().map(|s| s.to_string()).collect();
    if !cfg.stop_words_enabled {
        return tokens;
    }
    let filtered: Vec<String> = tokens
        .iter()
        .filter(|t| !is_stop_word_with_config(t, cfg))
        .cloned()
        .collect();
    if filtered.is_empty() {
        tokens
    } else {
        filtered
    }
}

pub fn filter_stop_words(query: &str) -> Vec<String> {
    filter_stop_words_with_config(query, &LanguageSearchConfig::default())
}

pub fn expand_synonyms_with_config(term: &str, cfg: &LanguageSearchConfig) -> Vec<String> {
    if !cfg.synonyms_enabled {
        return Vec::new();
    }
    let norm = fold_accents(term.trim());
    let mut out = Vec::new();
    let langs = active_lang_codes(cfg);

    for group in SYNONYM_GROUPS {
        let active_words: Vec<&str> = group
            .iter()
            .filter(|(lang, _)| langs.iter().any(|l| l == lang))
            .map(|(_, w)| *w)
            .collect();
        if active_words.iter().any(|w| fold_accents(w) == norm) {
            for w in active_words {
                if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(w)) {
                    out.push(w.to_string());
                }
            }
        }
    }
    for group in &cfg.extra_synonyms {
        if group.iter().any(|w| fold_accents(w) == norm) {
            for w in group {
                if !out.iter().any(|x| x.eq_ignore_ascii_case(w)) {
                    out.push(w.clone());
                }
            }
        }
    }
    out
}

pub fn expand_synonyms(term: &str) -> Vec<String> {
    expand_synonyms_with_config(term, &LanguageSearchConfig::default())
}

/// Expand a plain search term into an FTS5 OR expression with accent-folded and synonym variants.
pub fn expand_fts_term_with_config(term: &str, cfg: &LanguageSearchConfig) -> String {
    let trimmed = term.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut variants = vec![trimmed.to_string()];
    let folded = fold_accents(trimmed);
    if folded != trimmed {
        variants.push(folded);
    }
    for syn in expand_synonyms_with_config(trimmed, cfg) {
        if !variants.iter().any(|v| v.eq_ignore_ascii_case(&syn)) {
            variants.push(syn);
        }
    }
    if variants.len() == 1 {
        variants.into_iter().next().unwrap()
    } else {
        format!("({})", variants.join(" OR "))
    }
}

pub fn expand_fts_term(term: &str) -> String {
    expand_fts_term_with_config(term, &LanguageSearchConfig::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fold_accents_multilingual() {
        assert_eq!(fold_accents("São Paulo - Ação"), "sao paulo - acao");
        assert_eq!(fold_accents("Straße"), "strase");
    }

    #[test]
    fn test_phonetic_key_variants_and_disable() {
        assert_eq!(phonetic_key("Carolina"), phonetic_key("Karolina"));
        assert_eq!(phonetic_key("Carolina"), phonetic_key("Carolyna"));

        let disabled = LanguageSearchConfig {
            phonetic_enabled: false,
            ..Default::default()
        };
        assert_eq!(phonetic_key_with_config("Carolina", &disabled), "CAROLINA");
    }

    #[test]
    fn test_language_specific_stopwords_and_extras() {
        let en_only = LanguageSearchConfig {
            languages: vec!["en".into()],
            extra_stop_words: vec!["customstop".into()],
            ..Default::default()
        };
        assert!(is_stop_word_with_config("the", &en_only));
        assert!(is_stop_word_with_config("customstop", &en_only));
        assert!(!is_stop_word_with_config("para", &en_only));

        let es_only = LanguageSearchConfig {
            languages: vec!["es-ES".into()],
            ..Default::default()
        };
        assert!(is_stop_word_with_config("para", &es_only));
        assert!(!is_stop_word_with_config("the", &es_only));

        let filtered = filter_stop_words_with_config("the photo customstop", &en_only);
        assert_eq!(filtered, vec!["photo"]);
    }

    #[test]
    fn test_expand_synonyms_configurable() {
        let syns = expand_synonyms("foto");
        assert!(syns.iter().any(|s| s == "photo"));
        assert!(syns.iter().any(|s| s == "imagem"));

        let custom = LanguageSearchConfig {
            languages: vec!["en".into()],
            extra_synonyms: vec![vec!["zap".into(), "whatsapp".into()]],
            ..Default::default()
        };
        let zap_syns = expand_synonyms_with_config("zap", &custom);
        assert!(zap_syns.iter().any(|s| s == "whatsapp"));
        // PT-only word shouldn't expand when only EN is configured
        assert!(expand_synonyms_with_config("dinheiro", &custom).is_empty());
    }

    #[test]
    fn test_expand_fts_term() {
        let expanded = expand_fts_term("foto");
        assert!(expanded.contains("photo"));
        assert!(expanded.contains("OR"));
    }
}
