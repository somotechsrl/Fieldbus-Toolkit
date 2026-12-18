//! Translations: one catalog per language in `fieldbus_toolkit/i18n/<code>.json`
//! (`{"language":{"code","name"},"messages":{key: text}}`), shared with the page
//! through `/i18n.json`. Keys are the Italian source texts with named placeholders
//! (`Mappa {name}: decoder non valido`), gettext style: the program keeps writing
//! Italian and messages are translated at the API boundary. A message composed by
//! anyhow (`context: cause`) or joined with `; ` is translated part by part, and the
//! values captured by a placeholder are translated too.
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));
}

/// The source language: always complete, used for missing keys and unknown codes.
pub const SOURCE: &str = "it";

pub struct Language {
    pub code: String,
    pub name: String,
    pub messages: Map<String, Value>,
}

pub static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(|| {
    let mut languages: Vec<Language> = generated::CATALOGS.iter().map(|text| {
        let catalog: Value = serde_json::from_str(text).expect("catalogo traduzioni");
        Language { code: catalog["language"]["code"].as_str().expect("codice lingua").into(),
            name: catalog["language"]["name"].as_str().expect("nome lingua").into(),
            messages: catalog["messages"].as_object().expect("messaggi").clone() }
    }).collect();
    languages.sort_by_key(|language| (language.code != SOURCE, language.code.clone()));
    assert_eq!(languages[0].code, SOURCE, "manca il catalogo sorgente");
    languages
});

enum Part {
    Text(String),
    Value(String),
}

struct Template {
    key: String,
    parts: Vec<Part>,
}

/// Splits `text {name} text` into literal and placeholder parts.
fn parts(text: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        match rest[open..].find('}') {
            Some(close) if rest[open + 1..open + close].bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') && close > 1 => {
                if open > 0 {
                    parts.push(Part::Text(rest[..open].into()));
                }
                parts.push(Part::Value(rest[open + 1..open + close].into()));
                rest = &rest[open + close + 1..];
            }
            _ => {
                parts.push(Part::Text(rest[..=open].into()));
                rest = &rest[open + 1..];
            }
        }
    }
    if !rest.is_empty() {
        parts.push(Part::Text(rest.into()));
    }
    // Adjacent literals (from a lone brace) are merged so matching stays simple.
    let mut merged: Vec<Part> = Vec::new();
    for part in parts {
        match (merged.last_mut(), part) {
            (Some(Part::Text(previous)), Part::Text(text)) => previous.push_str(&text),
            (_, part) => merged.push(part),
        }
    }
    merged
}

/// Templates of the source catalog, the most specific (longest literal text) first.
static TEMPLATES: LazyLock<Vec<Template>> = LazyLock::new(|| {
    let mut templates: Vec<Template> = LANGUAGES[0].messages.keys()
        .map(|key| Template { key: key.clone(), parts: parts(key) }).collect();
    let literal = |template: &Template| template.parts.iter()
        .map(|part| if let Part::Text(text) = part { text.chars().count() } else { 0 }).sum::<usize>();
    templates.sort_by(|a, b| literal(b).cmp(&literal(a)).then_with(|| a.key.cmp(&b.key)));
    templates
});

/// Placeholders capture at least one character, shortest first.
fn capture<'a>(parts: &[Part], text: &'a str, values: &mut Vec<(&'a str, &'a str)>, names: &'a [Part]) -> bool {
    let Some(first) = parts.first() else { return text.is_empty() };
    match first {
        Part::Text(literal) => text.strip_prefix(literal.as_str())
            .is_some_and(|rest| capture(&parts[1..], rest, values, &names[1..])),
        Part::Value(_) => {
            let name = match &names[0] { Part::Value(name) => name.as_str(), Part::Text(_) => unreachable!() };
            if parts.len() == 1 {
                if text.is_empty() {
                    return false;
                }
                values.push((name, text));
                return true;
            }
            let Part::Text(next) = &parts[1] else { return false };
            let mut start = text.char_indices().nth(1).map_or(text.len(), |(index, _)| index);
            while let Some(offset) = text[start..].find(next.as_str()) {
                let end = start + offset;
                values.push((name, &text[..end]));
                if capture(&parts[1..], &text[end..], values, &names[1..]) {
                    return true;
                }
                values.pop();
                start = end + text[end..].chars().next().map_or(1, char::len_utf8);
            }
            false
        }
    }
}

fn language(code: &str) -> &'static Language {
    LANGUAGES.iter().find(|language| language.code == code).unwrap_or(&LANGUAGES[0])
}

/// The language requested by a client, the source language if unknown.
pub fn code(requested: Option<&str>) -> &'static str {
    let requested = requested.unwrap_or(SOURCE).trim().to_ascii_lowercase();
    language(&requested).code.as_str()
}

/// The text of `key` in a language, the source text if that language lacks it.
pub fn text(code: &str, key: &str) -> Option<&'static str> {
    language(code).messages.get(key).or_else(|| LANGUAGES[0].messages.get(key)).and_then(Value::as_str)
}

fn whole(code: &str, segment: &str) -> Option<String> {
    for template in TEMPLATES.iter() {
        let mut values = Vec::new();
        if capture(&template.parts, segment, &mut values, &template.parts) {
            let mut result = text(code, &template.key)?.to_string();
            for (name, value) in values {
                result = result.replace(&format!("{{{name}}}"), &part(code, value));
            }
            return Some(result);
        }
    }
    None
}

/// One `: `-separated chain: the longest leading run matching a template wins.
fn part(code: &str, segment: &str) -> String {
    if let Some(result) = whole(code, segment) {
        return result;
    }
    let pieces: Vec<&str> = segment.split(": ").collect();
    if pieces.len() == 1 {
        return segment.to_string();
    }
    for count in (1..pieces.len()).rev() {
        if let Some(head) = whole(code, &pieces[..count].join(": ")) {
            return format!("{head}: {}", part(code, &pieces[count..].join(": ")));
        }
    }
    format!("{}: {}", pieces[0], part(code, &pieces[1..].join(": ")))
}

/// Translate a message produced by the program (Italian source).
pub fn translate(code: &str, message: &str) -> String {
    if language(code).code == SOURCE {
        return message.to_string();
    }
    // A fixed message may itself contain `; ` (`Test interrotto; porta rilasciata`).
    if let Some(text) = language(code).messages.get(message).and_then(Value::as_str) {
        return text.to_string();
    }
    message.split("; ").map(|segment| part(code, segment)).collect::<Vec<_>>().join("; ")
}

/// Translate the human-readable fields of an API value in place.
pub fn localize(code: &str, value: &mut Value) {
    match value {
        Value::Object(object) => {
            for (key, item) in object.iter_mut() {
                match item {
                    Value::String(text) if matches!(key.as_str(), "message" | "title" | "hint" | "error") => *text = translate(code, text),
                    _ => localize(code, item),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| localize(code, item)),
        _ => (),
    }
}

/// Every catalog, for the page (`/i18n.json`).
pub fn catalogs() -> Value {
    json!({"source":SOURCE,
        "languages":LANGUAGES.iter().map(|language| json!({"code":language.code,"name":language.name})).collect::<Vec<_>>(),
        "messages":LANGUAGES.iter().map(|language| (language.code.clone(), Value::Object(language.messages.clone()))).collect::<Map<_, _>>()})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    /// Placeholder names of a text, for consistency checks.
    fn placeholders(text: &str) -> Vec<String> {
        let mut names: Vec<String> = parts(text).into_iter().filter_map(|part| match part {
            Part::Value(name) => Some(name),
            Part::Text(_) => None,
        }).collect();
        names.sort();
        names
    }

    #[test]
    fn every_language_covers_the_source_with_the_same_placeholders() {
        assert!(LANGUAGES.len() >= 2);
        for language in LANGUAGES.iter() {
            assert!(!language.name.is_empty() && language.code.len() >= 2, "{}", language.code);
            for key in LANGUAGES[0].messages.keys() {
                let translated = language.messages.get(key).and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("{}: manca «{key}»", language.code));
                assert_eq!(placeholders(translated), placeholders(key), "{}: segnaposto di «{key}»", language.code);
                assert!(!translated.trim().is_empty(), "{key}");
            }
            for key in language.messages.keys() {
                assert!(LANGUAGES[0].messages.contains_key(key), "{}: chiave sconosciuta «{key}»", language.code);
            }
        }
        for (key, text) in &LANGUAGES[0].messages {
            assert_eq!(text, key, "the source catalog maps each Italian text to itself");
        }
    }

    #[test]
    fn messages_with_values_and_chains_are_translated_part_by_part() {
        assert_eq!(translate("en", "Mappa contrel-x: funzione non di lettura"), "Map contrel-x: not a read function");
        assert_eq!(translate("en", "Registro 10, quantità 2: Timeout risposta; Registro 20, quantità 1: Eccezione Modbus 2"),
            "Register 10, count 2: Response timeout; Register 20, count 1: Modbus exception 2");
        assert_eq!(translate("en", "Mappa x: Blocco registri non valido: 0:0"), "Map x: Invalid register block: 0:0");
        assert_eq!(translate("en", "GitHub non raggiungibile: Dns Failed"), "GitHub not reachable: Dns Failed");
        assert_eq!(translate("en", "testo sconosciuto: Timeout risposta"), "testo sconosciuto: Response timeout");
        assert_eq!(translate("xx", "Timeout risposta"), "Timeout risposta");
        assert_eq!(translate("it", "Timeout risposta"), "Timeout risposta");
        assert_eq!(code(Some("EN")), "en");
        assert_eq!(code(Some("zz")), "it");
        let mut value = json!({"message":"Test in corso","events":[{"kind":"result","error":"Timeout risposta","values":[{"unit":"registro"}],
            "diagnostics":[{"title":"Lettura non riuscita","hint":"Verifica i dettagli tecnici e i parametri del collegamento prima di ripetere la prova.","message":"Connessione chiusa"}]}]});
        localize("en", &mut value);
        assert_eq!(value["message"], "Test running");
        assert_eq!(value["events"][0]["diagnostics"][0]["title"], "Read failed");
        assert_eq!(value["events"][0]["diagnostics"][0]["message"], "Connection closed");
        assert_eq!(value["events"][0]["values"][0]["unit"], "registro", "data fields are left to the page");
    }

    /// Literal texts of the Rust sources that are not messages for the operator.
    const NOT_MESSAGES: &[&str] = &[
        "sierra wireless", "{product} {manufacturer}", "{}; charset=utf-8", "HTTP header", "READY {url}",
        "catalogo incluso", "manifest incluso", "release inclusa", "mappe incluse", "stdout del worker", "stderr del worker", "permission denied", "errno 13",
        "access is denied", "accesso negato", "os error 5", "os error 13", "illegal data address",
        "Illegal data address", "FC{function} {address}",
    ];

    /// Every message literal of the program must be in the source catalog, so a new
    /// message cannot reach a translated page in Italian. `main.rs` only writes to the
    /// terminal (command line help and self-test) and is left out.
    #[test]
    fn every_message_of_the_sources_is_in_the_catalog() {
        let normal = |text: &str| -> String {
            let mut result = String::new();
            for part in parts(&text.replace("{:#}", "{x}").replace("{:?}", "{x}").replace("{}", "{x}")) {
                match part {
                    Part::Text(text) => result.push_str(&text),
                    Part::Value(_) => result.push_str("{}"),
                }
            }
            result
        };
        let keys: Vec<String> = LANGUAGES[0].messages.keys().map(|key| normal(key)).collect();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut missing = Vec::new();
        let mut files: Vec<_> = fs::read_dir(root.join("src")).unwrap().chain(fs::read_dir(root.join("vendor/fieldbus-core/src")).unwrap())
            .map(|entry| entry.unwrap().path()).filter(|path| path.extension().is_some_and(|extension| extension == "rs")
                && !path.ends_with("main.rs") && !path.ends_with("i18n.rs")).collect();
        files.sort();
        for path in files {
            let source = fs::read_to_string(&path).unwrap();
            let code = source.split("#[cfg(test)]").next().unwrap();
            let mut rest = code;
            while let Some(start) = rest.find('"') {
                let preceded = rest[..start].chars().last().is_some_and(|character| character.is_alphanumeric() || character == '#' || character == '\'');
                let body = &rest[start + 1..];
                let mut end = 0;
                let bytes = body.as_bytes();
                while end < bytes.len() && bytes[end] != b'"' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                let literal = &body[..end.min(body.len())];
                rest = &body[(end + 1).min(body.len())..];
                if preceded {
                    continue;
                }
                let literal = literal.replace("\\n", "\n").replace("\\\"", "\"");
                let words = literal.split(|character: char| !character.is_alphabetic()).filter(|word| word.chars().count() >= 3).count();
                let upper = literal.trim_start().to_ascii_uppercase();
                // `[`: the YASDI configuration file written by sma.rs.
                if words == 0 || !literal.contains(' ') || literal.starts_with('[') || NOT_MESSAGES.contains(&literal.as_str())
                    || ["SELECT", "INSERT", "CREATE", "UPDATE", "DELETE", "PRAGMA", "WITH"].iter().any(|sql| upper.starts_with(sql)) {
                    continue;
                }
                if !keys.contains(&normal(&literal)) {
                    missing.push(format!("{}: {literal}", path.file_name().unwrap().to_string_lossy()));
                }
            }
        }
        assert!(missing.is_empty(), "messaggi senza voce in it.json:\n{}", missing.join("\n"));
    }
}
