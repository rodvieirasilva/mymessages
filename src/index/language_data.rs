//! Per-language stop-word and synonym dictionaries for configurable multilingual search.

pub const STOP_WORDS_PT: &[&str] = &[
    "a", "o", "as", "os", "de", "do", "da", "dos", "das", "em", "no", "na", "nos", "nas", "um",
    "uma", "uns", "umas", "e", "ou", "mas", "que", "com", "por", "para", "se", "ao", "aos", "como",
    "mais", "nao", "sim", "eu", "tu", "ele", "ela", "eles", "elas", "meu", "minha", "seu", "sua",
];

pub const STOP_WORDS_EN: &[&str] = &[
    "the", "an", "and", "or", "but", "in", "on", "at", "to", "for", "of", "with", "by", "from",
    "is", "are", "was", "were", "be", "been", "it", "this", "that", "i", "you", "he", "she", "we",
    "they", "my", "your",
];

pub const STOP_WORDS_ES: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "de", "del", "en", "y", "o", "pero",
    "que", "con", "por", "para", "se", "al", "como", "mas", "no", "si", "yo", "tu", "ella",
    "ellos", "ellas", "mi", "su",
];

pub const STOP_WORDS_FR: &[&str] = &[
    "le", "la", "les", "un", "une", "des", "de", "du", "en", "et", "ou", "mais", "que", "avec",
    "pour", "par", "se", "au", "aux", "comme", "plus", "ne", "pas", "je", "tu", "il", "elle",
    "nous", "vous", "mon", "ma", "son", "sa",
];

pub const STOP_WORDS_DE: &[&str] = &[
    "der", "die", "das", "ein", "eine", "einen", "einem", "einer", "und", "oder", "aber", "in",
    "im", "an", "am", "auf", "zu", "zum", "zur", "fur", "von", "mit", "bei", "aus", "ist", "sind",
    "war", "ich", "du", "er", "sie", "wir", "ihr", "mein", "dein",
];

/// Multilingual synonym groups tagged by language code so only active languages expand.
pub const SYNONYM_GROUPS: &[&[(&str, &str)]] = &[
    &[
        ("pt", "foto"),
        ("pt", "imagem"),
        ("en", "photo"),
        ("en", "image"),
        ("en", "picture"),
        ("en", "pic"),
        ("es", "foto"),
        ("es", "imagen"),
        ("fr", "photo"),
        ("fr", "image"),
        ("de", "foto"),
        ("de", "bild"),
    ],
    &[
        ("pt", "video"),
        ("pt", "vídeo"),
        ("pt", "filme"),
        ("en", "video"),
        ("en", "movie"),
        ("es", "video"),
        ("es", "pelicula"),
        ("fr", "video"),
        ("fr", "film"),
        ("de", "video"),
        ("de", "film"),
    ],
    &[
        ("pt", "audio"),
        ("pt", "áudio"),
        ("pt", "voz"),
        ("pt", "som"),
        ("en", "audio"),
        ("en", "voice"),
        ("en", "sound"),
        ("es", "audio"),
        ("es", "voz"),
        ("fr", "audio"),
        ("fr", "voix"),
        ("de", "audio"),
        ("de", "stimme"),
    ],
    &[
        ("pt", "pix"),
        ("pt", "transferencia"),
        ("pt", "pagamento"),
        ("en", "transfer"),
        ("en", "payment"),
        ("es", "transferencia"),
        ("es", "pago"),
        ("fr", "virement"),
        ("fr", "paiement"),
        ("de", "uberweisung"),
        ("de", "zahlung"),
    ],
    &[
        ("pt", "endereco"),
        ("pt", "localizacao"),
        ("pt", "mapa"),
        ("en", "address"),
        ("en", "location"),
        ("en", "map"),
        ("es", "direccion"),
        ("es", "ubicacion"),
        ("es", "mapa"),
        ("fr", "adresse"),
        ("fr", "carte"),
        ("de", "adresse"),
        ("de", "karte"),
    ],
    &[
        ("pt", "telefone"),
        ("pt", "celular"),
        ("pt", "numero"),
        ("en", "phone"),
        ("en", "mobile"),
        ("en", "number"),
        ("es", "telefono"),
        ("es", "movil"),
        ("fr", "telephone"),
        ("de", "telefon"),
        ("de", "handy"),
    ],
    &[
        ("pt", "reuniao"),
        ("pt", "ligacao"),
        ("en", "meeting"),
        ("en", "call"),
        ("es", "reunion"),
        ("es", "llamada"),
        ("fr", "reunion"),
        ("fr", "appel"),
        ("de", "treffen"),
        ("de", "anruf"),
    ],
    &[
        ("pt", "documento"),
        ("pt", "arquivo"),
        ("en", "document"),
        ("en", "pdf"),
        ("en", "file"),
        ("es", "documento"),
        ("es", "archivo"),
        ("fr", "document"),
        ("fr", "fichier"),
        ("de", "dokument"),
        ("de", "datei"),
    ],
    &[
        ("pt", "dinheiro"),
        ("pt", "grana"),
        ("en", "money"),
        ("en", "cash"),
        ("es", "dinero"),
        ("fr", "argent"),
        ("de", "geld"),
    ],
    &[
        ("pt", "casa"),
        ("en", "home"),
        ("en", "house"),
        ("es", "casa"),
        ("fr", "maison"),
        ("de", "haus"),
    ],
    &[
        ("pt", "trabalho"),
        ("pt", "emprego"),
        ("en", "work"),
        ("en", "job"),
        ("es", "trabajo"),
        ("fr", "travail"),
        ("de", "arbeit"),
    ],
];

pub fn normalize_lang_code(code: &str) -> String {
    let trimmed = code.trim().to_ascii_lowercase();
    if let Some(prefix) = trimmed.split(['-', '_']).next() {
        prefix.to_string()
    } else {
        trimmed
    }
}

pub fn stop_words_for_lang(lang: &str) -> &'static [&'static str] {
    match lang {
        "pt" => STOP_WORDS_PT,
        "en" => STOP_WORDS_EN,
        "es" => STOP_WORDS_ES,
        "fr" => STOP_WORDS_FR,
        "de" => STOP_WORDS_DE,
        _ => &[],
    }
}
